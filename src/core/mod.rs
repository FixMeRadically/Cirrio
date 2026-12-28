use std::collections::BTreeMap;
use url::Url;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct TabId(u64);

impl TabId {
    pub fn key(self) -> u64 {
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

pub enum EngineEvent {
    Page(TabView),
    Opened(Url),
    Closed(TabId),
}

pub trait EngineHost {
    fn open(&mut self, tab: TabId, url: &Url) -> Result<(), EngineError>;
    fn activate(&mut self, tab: TabId) -> Result<(), EngineError>;
    fn navigate(&mut self, tab: TabId, url: &Url) -> Result<(), EngineError>;
    fn traverse(&mut self, tab: TabId, forward: bool) -> Result<(), EngineError>;
    fn reload(&mut self, tab: TabId) -> Result<(), EngineError>;
    fn close(&mut self, tab: TabId) -> Result<(), EngineError>;
    fn events(&mut self) -> Vec<EngineEvent>;
    fn shutdown(&mut self) {}
}

pub struct BrowserController<E> {
    engine: E,
    next_id: u64,
    active: TabId,
    tabs: BTreeMap<TabId, TabView>,
    order: Vec<TabId>,
    pins: usize,
    recently_closed: Vec<Url>,
}

impl<E: EngineHost> BrowserController<E> {
    pub fn new(engine: E, home: Url) -> Result<Self, EngineError> {
        let mut controller = Self {
            engine,
            next_id: 1,
            active: TabId(0),
            tabs: BTreeMap::new(),
            order: Vec::new(),
            pins: 0,
            recently_closed: Vec::new(),
        };
        controller.new_tab(home)?;
        Ok(controller)
    }

    pub fn snapshot(&self) -> BrowserSnapshot {
        BrowserSnapshot {
            tabs: self.order.iter().map(|id| self.tabs[id].clone()).collect(),
            active: self.active,
        }
    }

    pub fn active(&self) -> TabId {
        self.active
    }

    pub fn new_tab(&mut self, url: Url) -> Result<TabId, EngineError> {
        let id = TabId(self.next_id);
        self.next_id += 1;
        self.engine.open(id, &url)?;
        self.order.push(id);
        self.tabs.insert(
            id,
            TabView {
                id,
                title: url.host_str().unwrap_or("Новая вкладка").into(),
                url,
                loading: true,
                can_back: false,
                can_forward: false,
            },
        );
        self.active = id;
        Ok(id)
    }

    pub fn select_tab(&mut self, id: TabId) -> Result<(), EngineError> {
        if !self.tabs.contains_key(&id) {
            return Err(EngineError::Unavailable);
        }
        self.engine.activate(id)?;
        self.active = id;
        Ok(())
    }

    fn remove(&mut self, id: TabId) {
        let Some(pos) = self.order.iter().position(|k| *k == id) else {
            return;
        };
        self.order.remove(pos);
        if pos < self.pins {
            self.pins -= 1;
        }
        if let Some(tab) = self.tabs.remove(&id) {
            if let Some(url) = crate::web(tab.url.as_str()) {
                if self.recently_closed.len() == 25 {
                    self.recently_closed.remove(0);
                }
                self.recently_closed.push(url);
            }
        }
        if self.active == id {
            if let Some(&next) = self.order.get(pos).or_else(|| self.order.last()) {
                self.active = next;
                let _ = self.engine.activate(next);
            }
        }
    }

    pub fn close_tab(&mut self, id: TabId) -> Result<bool, EngineError> {
        if !self.tabs.contains_key(&id) {
            return Ok(false);
        }
        self.engine.close(id)?;
        self.remove(id);
        Ok(true)
    }

    pub fn close_group(&mut self, anchor: usize, right_only: bool) -> Result<(), EngineError> {
        let keep = *self.order.get(anchor).ok_or(EngineError::Unavailable)?;
        let first = if right_only {
            (anchor + 1).max(self.pins)
        } else {
            self.pins
        };
        let closing = self.order[first..]
            .iter()
            .copied()
            .rev()
            .filter(|id| *id != keep)
            .collect::<Vec<_>>();
        if closing.contains(&self.active) {
            self.select_tab(keep)?;
        }
        for id in closing {
            self.close_tab(id)?;
        }
        Ok(())
    }

    pub fn reopen(&mut self) -> Result<(), EngineError> {
        if let Some(url) = self.recently_closed.last().cloned() {
            self.new_tab(url)?;
            self.recently_closed.pop();
        }
        Ok(())
    }

    pub fn cycle(&mut self, backwards: bool) -> Result<(), EngineError> {
        let n = self.order.len();
        let i = self
            .order
            .iter()
            .position(|k| *k == self.active)
            .ok_or(EngineError::Unavailable)?;
        self.select_tab(self.order[(i + if backwards { n - 1 } else { 1 }) % n])
    }
    pub fn pinned(&self) -> usize {
        self.pins
    }
    pub fn toggle_pin(&mut self, pos: usize) -> Result<(), EngineError> {
        if pos >= self.order.len() {
            return Err(EngineError::Unavailable);
        }
        let id = self.order.remove(pos);
        if pos < self.pins {
            self.pins -= 1;
            self.order.insert(self.pins, id);
        } else {
            self.order.insert(self.pins, id);
            self.pins += 1;
        }
        Ok(())
    }
    pub fn move_tab(&mut self, from: usize, to: usize) -> Result<(), EngineError> {
        if from >= self.order.len() || to >= self.order.len() {
            return Err(EngineError::Unavailable);
        }
        let target = if from < self.pins {
            to.min(self.pins - 1)
        } else {
            to.max(self.pins)
        };
        let id = self.order.remove(from);
        self.order.insert(target, id);
        Ok(())
    }

    pub fn navigate(&mut self, id: TabId, url: Url) -> Result<(), EngineError> {
        let tab = self.tabs.get_mut(&id).ok_or(EngineError::Unavailable)?;
        self.engine.navigate(id, &url)?;
        tab.loading = true;
        Ok(())
    }

    pub fn back(&mut self, id: TabId) -> Result<(), EngineError> {
        self.engine.traverse(id, false)
    }
    pub fn forward(&mut self, id: TabId) -> Result<(), EngineError> {
        self.engine.traverse(id, true)
    }
    pub fn reload(&mut self, id: TabId) -> Result<(), EngineError> {
        self.engine.reload(id)
    }

    // Only the engine knows which entries actually committed (redirects, SPA
    // transitions, back/forward cache). Never append a guessed URL on a click.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        for event in self.engine.events() {
            match event {
                EngineEvent::Page(view) => {
                    if let Some(tab) = self.tabs.get_mut(&view.id) {
                        if *tab != view {
                            *tab = view;
                            changed = true;
                        }
                    }
                }
                EngineEvent::Opened(url) => changed |= self.new_tab(url).is_ok(),
                EngineEvent::Closed(id) if self.tabs.contains_key(&id) => {
                    self.remove(id);
                    changed = true;
                }
                _ => {}
            }
        }
        changed
    }

