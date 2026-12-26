use super::profile::{Panel, Profile, Settings};
use cirrio::core::{EngineError, EngineEvent, EngineHost, TabId, TabView};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, BufRead, BufReader, Read, Write},
    os::windows::io::AsRawHandle,
    path::Path,
    process::{Child, Command},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant},
};
use url::Url;
use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};

#[cfg(test)]
mod panel_tests;

type Result<T> = std::result::Result<T, EngineError>;

struct Pipe {
    writer: io::PipeWriter,
    incoming: Receiver<Value>,
    deferred: VecDeque<Value>,
    serial: u64,
}

impl Pipe {
    fn launch(exe: &Path, profile: &Path) -> io::Result<(Child, Self)> {
        let (input, writer) = io::pipe()?;
        let (reader, output) = io::pipe()?;
        let (read, write) = (input.as_raw_handle(), output.as_raw_handle());
        // Only Chromium inherits these ends. No listening TCP debugging socket.
        for handle in [read, write] {
            if unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) }
                == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        let mut command = Command::new(exe);
        command
            .arg(format!("--user-data-dir={}", profile.display()))
            .args([
                "--kiosk",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--disable-background-networking",
                "--disable-background-mode",
                "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
                "--remote-debugging-pipe",
            ])
            .arg(format!(
                "--remote-debugging-io-pipes={},{}",
                read as usize, write as usize
            ));
        let child = command.arg("about:blank").spawn()?;
        drop((input, output));
        let (tx, incoming) = mpsc::sync_channel(512);
        thread::spawn(move || {
            let mut reader = BufReader::new(reader);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                if reader
                    .by_ref()
                    .take(16 * 1024 * 1024)
                    .read_until(0, &mut buf)
                    .is_err()
                    || buf.pop() != Some(0)
                {
                    break;
                }
                let Ok(msg) = serde_json::from_slice::<Value>(&buf) else {
                    break;
                };
                if tx.send(msg).is_err() {
                    break;
                }
            }
        });
        Ok((
            child,
            Self {
                writer,
                incoming,
                deferred: VecDeque::new(),
                serial: 0,
            },
        ))
    }

    fn send(&mut self, session: Option<&str>, method: &str, params: Value) -> Result<u64> {
        self.serial += 1;
        let mut msg = json!({"id":self.serial,"method":method,"params":params});
        if let Some(session) = session {
            msg["sessionId"] = json!(session);
        }
        let mut bytes = msg.to_string().into_bytes();
        bytes.push(0);
        self.writer
            .write_all(&bytes)
            .map_err(|_| EngineError::Unavailable)?;
        Ok(self.serial)
    }

    // Only local control operations wait for acknowledgement. Network loads
    // and event-driven history snapshots never block the window procedure.
    fn call(&mut self, session: Option<&str>, method: &str, params: Value) -> Result<Value> {
        let id = self.send(session, method, params)?;
        let deadline = Instant::now() + Duration::from_secs(if id == 1 { 15 } else { 2 });
        while Instant::now() < deadline {
            let mut msg = self
                .incoming
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| EngineError::Unavailable)?;
            if msg["id"].as_u64() == Some(id) {
                return if msg["error"].is_null() {
                    Ok(msg["result"].take())
                } else {
                    Err(EngineError::NavigationFailed(msg["error"].to_string()))
                };
            }
            self.deferred.push_back(msg);
        }
        Err(EngineError::Unavailable)
    }
}

struct Page {
    target: String,
    session: String,
    dirty: bool,
    pending: Option<u64>,
    document: Option<Panel>,
    panel_request: Option<(u64, Panel)>,
    rendered: Option<(Panel, u64)>,
    loading: bool,
    title: Option<(String, String)>,
}

pub(super) struct ChromiumEngine {
    pipe: Pipe,
    pages: BTreeMap<TabId, Page>,
    first: Option<String>,
    next_titles: Instant,
    title_request: Option<u64>,
    cookies: bool,
    downloads: Vec<(bool, Value)>,
    actions: Vec<(TabId, Panel, String)>,
}

