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
mod handlers;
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
    dir: PathBuf,
    open: Cell<usize>,
    closing: RefCell<Vec<HWND>>,
    dark: Cell<bool>,
    names: RefCell<BTreeMap<u32, PathBuf>>,
    permissions: RefCell<BTreeMap<String, bool>>,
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
    queue: Shared<Queue>,
    active: Option<TabId>,
    bounds: Rect,
    cookies: Option<bool>,
}
impl ChromiumEngine {
    #[expect(
        clippy::arc_with_non_send_sync,
        reason = "CEF retains handler references across threads, queue access stays on UI"
    )]
    pub(super) fn new(parent: HWND, prefs: &Profile) -> std::result::Result<Self, String> {
        let mut engine = Self {
            parent,
            tabs: BTreeMap::new(),
            active: None,
            bounds: Rect {
                x: 0,
                y: BAR_HEIGHT,
                width: 1320,
                height: 760,
            },
            cookies: None,
            queue: Shared::new(Queue {
                dir: prefs.directory(),
                ..Default::default()
            }),
        };
        let permission_file = prefs
            .directory()
            .parent()
            .map(|root| root.join("permissions.json"));
        if let Some(path) = permission_file {
            if let Ok(data) = std::fs::read(path) {
                if let Ok(values) = serde_json::from_slice::<BTreeMap<String, bool>>(&data) {
                    engine.queue.permissions.replace(values);
                }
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
        self.queue.allow.set(settings.allow_downloads);
        self.queue.dark.set(settings.dark_mode);
        Ok(())
    }
    pub(super) fn clear_permissions(&mut self) -> Result<()> {
        self.queue.permissions.borrow_mut().clear();
        let Some(root) = self.queue.dir.parent() else {
            return Err(EngineError::Unavailable);
        };
        std::fs::write(root.join("permissions.json"), b"{}\n").map_err(|_| EngineError::Unavailable)
    }
    pub(super) fn clear_permission(&mut self, index: usize) -> Result<()> {
        let mut keys = self
            .queue
            .permissions
            .borrow()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        keys.sort();
        if let Some(key) = keys.get(index) {
            self.queue.permissions.borrow_mut().remove(key);
        }
        let Some(root) = self.queue.dir.parent() else {
            return Err(EngineError::Unavailable);
        };
        let data = serde_json::to_vec_pretty(&*self.queue.permissions.borrow())
            .map_err(|_| EngineError::Unavailable)?;
        std::fs::write(root.join("permissions.json"), data).map_err(|_| EngineError::Unavailable)
    }
    pub(super) fn cancel(&mut self, id: &str) -> Result<()> {
        let cb = self
            .queue
            .callbacks
            .borrow()
            .get(id)
            .cloned()
            .ok_or(EngineError::Unavailable)?;
        cb.cancel();
        Ok(())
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
        self.bounds.width = width.max(1);
        self.bounds.height = height.max(1);
        if let Some(hwnd) = self
            .active
            .and_then(|id| self.tabs.get(&id))
            .and_then(Tab::hwnd)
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
    fn browser(&self, id: TabId) -> Result<&Browser> {
        self.tabs
            .get(&id)
            .map(|t| &t.browser)
            .ok_or(EngineError::Unavailable)
    }
    pub(super) fn sync_profile(&mut self, id: TabId, panel: Option<Panel>, profile: &mut Profile) {
        profile.poll_update();
        for (start, event) in self.queue.files.take() {
            profile.download(start, &event)
        }
        for (tab, kind, action) in self.queue.actions.take() {
            if action == "update" && tab != id {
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
                profile.action(self, kind, &action)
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
        if document(&frame) != Some(kind) {
            return;
        }
        let js = format!(
            "if(location.href==={})window.syncCirrio?.({})",
            json!(kind.url().as_str()),
            profile.view(kind)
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
        let mut info =
            WindowInfo::default().set_as_child(sys::HWND(self.parent.cast()), &self.bounds);
        info.runtime_style = RuntimeStyle::ALLOY;
        info.style &= !WS_VISIBLE;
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
            Some(&BrowserSettings::default()),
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
        let old = self.active.replace(id);
        self.resize(self.bounds.width, self.bounds.height);
        unsafe {
            if let Some(host) = self.tabs.get(&id).and_then(|tab| tab.browser.host()) {
                host.was_hidden(0);
                host.set_focus(1);
            }
            ShowWindow(hwnd, SW_SHOWNA);
            if let Some(previous_id) = old.filter(|p| *p != id) {
                if let Some(prev) = self.tabs.get(&previous_id).and_then(Tab::hwnd) {
                    if let Some(host) = self
                        .tabs
                        .get(&previous_id)
                        .and_then(|tab| tab.browser.host())
                    {
                        host.was_hidden(1);
                    }
                    ShowWindow(prev, SW_HIDE);
                }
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
        self.tabs
            .remove(&id)
            .ok_or(EngineError::Unavailable)?
            .close();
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
                self.tabs.remove(id);
            }
        }
        events
    }
    fn shutdown(&mut self) {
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