    pub fn active_view(&self) -> Option<&TabView> {
        self.tabs.get(&self.active)
    }

    pub fn engine_ref(&self) -> &E {
        &self.engine
    }
    pub fn engine_mut(&mut self) -> &mut E {
        &mut self.engine
    }

    pub fn shutdown(&mut self) {
        self.engine.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Default)]
    struct Fake {
        events: Vec<EngineEvent>,
        activated: Vec<TabId>,
        navigated: Vec<Url>,
        fail: bool,
    }
    impl EngineHost for Fake {
        fn open(&mut self, t: TabId, u: &Url) -> Result<(), EngineError> {
            self.navigate(t, u)
        }
        fn navigate(&mut self, _: TabId, u: &Url) -> Result<(), EngineError> {
            self.navigated.push(u.clone());
            Ok(())
        }
        fn activate(&mut self, t: TabId) -> Result<(), EngineError> {
            self.activated.push(t);
            Ok(())
        }
        fn traverse(&mut self, _: TabId, _: bool) -> Result<(), EngineError> {
            Ok(())
        }
        fn reload(&mut self, _: TabId) -> Result<(), EngineError> {
            Ok(())
        }
        fn close(&mut self, _: TabId) -> Result<(), EngineError> {
            if self.fail {
                Err(EngineError::Unavailable)
            } else {
                Ok(())
            }
        }
        fn events(&mut self) -> Vec<EngineEvent> {
            std::mem::take(&mut self.events)
        }
    }
    fn url(path: &str) -> Url {
        Url::parse(&format!("https://example.org/{path}")).unwrap()
    }
    #[test]
    fn pin_drag_cycle_and_close_follow_visible_order() {
        let mut c = BrowserController::new(Fake::default(), url("a")).unwrap();
        let a = c.active();
        let b = c.new_tab(url("b")).unwrap();
        let d = c.new_tab(url("c")).unwrap();
        c.toggle_pin(1).unwrap();
        c.move_tab(2, 0).unwrap();
        assert_eq!(
            c.snapshot().tabs.iter().map(|t| t.id).collect::<Vec<_>>(),
            [b, d, a]
        );
        c.cycle(true).unwrap();
        assert_eq!(c.active(), b);
        c.close_tab(b).unwrap();
        assert_eq!(c.pinned(), 0);
        assert_eq!(c.active(), d);
    }
    #[test]
    fn activation_and_close_do_not_reload_or_lose_the_page() {
        let mut b = BrowserController::new(Fake::default(), url("a")).unwrap();
        let a = b.active();
        let other = b.new_tab(url("b")).unwrap();
        b.select_tab(a).unwrap();
        b.engine.fail = true;
        assert!(b.close_tab(a).is_err());
        assert_eq!(b.active(), a);
        b.engine.fail = false;
        assert!(b.close_tab(a).unwrap());
        assert_eq!(b.active(), other);
        assert_eq!(b.engine.navigated, vec![url("a"), url("b")]);
        assert_eq!(b.engine.activated, vec![a, other]);
        assert!(b.close_tab(other).unwrap());
        assert!(b.snapshot().tabs.is_empty());
        assert!(b.active_view().is_none());
        assert!(!b.close_tab(other).unwrap());
    }
    #[test]
    fn closing_groups_keeps_pins_and_the_reference_tab() {
        let mut b = BrowserController::new(Fake::default(), url("a")).unwrap();
        let pinned = b.active();
        b.toggle_pin(0).unwrap();
        b.new_tab(url("b")).unwrap();
        let keep = b.new_tab(url("c")).unwrap();
        b.new_tab(url("d")).unwrap();
        assert!(b.close_group(99, false).is_err());
        b.close_group(2, true).unwrap();
        assert_eq!(b.active(), keep);
        assert_eq!(b.snapshot().tabs.len(), 3);
        b.close_group(2, false).unwrap();
        assert_eq!(b.order, vec![pinned, keep]);
        b.reopen().unwrap();
        assert_eq!(b.active_view().unwrap().url, url("b"));
    }
    #[test]
    fn background_close_and_reopen_preserve_active_and_order() {
        let mut b = BrowserController::new(Fake::default(), url("a")).unwrap();
        let a = b.active();
        let second = b.new_tab(url("b")).unwrap();
        let third = b.new_tab(url("c")).unwrap();
        b.cycle(false).unwrap();
        assert_eq!(b.active(), a);
        b.cycle(true).unwrap();
        assert_eq!(b.active(), third);
        b.close_tab(a).unwrap();
        assert_eq!(b.active(), third);
        b.close_tab(third).unwrap();
        assert_eq!(b.active(), second);
        b.reopen().unwrap();
        assert_eq!(b.active_view().unwrap().url, url("c"));
        b.reopen().unwrap();
        assert_eq!(b.active_view().unwrap().url, url("a"));
        b.reopen().unwrap();
        assert_eq!(b.snapshot().tabs.len(), 3);
    }
    #[test]
    fn commitments_override_requested_urls_and_closed_tabs_ignore_events() {
        let mut b = BrowserController::new(Fake::default(), url("a")).unwrap();
        let a = b.active();
        b.navigate(a, url("redirect")).unwrap();
        assert_eq!(b.snapshot().tabs[0].url, url("a"));
        let page = TabView {
            id: a,
            url: url("final"),
            title: "Final".into(),
            loading: false,
            can_back: true,
            can_forward: false,
        };
        b.engine.events.push(EngineEvent::Page(page.clone()));
        assert!(b.poll());
        b.back(a).unwrap();
        assert_eq!(b.snapshot().tabs[0], page);
        let mut previous = page.clone();
        previous.url = url("a");
        previous.can_forward = true;
        previous.can_back = false;
        b.engine.events.push(EngineEvent::Page(previous));
        assert!(b.poll());
        assert!(b.snapshot().tabs[0].can_forward);
        b.new_tab(url("other")).unwrap();
        b.close_tab(a).unwrap();
        b.engine.events.push(EngineEvent::Page(page));
        assert!(!b.poll());
        assert_eq!(b.snapshot().tabs[0].url, url("other"));
    }
}