fn history_position(history: &Value) -> Option<(&[Value], usize)> {
    let entries = history["entries"].as_array()?;
    let i = usize::try_from(history["currentIndex"].as_u64()?).ok()?;
    if i >= entries.len() {
        return None;
    }
    // The kiosk window starts with a bootstrap document, not a user visit.
    let start = usize::from(i > 0 && entries[0]["url"] == "about:blank");
    Some((&entries[start..], i - start))
}

fn snapshot(tab: TabId, page: &Page, history: &Value) -> Option<TabView> {
    let (entries, i) = history_position(history)?;
    let entry = &entries[i];
    let raw = entry["url"].as_str()?;
    let url = Url::parse(raw).ok()?;
    let title = entry["title"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            page.title
                .as_ref()
                .filter(|(u, _)| u == raw)
                .map(|(_, t)| t.as_str())
        })
        .filter(|s| !s.trim().is_empty() && *s != "about:blank")
        .unwrap_or_else(|| url.host_str().unwrap_or("Новая вкладка"));
    Some(TabView {
        id: tab,
        url: url.clone(),
        title: title
            .chars()
            .filter(|c| !c.is_control())
            .take(256)
            .collect(),
        loading: page.loading,
        can_back: i > 0,
        can_forward: i + 1 < entries.len(),
    })
}

