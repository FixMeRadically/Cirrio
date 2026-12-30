use super::{
    profile::{Panel, Profile, Settings as Preferences},
    BAR_HEIGHT,
};
use cef::*;
use cirrio::core::{EngineError, EngineEvent, EngineHost, TabId, TabView};
use serde_json::{json, Value as Json};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc as Shared,
};
use url::Url;
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
mod context_menu;
mod handlers;
pub(super) use handlers::permission_label;
mod runtime;
type Result<T> = std::result::Result<T, EngineError>;

fn string(v: CefStringUserfree) -> String {
    CefString::from(&v).to_string()
}
fn document(frame: &Frame) -> Option<Panel> {
    if frame.is_main() == 0 {
        return None;
    }
    Panel::identify(&Url::parse(&string(frame.url())).ok()?)
}

#[derive(Default)]
// CEF may retain and release the handler on other threads. Only UI-thread
// callbacks and the native UI loop access the state behind the shared handles.
struct Queue {
    views: RefCell<Vec<EngineEvent>>,
    files: RefCell<Vec<(bool, Json)>>,
    actions: RefCell<Vec<(TabId, Panel, String)>>,
    callbacks: RefCell<BTreeMap<String, DownloadItemCallback>>,
    allow: Cell<bool>,
    root: PathBuf,
    dir: RefCell<PathBuf>,
    ask: Cell<bool>,
    https_only: Cell<bool>,
    provider: Cell<&'static str>,
    blocked: RefCell<Vec<(TabId, String)>>,
    current: Cell<Option<TabId>>,
    recent: RefCell<Vec<(String, String)>>,
    open: Cell<usize>,
    closing: RefCell<Vec<HWND>>,
    dark: Cell<bool>,
    names: RefCell<BTreeMap<u32, PathBuf>>,
    permissions: RefCell<BTreeMap<String, bool>>,
    permissions_changed: Cell<bool>,
    ask_each_time: Cell<bool>,
}
impl Queue {
    fn store_permissions(&self) -> Result<()> {
        self.permissions_changed.set(true);
        if super::private_window() {
            return Ok(());
        }
        super::profile::save(
            &self.root.join("permissions.json"),
            &json!(*self.permissions.borrow()),
        )
        .map_err(|_| EngineError::Unavailable)
    }
}
// Only host-created internal documents can occupy a tab with a blank address.
// Keep a bounded history for native Back / Forward.
#[derive(Default)]
struct InternalPages(RefCell<std::collections::VecDeque<Url>>);

impl InternalPages {
    fn remember(&self, url: &Url) {
        if url.scheme() != "data" {
            return;
        }
        let mut pages = self.0.borrow_mut();
        if pages.contains(url) {
            return;
        }
        if pages.len() >= 64 {
            pages.pop_front();
        }
        pages.push_back(url.clone());
    }

    fn accepts(&self, raw: &str) -> bool {
        raw == "about:blank"
            || cirrio::web(raw).is_some()
            || self.0.borrow().iter().any(|url| url.as_str() == raw)
    }
}

#[derive(Clone)]
struct Context {
    id: TabId,
    internal: Shared<InternalPages>,
    window: HWND,
    queue: Shared<Queue>,
    title: Shared<RefCell<String>>,
    last_crash: Shared<Cell<Option<std::time::Instant>>>,
    refresh: Shared<Cell<bool>>,
}
impl Context {
    fn update(&self, browser: &Browser) {
        let Some(frame) = browser.main_frame() else {
            return;
        };
        let Ok(url) = Url::parse(&string(frame.url())) else {
            return;
        };
        let title = self.title.borrow();
        let title = if title.is_empty() || title.starts_with("data:") {
            url.host_str().unwrap_or("Новая вкладка").into()
        } else {
            title
                .chars()
                .filter(|c| !c.is_control())
                .take(256)
                .collect()
        };
        self.queue
            .views
            .borrow_mut()
            .push(EngineEvent::Page(TabView {
                id: self.id,
                url,
                title,
                loading: browser.is_loading() != 0,
                can_back: browser.can_go_back() != 0,
                can_forward: browser.can_go_forward() != 0,
            }));
    }
}

