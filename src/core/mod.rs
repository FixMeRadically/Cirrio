use std::collections::BTreeMap;
use url::Url;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct TabId(u64);

impl TabId {
    pub const fn value(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TabView {
    pub id: TabId,
    pub url: Url,
    pub title: String,
    pub loading: bool,
    pub can_back: bool,
    pub can_forward: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BrowserSnapshot {
    pub tabs: Vec<TabView>,
    pub active: TabId,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EngineError {
    Unavailable,
    NavigationFailed(String),
}

pub trait EngineHost {
    fn navigate(&mut self, tab: TabId, url: &Url) -> Result<(), EngineError>;
    fn back(&mut self, tab: TabId) -> Result<(), EngineError>;
    fn forward(&mut self, tab: TabId) -> Result<(), EngineError>;
    fn reload(&mut self, tab: TabId) -> Result<(), EngineError>;
    fn close(&mut self, tab: TabId) -> Result<(), EngineError>;
}

pub struct BrowserController<E> {
    engine: E,
    next_id: u64,
    active: TabId,
    tabs: BTreeMap<TabId, TabState>,
}

struct TabState {
    view: TabView,
    request: u64,
    history: Vec<Url>,
    history_index: usize,
}

impl<E: EngineHost> BrowserController<E> {
    pub fn new(mut engine: E, home: Url) -> Result<Self, EngineError> {
        let id = TabId(1);
        engine.navigate(id, &home)?;
        let mut tabs = BTreeMap::new();
        tabs.insert(
            id,
            TabState {
                view: TabView {
                    id,
                    url: home.clone(),
                    title: "Новая вкладка".into(),
                    loading: true,
                    can_back: false,
                    can_forward: false,
                },
                request: 1,
                history: vec![home.clone()],
                history_index: 0,
            },
        );
        Ok(Self {
            engine,
            next_id: 2,
            active: id,
            tabs,
        })
    }

    pub fn snapshot(&self) -> BrowserSnapshot {
        BrowserSnapshot {
            tabs: self.tabs.values().map(|tab| tab.view.clone()).collect(),
            active: self.active,
        }
    }

    pub fn active(&self) -> TabId {
        self.active
    }

    pub fn new_tab(&mut self, home: Url) -> Result<TabId, EngineError> {
        let id = TabId(self.next_id);
        self.next_id += 1;
        self.engine.navigate(id, &home)?;
        self.tabs.insert(
            id,
            TabState {
                view: TabView {
                    id,
                    url: home.clone(),
                    title: "Новая вкладка".into(),
                    loading: true,
                    can_back: false,
                    can_forward: false,
                },
                request: 1,
                history: vec![home.clone()],
                history_index: 0,
            },
        );
        self.active = id;
        Ok(id)
    }

    pub fn select_tab(&mut self, id: TabId) -> bool {
        if self.tabs.contains_key(&id) {
            self.active = id;
            true
        } else {
            false
        }
    }

    pub fn close_tab(&mut self, id: TabId) -> Result<bool, EngineError> {
        if self.tabs.len() == 1 || self.tabs.remove(&id).is_none() {
            return Ok(false);
        }
        self.engine.close(id)?;
        if self.active == id {
            self.active = self.tabs.keys().next().copied().unwrap();
        }
        Ok(true)
    }

    pub fn navigate(&mut self, id: TabId, url: Url) -> Result<u64, EngineError> {
        let tab = self.tabs.get_mut(&id).ok_or(EngineError::Unavailable)?;
        tab.request += 1;
        self.engine.navigate(id, &url)?;
        tab.history.truncate(tab.history_index + 1);
        tab.history.push(url.clone());
        tab.history_index = tab.history.len() - 1;
        tab.view.title = url
            .host_str()
            .map(str::to_string)
            .unwrap_or_else(|| "Новая вкладка".into());
        tab.view.url = url;
        tab.view.loading = false;
        tab.view.can_back = tab.history_index > 0;
        tab.view.can_forward = false;
        Ok(tab.request)
    }

    pub fn back(&mut self, id: TabId) -> Result<(), EngineError> {
        let tab = self.tabs.get_mut(&id).ok_or(EngineError::Unavailable)?;
        if tab.history_index == 0 {
            return Ok(());
        }
        self.engine.back(id)?;
        tab.history_index -= 1;
        tab.view.url = tab.history[tab.history_index].clone();
        tab.view.title = tab.view.url.host_str().unwrap_or("Новая вкладка").into();
        tab.view.can_back = tab.history_index > 0;
        tab.view.can_forward = tab.history_index + 1 < tab.history.len();
        Ok(())
    }

    pub fn forward(&mut self, id: TabId) -> Result<(), EngineError> {
        let tab = self.tabs.get_mut(&id).ok_or(EngineError::Unavailable)?;
        if tab.history_index + 1 >= tab.history.len() {
            return Ok(());
        }
        self.engine.forward(id)?;
        tab.history_index += 1;
        tab.view.url = tab.history[tab.history_index].clone();
        tab.view.title = tab.view.url.host_str().unwrap_or("Новая вкладка").into();
        tab.view.can_back = tab.history_index > 0;
        tab.view.can_forward = tab.history_index + 1 < tab.history.len();
        Ok(())
    }

    pub fn reload(&mut self, id: TabId) -> Result<(), EngineError> {
        self.engine.reload(id)
    }

    pub fn navigation_finished(
        &mut self,
        id: TabId,
        request: u64,
        url: Url,
        title: String,
        can_back: bool,
        can_forward: bool,
    ) -> bool {
        let Some(tab) = self.tabs.get_mut(&id) else {
            return false;
        };
        if tab.request != request {
            return false;
        }
        tab.view.url = url;
        tab.view.title = title;
        tab.view.loading = false;
        tab.view.can_back = can_back;
        tab.view.can_forward = can_forward;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeEngine {
        calls: Vec<String>,
    }

    impl EngineHost for FakeEngine {
        fn navigate(&mut self, tab: TabId, url: &Url) -> Result<(), EngineError> {
            self.calls.push(format!("navigate:{}:{url}", tab.value()));
            Ok(())
        }
        fn back(&mut self, tab: TabId) -> Result<(), EngineError> {
            self.calls.push(format!("back:{}", tab.value()));
            Ok(())
        }
        fn forward(&mut self, tab: TabId) -> Result<(), EngineError> {
            self.calls.push(format!("forward:{}", tab.value()));
            Ok(())
        }
        fn reload(&mut self, tab: TabId) -> Result<(), EngineError> {
            self.calls.push(format!("reload:{}", tab.value()));
            Ok(())
        }
        fn close(&mut self, tab: TabId) -> Result<(), EngineError> {
            self.calls.push(format!("close:{}", tab.value()));
            Ok(())
        }
    }

    fn home() -> Url {
        Url::parse("https://cirrio.local/").unwrap()
    }

    #[test]
    fn owns_tabs_and_active_tab() {
        let mut browser = BrowserController::new(FakeEngine::default(), home()).unwrap();
        let second = browser.new_tab(home()).unwrap();
        assert_eq!(browser.snapshot().tabs.len(), 2);
        assert_eq!(browser.active(), second);
        assert!(browser.select_tab(TabId(1)));
        assert_eq!(browser.active().value(), 1);
        assert!(browser.close_tab(second).unwrap());
        assert_eq!(browser.snapshot().tabs.len(), 1);
    }

    #[test]
    fn ignores_stale_navigation_events() {
        let mut browser = BrowserController::new(FakeEngine::default(), home()).unwrap();
        let tab = browser.active();
        let first = browser
            .navigate(tab, Url::parse("https://one.example/").unwrap())
            .unwrap();
        let second = browser
            .navigate(tab, Url::parse("https://two.example/").unwrap())
            .unwrap();
        assert!(!browser.navigation_finished(
            tab,
            first,
            Url::parse("https://one.example/").unwrap(),
            "one".into(),
            true,
            false,
        ));
        assert!(browser.navigation_finished(
            tab,
            second,
            Url::parse("https://two.example/").unwrap(),
            "two".into(),
            true,
            false,
        ));
        assert_eq!(browser.snapshot().tabs[0].title, "two");
    }

    #[test]
    fn keeps_address_state_in_sync_with_history_commands() {
        let mut browser = BrowserController::new(FakeEngine::default(), home()).unwrap();
        let tab = browser.active();
        browser
            .navigate(tab, Url::parse("https://one.example/").unwrap())
            .unwrap();
        browser
            .navigate(tab, Url::parse("https://two.example/").unwrap())
            .unwrap();
        browser.back(tab).unwrap();
        assert_eq!(
            browser.snapshot().tabs[0].url.as_str(),
            "https://one.example/"
        );
        browser.forward(tab).unwrap();
        assert_eq!(
            browser.snapshot().tabs[0].url.as_str(),
            "https://two.example/"
        );
    }
}