fn set_downloads(pipe: &mut Pipe, allow: bool, dir: &Path) -> Result<()> {
    pipe.call(
        None,
        "Browser.setDownloadBehavior",
        json!({"behavior":if allow {"allow"}else{"deny"},"downloadPath":dir,"eventsEnabled":true}),
    )?;
    Ok(())
}
fn cookies(pipe: &mut Pipe, session: &str, block: bool) -> Result<()> {
    pipe.call(
        Some(session),
        "Network.setCookieControls",
        json!({"enableThirdPartyCookieRestriction":block}),
    )?;
    Ok(())
}
impl ChromiumEngine {
    pub(super) fn configure(&mut self, settings: &Settings, dir: &Path) -> Result<()> {
        let change = settings.block_third_party != self.cookies;
        let result = (|| {
            if change {
                for page in self.pages.values() {
                    cookies(&mut self.pipe, &page.session, settings.block_third_party)?
                }
            }
            set_downloads(&mut self.pipe, settings.allow_downloads, dir)
        })();
        if result.is_err() && change {
            for page in self.pages.values() {
                let _ = cookies(&mut self.pipe, &page.session, self.cookies);
            }
        } else if result.is_ok() {
            self.cookies = settings.block_third_party
        }
        result
    }
    pub(super) fn cancel(&mut self, guid: &str) -> Result<()> {
        self.pipe
            .call(None, "Browser.cancelDownload", json!({"guid":guid}))?;
        Ok(())
    }
    pub(super) fn sync_profile(&mut self, tab: TabId, panel: Option<Panel>, profile: &mut Profile) {
        for (start, event) in std::mem::take(&mut self.downloads) {
            profile.download(start, &event)
        }
        for (id, kind, action) in std::mem::take(&mut self.actions) {
            if self
                .pages
                .get(&id)
                .is_some_and(|p| p.document == Some(kind))
            {
                profile.action(self, kind, &action)
            }
        }
        let Some(panel) = panel else { return };
        let Some(page) = self.pages.get_mut(&tab) else {
            return;
        };
        // A newly opened tab already has a requested URL before the first
        // frame commit. Wait for that commit before subscribing to clicks.
        if page.document != Some(panel) {
            return;
        }
        let version = (panel, profile.revision);
        let listen = page.panel_request.is_none();
        if !listen && page.rendered == Some(version) {
            return;
        }
        // Only send state on change. A pending promise wakes us on user input.
        // Recheck the exact built-in document inside the renderer in case a
        // navigation committed since the last history snapshot.
        let data = if page.rendered == Some(version) {
            Value::Null
        } else {
            profile.view(panel)
        };
        let expression = format!(
            "window===top && location.href==={} && window.syncCirrio?.({},{})",
            json!(panel.url().as_str()),
            data,
            listen
        );
        if let Ok(id) = self.pipe.send(
            Some(&page.session),
            "Runtime.evaluate",
            json!({"expression":expression,"returnByValue":true,"awaitPromise":listen}),
        ) {
            if listen {
                page.panel_request = Some((id, panel))
            }
            page.rendered = Some(version);
        }
    }
    pub(super) fn launch(
        exe: &Path,
        profile: &Path,
        prefs: &Profile,
    ) -> std::result::Result<(Child, Self), String> {
        let (mut child, mut pipe) = Pipe::launch(exe, profile).map_err(|e| e.to_string())?;
        let init = (|| {
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                let targets = pipe.call(None, "Target.getTargets", json!({}))?;
                if let Some(first) = targets["targetInfos"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|t| t["type"] == "page" && t["url"] == "about:blank")
                    .and_then(|t| t["targetId"].as_str())
                {
                    pipe.call(
                        None,
                        "Target.setDiscoverTargets",
                        json!({"discover":true,"filter":[{"type":"page"}]}),
                    )?;
                    set_downloads(
                        &mut pipe,
                        prefs.settings.allow_downloads,
                        &prefs.directory(),
                    )?;
                    return Ok(first.to_owned());
                }
                if Instant::now() > deadline {
                    return Err(EngineError::Unavailable);
                }
                thread::sleep(Duration::from_millis(50));
            }
        })();
        match init {
            Ok(first) => Ok((
                child,
                Self {
                    pipe,
                    pages: BTreeMap::new(),
                    first: Some(first),
                    next_titles: Instant::now() + Duration::from_secs(1),
                    title_request: None,
                    cookies: prefs.settings.block_third_party,
                    downloads: vec![],
                    actions: vec![],
                },
            )),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(format!("Запуск Chromium: {e:?}"))
            }
        }
    }

    fn page(&self, id: TabId) -> Result<&Page> {
        self.pages.get(&id).ok_or(EngineError::Unavailable)
    }

    fn receive(&mut self, msg: Value, events: &mut Vec<EngineEvent>) {
        if let Some(id) = msg["id"].as_u64() {
            if let Some((&tab, page)) = self
                .pages
                .iter_mut()
                .find(|(_, p)| p.panel_request.is_some_and(|(request, _)| request == id))
            {
                let (_, panel) = page.panel_request.take().unwrap();
                if let Some(action) = msg["result"]["result"]["value"]
                    .as_str()
                    .filter(|s| s.len() <= 96)
                {
                    self.actions.push((tab, panel, action.into()));
                } else {
                    page.rendered = None
                }
                return;
            }
            if self.title_request == Some(id) {
                self.title_request = None;
                for info in msg["result"]["targetInfos"]
                    .as_array()
                    .into_iter()
                    .flatten()
                {
                    let Some((&tab, _)) = self
                        .pages
                        .iter()
                        .find(|(_, p)| info["targetId"] == p.target)
                    else {
                        continue;
                    };
                    let Some(raw) = info["url"].as_str() else {
                        continue;
                    };
                    if raw == "about:blank" {
                        continue;
                    }
                    let title = info["title"].as_str().unwrap_or_default();
                    if title == raw || title.trim().is_empty() {
                        continue;
                    }
                    events.push(EngineEvent::Title(
                        tab,
                        raw.into(),
                        title
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(256)
                            .collect(),
                    ));
                }
                return;
            }
            if let Some((&tab, page)) = self.pages.iter_mut().find(|(_, p)| p.pending == Some(id)) {
                page.pending = None;
                if let Some(view) = snapshot(tab, page, &msg["result"]) {
                    events.push(EngineEvent::Page(view));
                }
            }
            return;
        }
        let params = &msg["params"];
        match msg["method"].as_str().unwrap_or_default() {
            "Browser.downloadWillBegin" | "Browser.downloadProgress" => {
                self.downloads
                    .push((msg["method"] == "Browser.downloadWillBegin", params.clone()));
            }
            "Target.targetCreated" | "Target.targetInfoChanged" => {
                let info = &params["targetInfo"];
                let Some(t) = info["targetId"].as_str() else {
                    return;
                };
                if info["type"] != "page" {
                    return;
                }
                let raw = info["url"].as_str().unwrap_or_default();
                if let Some(page) = self.pages.values_mut().find(|p| p.target == t) {
                    page.title = Some((
                        raw.into(),
                        info["title"].as_str().unwrap_or_default().into(),
                    ));
                    page.dirty = true;
                } else if msg["method"] == "Target.targetCreated" && info["openerId"].is_string() {
                    events.push(EngineEvent::Opened(
                        Url::parse(raw).unwrap_or_else(|_| Url::parse("about:blank").unwrap()),
                        t.into(),
                    ));
                }
            }
            "Target.targetDestroyed" => {
                if let Some((&id, _)) = self
                    .pages
                    .iter()
                    .find(|(_, p)| params["targetId"] == p.target)
                {
                    self.pages.remove(&id);
                    events.push(EngineEvent::Closed(id));
                }
            }
            method => {
                if let Some((&tab, p)) = self
                    .pages
                    .iter_mut()
                    .find(|(_, p)| msg["sessionId"] == p.session)
                {
                    if method == "Page.frameNavigated" && params["frame"]["parentId"].is_null() {
                        p.document = params["frame"]["url"]
                            .as_str()
                            .filter(|s| s.starts_with("data:"))
                            .and_then(|s| Url::parse(s).ok())
                            .as_ref()
                            .and_then(Panel::identify);
                        p.rendered = None;
                        p.panel_request = None;
                        self.actions.retain(|(id, _, _)| *id != tab);
                    }
                    match method {
                        "Page.frameStartedLoading" => p.loading = true,
                        "Page.frameStoppedLoading" => p.loading = false,
                        "Page.frameNavigated"
                        | "Page.navigatedWithinDocument"
                        | "Page.loadEventFired" => {}
                        _ => return,
                    }
                    p.dirty = true;
                }
            }
        }
    }
}