struct Tab {
    internal: Shared<InternalPages>,
    browser: Browser,
    refresh: Shared<Cell<bool>>,
    rendered: u64,
}
impl Tab {
    fn hwnd(&self) -> Option<HWND> {
        self.browser.host().map(|h| h.window_handle().0.cast())
    }
    fn close(self) {
        if let Some(h) = self.browser.host() {
            h.close_browser(1)
        }
    }
}
pub(super) struct ChromiumEngine {
    parent: HWND,
    tabs: BTreeMap<TabId, Tab>,
    retiring: Option<Tab>,
    queue: Shared<Queue>,
    active: Option<TabId>,
    warm: std::collections::VecDeque<(TabId, std::time::Instant)>,
    bounds: Rect,
    cookies: Option<bool>,
}
impl ChromiumEngine {
    fn host(&self, id: TabId) -> Result<BrowserHost> {
        self.browser(id)?.host().ok_or(EngineError::Unavailable)
    }
    pub fn tools(&self, id: TabId, command: usize) -> Result<()> {
        use super::{ID_HARD_RELOAD, ID_MUTE, ID_PRINT, ID_STOP, ID_ZOOM_IN, ID_ZOOM_OUT};
        let h = self.host(id)?;
        match command {
            ID_PRINT => h.print(),
            ID_HARD_RELOAD => self.browser(id)?.reload_ignore_cache(),
            ID_STOP => self.browser(id)?.stop_load(),
            ID_MUTE => h.set_audio_muted(i32::from(h.is_audio_muted() == 0)),
            ID_ZOOM_IN => h.set_zoom_level((h.zoom_level() + 0.5).min(6.0)),
            ID_ZOOM_OUT => h.set_zoom_level((h.zoom_level() - 0.5).max(-5.0)),
            _ => h.set_zoom_level(0.0),
        }
        Ok(())
    }
    pub fn find(&self, id: TabId, query: &str, next: bool, backwards: bool) {
        if let Ok(h) = self.host(id) {
            if query.is_empty() {
                h.stop_finding(1)
            } else {
                h.find(
                    Some(&query.into()),
                    i32::from(!backwards),
                    0,
                    i32::from(next),
                )
            }
        }
    }

    #[expect(
        clippy::arc_with_non_send_sync,
        reason = "CEF retains handler references across threads, queue access stays on UI"
    )]
    pub(super) fn new(parent: HWND, prefs: &Profile) -> std::result::Result<Self, String> {
        let mut engine = Self {
            parent,
            tabs: BTreeMap::new(),
            retiring: None,
            active: None,
            warm: Default::default(),
            bounds: Rect {
                x: 0,
                y: BAR_HEIGHT,
                width: 1320,
                height: 760,
            },
            cookies: None,
            queue: Shared::new(Queue {
                root: prefs.root.clone(),
                dir: RefCell::new(prefs.directory()),
                ..Default::default()
            }),
        };
        if let Ok(data) =
            super::profile::read_limited(&prefs.root.join("permissions.json"), 64 * 1024 * 1024)
        {
            if let Ok(mut values) = serde_json::from_slice::<BTreeMap<String, bool>>(&data) {
                values.retain(|key, allow| handlers::valid_permission(key, *allow));
                engine.queue.permissions.replace(values);
            }
        }
        engine
            .configure(&prefs.settings)
            .map_err(|e| format!("Настройки Chromium: {e:?}"))?;
        Ok(engine)
    }
    pub(super) fn configure(&mut self, settings: &Preferences) -> Result<()> {
        if self.cookies != Some(settings.block_third_party) {
            let ctx = request_context_get_global_context().ok_or(EngineError::Unavailable)?;
            let mut mode = value_create().ok_or(EngineError::Unavailable)?;
            mode.set_int(i32::from(settings.block_third_party));
            // cef-rs passes a null output pointer for CefString::default().
            let mut error = CefString::from("Cannot set cookie preference");
            if ctx.set_preference(
                Some(&"profile.cookie_controls_mode".into()),
                Some(&mut mode),
                Some(&mut error),
            ) == 0
            {
                return Err(EngineError::NavigationFailed(error.to_string()));
            }
            self.cookies = Some(settings.block_third_party);
        }
        super::menu::configure(settings);
        self.queue.ask_each_time.set(settings.ask_each_time);
        self.queue.provider.set(settings.search_engine);
        self.queue.ask.set(settings.ask);
        self.queue.https_only.set(settings.https_only);
        self.queue.dir.replace(
            settings
                .directory
                .clone()
                .unwrap_or_else(|| self.queue.root.join("Downloads")),
        );
        self.queue.allow.set(settings.allow_downloads);
        self.queue.dark.set(settings.dark_mode);
        Ok(())
    }
    pub(super) fn clear_permissions(&mut self) -> Result<()> {
        self.queue.permissions.borrow_mut().clear();
        self.queue.store_permissions()
    }
    pub(super) fn clear_permission(&mut self, key: &str) -> Result<()> {
        self.queue.permissions.borrow_mut().remove(key);
        self.queue.store_permissions()
    }
    pub(super) fn control_download(&mut self, id: &str, action: &str) -> Result<()> {
        let cb = self
            .queue
            .callbacks
            .borrow()
            .get(id)
            .cloned()
            .ok_or(EngineError::Unavailable)?;
        match action {
            "pause" => cb.pause(),
            "resume" => cb.resume(),
            "cancel" => cb.cancel(),
            _ => return Err(EngineError::Unavailable),
        }
        Ok(())
    }
    pub(super) fn retry_download(&self, raw_url: &str) -> Result<()> {
        let url = super::profile::retry_url(raw_url)
            .filter(|url| self.queue.allow.get() && !super::protection::blocked(url))
            .ok_or(EngineError::NavigationFailed(
                "Безопасный адрес недоступен".into(),
            ))?;
        let id = self.active.ok_or(EngineError::Unavailable)?;
        let host = self.host(id)?;
        let target = CefString::from(url.as_str());
        host.start_download(Some(&target));
        Ok(())
    }
    pub fn begin_close(&self) {
        self.queue.current.set(None);
        self.queue.allow.set(false);
    }
    pub(super) fn finish_closing_tabs(&self) {
        for child in self.queue.closing.take() {
            unsafe {
                if GetParent(child) == self.parent {
                    DestroyWindow(child);
                }
            }
        }
    }
    pub(super) fn closed(&self) -> bool {
        self.queue.open.get() == 0
    }
    pub(super) fn resize(&mut self, width: i32, height: i32) {
        if self.bounds.width == width && self.bounds.height == height {
            return;
        }
        self.bounds.width = width.max(1);
        self.bounds.height = height.max(1);
        for hwnd in self
            .active
            .into_iter()
            .chain(self.warm.iter().map(|(id, _)| *id))
            .filter_map(|id| self.tabs.get(&id).and_then(Tab::hwnd))
        {
            unsafe {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    0,
                    BAR_HEIGHT,
                    self.bounds.width,
                    self.bounds.height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }
    fn park(&self, id: TabId) {
        if let Some(hwnd) = self.tabs.get(&id).and_then(Tab::hwnd) {
            unsafe {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    pub fn clear_cache(&self) -> Result<()> {
        request_context_get_global_context()
            .ok_or(EngineError::Unavailable)?
            .clear_http_cache(None);
        Ok(())
    }
    pub fn clear_cookies(&self, url: Option<&str>) -> Result<()> {
        let target = url.map(CefString::from);
        let manager = cookie_manager_get_global_manager(None).ok_or(EngineError::Unavailable)?;
        if manager.delete_cookies(target.as_ref(), None, None) == 0 {
            return Err(EngineError::Unavailable);
        }
        Ok(())
    }
    pub fn clear_site(&self, id: TabId, origin: &str) -> Result<()> {
        if self.current_site(id).is_none_or(|(now, _)| now != origin) {
            return Err(EngineError::Unavailable);
        }
        let mut params = dictionary_value_create().ok_or(EngineError::Unavailable)?;
        if params.set_string(Some(&"origin".into()), Some(&origin.into())) == 0
            || params.set_string(
                Some(&"storageTypes".into()),
                Some(
                    &"local_storage,indexeddb,cache_storage,service_workers,file_systems,websql"
                        .into(),
                ),
            ) == 0
            || self.host(id)?.execute_dev_tools_method(
                0,
                Some(&"Storage.clearDataForOrigin".into()),
                Some(&mut params),
            ) == 0
        {
            return Err(EngineError::Unavailable);
        }
        self.clear_cookies(Some(origin))
    }
    pub fn current_site(&self, id: TabId) -> Option<(String, Frame)> {
        if self.active != Some(id) || self.queue.current.get() != Some(id) {
            return None;
        }
        let b = self.browser(id).ok()?;
        if b.is_loading() != 0 {
            return None;
        }
        let f = b.main_frame()?;
        let url = cirrio::web(&string(f.url()))?;
        if super::protection::blocked(&url) {
            return None;
        }
        Some((url.origin().ascii_serialization(), f))
    }
    fn browser(&self, id: TabId) -> Result<&Browser> {
        self.tabs
            .get(&id)
            .map(|t| &t.browser)
            .ok_or(EngineError::Unavailable)
    }
    pub(super) fn sync_profile(&mut self, id: TabId, panel: Option<Panel>, profile: &mut Profile) {
        while self
            .warm
            .front()
            .is_some_and(|(_, since)| since.elapsed().as_secs() >= 45)
        {
            if let Some((prev, _)) = self.warm.pop_front() {
                self.park(prev)
            }
        }
        if self.queue.permissions_changed.replace(false) {
            profile.revision += 1;
        }
        profile.poll_update();
        for (tab, url) in self.queue.blocked.take() {
            let page = super::error_page(
                &url,
                if cirrio::web(&url)
                    .as_ref()
                    .is_some_and(super::protection::blocked)
                {
                    "Cirrio заблокировал этот домен по списку угроз. Не вводи здесь личные данные."
                } else {
                    "Сайт запрашивает HTTP без шифрования. Попробуй адрес с https://."
                },
                &profile.settings,
            );
            let _ = self.navigate(tab, &page);
        }

        for (url, title) in self.queue.recent.take() {
            profile.record(&url, &title)
        }
        for (start, event) in self.queue.files.take() {
            profile.download(start, &event)
        }
        for (tab, kind, action) in self.queue.actions.take() {
            if tab != id || panel != Some(kind) {
                continue;
            }
            if self
                .browser(tab)
                .ok()
                .and_then(|b| b.main_frame())
                .as_ref()
                .and_then(document)
                == Some(kind)
            {
                if (matches!(kind, Panel::Settings | Panel::Downloads) && action == "pick-folder")
                    || (kind == Panel::Settings
                        && !super::private_window()
                        && matches!(
                            action.as_str(),
                            "import-bookmarks" | "import-history" | "import-passwords" | "import-browser-profile" | "backup-profile" | "restore-profile"
                        ))
                {
                    let message = match action.as_str() {
                        "import-bookmarks" => super::PICK_BOOKMARKS,
                        "import-history" => super::PICK_HISTORY,
                        "import-passwords" => super::PICK_PASSWORDS,
                        "import-browser-profile" => super::PICK_BROWSER_PROFILE,
                        "backup-profile" => super::PICK_BACKUP,
                        "restore-profile" => super::PICK_RESTORE,
                        _ => super::PICK_FOLDER,
                    };
                    unsafe {
                        PostMessageW(self.parent, message, 0, 0);
                    }
                } else if matches!(kind, Panel::Home | Panel::Bookmarks | Panel::History)
                    && (matches!(
                        action.as_str(),
                        "history" | "bookmarks" | "home" | "settings" | "downloads"
                    ) || action.starts_with("visit:"))
                {
                    let url = match action.as_str() {
                        "history" => {
                            Some(Panel::History.themed(profile.settings.dark_mode).clone())
                        }
                        "downloads" => {
                            Some(Panel::Downloads.themed(profile.settings.dark_mode).clone())
                        }
                        "bookmarks" => {
                            Some(Panel::Bookmarks.themed(profile.settings.dark_mode).clone())
                        }
                        "home" => Some(Panel::Home.themed(profile.settings.dark_mode).clone()),
                        "settings" => {
                            Some(Panel::Settings.themed(profile.settings.dark_mode).clone())
                        }
                        _ => cirrio::address(&action[6..], profile.settings.search_engine)
                            .and_then(|u| cirrio::web(&u)),
                    };
                    if let Some(url) = url {
                        let _ = self.navigate(id, &url);
                    }
                } else {
                    profile.action(self, kind, &action)
                }
            }
        }
        let Some(kind) = panel else { return };
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        if !tab.refresh.get() && tab.rendered == profile.revision {
            return;
        }
        let Some(frame) = tab.browser.main_frame() else {
            return;
        };
        let actual = string(frame.url());
        if frame.is_main() == 0
            || Url::parse(&actual).ok().as_ref().and_then(Panel::identify) != Some(kind)
        {
            return;
        }
        let js = format!(
            "if(location.href==={})window.syncCirrio?.({})",
            json!(actual),
            profile.view(kind, &self.queue.permissions.borrow())
        );
        frame.execute_java_script(Some(&js.as_str().into()), Some(&"cirrio://panel".into()), 0);
        tab.rendered = profile.revision;
        tab.refresh.set(false);
    }
}
impl EngineHost for ChromiumEngine {
    #[expect(
        clippy::arc_with_non_send_sync,
        reason = "CEF may drop a handler outside the UI thread"
    )]
    fn open(&mut self, id: TabId, url: &Url) -> Result<()> {
        if let Some(previous) = self.retiring.take() {
            previous.close();
        }
        let mut info =
            WindowInfo::default().set_as_child(sys::HWND(self.parent.cast()), &self.bounds);
        info.runtime_style = RuntimeStyle::ALLOY;
        info.style = (info.style & !WS_VISIBLE) | WS_CLIPSIBLINGS;
        let refresh = Shared::new(Cell::new(true));
        let internal = Shared::new(InternalPages::default());
        internal.remember(url);
        let ctx = Context {
            id,
            internal: internal.clone(),
            window: self.parent,
            queue: self.queue.clone(),
            title: Default::default(),
            last_crash: Default::default(),
            refresh: refresh.clone(),
        };
        let mut client = handlers::TabClient::new(ctx);
        let browser = browser_host_create_browser_sync(
            Some(&info),
            Some(&mut client),
            Some(&url.as_str().into()),
            Some(&BrowserSettings {
                background_color: if self.queue.dark.get() {
                    0xff202020
                } else {
                    0xffdce2eb
                },
                ..Default::default()
            }),
            None,
            None,
        )
        .ok_or(EngineError::Unavailable)?;
        self.tabs.insert(
            id,
            Tab {
                internal,
                browser,
                refresh,
                rendered: 0,
            },
        );
        self.activate(id)
    }
    fn activate(&mut self, id: TabId) -> Result<()> {
        let hwnd = self
            .tabs
            .get(&id)
            .and_then(Tab::hwnd)
            .ok_or(EngineError::Unavailable)?;
        self.queue.current.set(Some(id));
        // A windowed CEF view is composited by Windows. Bring it to the front
        // in one operation. Retain at most three recent views under the active one.
        let old = self.active.replace(id);
        unsafe {
            if old != Some(id) {
                self.warm.retain(|(tab, _)| *tab != id);
                if let Some(prev) = old.filter(|p| self.tabs.contains_key(p)) {
                    if let Ok(host) = self.host(prev) {
                        host.set_focus(0)
                    }
                    self.warm.push_back((prev, std::time::Instant::now()));
                }
                SetWindowPos(
                    hwnd,
                    HWND_TOP,
                    0,
                    BAR_HEIGHT,
                    self.bounds.width,
                    self.bounds.height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                if self.warm.len() > 3 {
                    if let Some((cold, _)) = self.warm.pop_front() {
                        self.park(cold)
                    }
                }
            }
            if let Ok(host) = self.host(id) {
                host.set_focus(1);
            }
        }
        Ok(())
    }
    fn navigate(&mut self, id: TabId, url: &Url) -> Result<()> {
        let tab = self.tabs.get(&id).ok_or(EngineError::Unavailable)?;
        tab.internal.remember(url);
        tab.browser
            .main_frame()
            .ok_or(EngineError::Unavailable)?
            .load_url(Some(&url.as_str().into()));
        Ok(())
    }
    fn traverse(&mut self, id: TabId, forward: bool) -> Result<()> {
        let b = self.browser(id)?;
        if forward {
            b.go_forward()
        } else {
            b.go_back()
        }
        Ok(())
    }
    fn reload(&mut self, id: TabId) -> Result<()> {
        self.browser(id)?.reload();
        Ok(())
    }
    fn close(&mut self, id: TabId) -> Result<()> {
        self.warm.retain(|(tab, _)| *tab != id);
        let tab = self.tabs.remove(&id).ok_or(EngineError::Unavailable)?;
        if self.tabs.is_empty() {
            // The final tab exits through the same GPU startup guard as WM_CLOSE.
            self.queue.current.set(None);
            self.retiring = Some(tab);
        } else {
            tab.close();
        }
        Ok(())
    }
    fn events(&mut self) -> Vec<EngineEvent> {
        let mut events = self.queue.views.take();
        let pending = runtime::RELAUNCH.with(RefCell::take);
        if !pending.is_empty() {
            unsafe {
                if IsIconic(self.parent) != 0 {
                    ShowWindow(self.parent, SW_RESTORE);
                }
                SetForegroundWindow(self.parent);
            }
            events.extend(pending.into_iter().flatten().map(EngineEvent::Opened));
        }
        for e in &events {
            if let EngineEvent::Closed(id) = e {
                self.warm.retain(|(tab, _)| tab != id);
                self.tabs.remove(id);
            }
        }
        events
    }
    fn shutdown(&mut self) {
        self.queue.current.set(None);
        if let Some(last) = self.retiring.take() {
            last.close();
        }
        for (_, tab) in std::mem::take(&mut self.tabs) {
            tab.close()
        }
        self.queue.callbacks.borrow_mut().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn data_navigation_requires_local_registration() {
        let pages = InternalPages::default();
        let settings = Panel::Settings.url();
        assert!(!pages.accepts(settings.as_str()));
        pages.remember(settings);
        assert!(pages.accepts(settings.as_str()));
        assert!(!pages.accepts("data:text/html;charset=utf-8,<b>test</b>"));
        assert!(!pages.accepts("file:///C:/test"));
        assert!(pages.accepts("https://example.com/"));
    }
}