impl EngineHost for ChromiumEngine {
    fn open(&mut self, id: TabId, url: &Url, existing: Option<String>) -> Result<()> {
        let adopt = existing.is_some();
        let target = match existing.or_else(|| self.first.take()) {
            Some(target) => target,
            None => self.pipe.call(
                None,
                "Target.createTarget",
                json!({"url":"about:blank","newWindow":false,"background":true}),
            )?["targetId"]
                .as_str()
                .ok_or(EngineError::Unavailable)?
                .to_owned(),
        };
        let result = (|| {
            let response = self.pipe.call(
                None,
                "Target.attachToTarget",
                json!({"targetId":target,"flatten":true}),
            )?;
            let session = response["sessionId"]
                .as_str()
                .ok_or(EngineError::Unavailable)?
                .to_owned();
            self.pipe.send(Some(&session), "Page.enable", json!({}))?;
            cookies(&mut self.pipe, &session, self.cookies)?;
            self.pages.insert(
                id,
                Page {
                    target: target.clone(),
                    session,
                    dirty: true,
                    pending: None,
                    loading: false,
                    title: None,
                    document: None,
                    rendered: None,
                    panel_request: None,
                },
            );
            self.activate(id)?;
            if !adopt && url.as_str() != "about:blank" {
                self.navigate(id, url)?
            }
            Ok(())
        })();
        if result.is_err() {
            self.pages.remove(&id);
            let _ = self
                .pipe
                .send(None, "Target.closeTarget", json!({"targetId":target}));
        }
        result
    }
    fn activate(&mut self, id: TabId) -> Result<()> {
        let params = json!({"targetId":self.page(id)?.target});
        self.pipe.call(None, "Target.activateTarget", params)?;
        Ok(())
    }
    fn close(&mut self, id: TabId) -> Result<()> {
        let params = json!({"targetId":self.page(id)?.target});
        self.pipe.call(None, "Target.closeTarget", params)?;
        self.pages.remove(&id);
        Ok(())
    }
    fn navigate(&mut self, id: TabId, url: &Url) -> Result<()> {
        let page = self.pages.get_mut(&id).ok_or(EngineError::Unavailable)?;
        self.pipe.send(
            Some(&page.session),
            "Page.navigate",
            json!({"url":url.as_str()}),
        )?;
        page.pending = None;
        Ok(())
    }
    fn traverse(&mut self, id: TabId, forward: bool) -> Result<()> {
        let page = self.pages.get_mut(&id).ok_or(EngineError::Unavailable)?;
        let history =
            self.pipe
                .call(Some(&page.session), "Page.getNavigationHistory", json!({}))?;
        let (entries, index) = history_position(&history).ok_or(EngineError::Unavailable)?;
        if let Some(entry) = index
            .checked_add_signed(if forward { 1 } else { -1 })
            .and_then(|i| entries.get(i))
        {
            self.pipe.send(
                Some(&page.session),
                "Page.navigateToHistoryEntry",
                json!({"entryId":entry["id"]}),
            )?;
            page.pending = None;
        }
        Ok(())
    }
    fn reload(&mut self, id: TabId) -> Result<()> {
        let page = self.pages.get(&id).ok_or(EngineError::Unavailable)?;
        self.pipe
            .send(Some(&page.session), "Page.reload", json!({}))?;
        Ok(())
    }
    fn events(&mut self) -> Vec<EngineEvent> {
        let mut events = Vec::new();
        for _ in 0..256 {
            let Some(msg) = self
                .pipe
                .deferred
                .pop_front()
                .or_else(|| self.pipe.incoming.try_recv().ok())
            else {
                break;
            };
            self.receive(msg, &mut events);
        }
        // Document title changes alone may produce no Page events. One
        // browser-wide query covers background tabs without executing JS.
        if self.title_request.is_none() && Instant::now() >= self.next_titles {
            self.next_titles = Instant::now() + Duration::from_secs(1);
            self.title_request = self
                .pipe
                .send(
                    None,
                    "Target.getTargets",
                    json!({"filter":[{"type":"page"}]}),
                )
                .ok();
        }
        for page in self
            .pages
            .values_mut()
            .filter(|p| p.dirty && p.pending.is_none())
        {
            page.pending = self
                .pipe
                .send(Some(&page.session), "Page.getNavigationHistory", json!({}))
                .ok();
            page.dirty = false;
        }
        events
    }
    fn shutdown(&mut self) {
        let _ = self.pipe.send(None, "Browser.close", json!({}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_visit_cannot_go_back_to_the_bootstrap_document() {
        let history = json!({"currentIndex":1,"entries":[{"url":"about:blank"},{"id":3},{"id":4}]});
        let (entries, index) = history_position(&history).unwrap();
        assert_eq!(index, 0);
        assert_eq!(entries[index + 1]["id"], 4);
    }
    #[test]
    fn history_uses_current_entry_and_rejects_bad_indices() {
        let mut history = json!({"currentIndex":0,"entries":[{"id":7},{"id":11}]});
        let (entries, i) = history_position(&history).unwrap();
        assert_eq!(entries[i + 1]["id"], 11);
        for bad in [-1, 2] {
            history["currentIndex"] = json!(bad);
            assert!(history_position(&history).is_none());
        }
    }
}
