//! The browser UI thread owns one controller. Never call Chromium while
//! borrowing it: return the next operation to Views, then accept page events.
extern crate self as cirrio;
#[path = "../../../src/address.rs"]
mod address;
#[path = "../../../src/core/mod.rs"]
pub mod core;
mod core_host;
use core_host::pages;
#[path = "../../../src/core_host/preferences.rs"]
mod plain_preferences;
mod preferences;
#[cfg(windows)]
mod profile;
#[cfg(windows)]
#[path = "../../../src/windows_vault.rs"]
mod windows_vault;
use crate::core::{BrowserController, EngineError, EngineEvent, EngineHost, TabId, TabView};
pub use address::{address, search, web};
use std::cell::RefCell;
use url::Url;

const LIMIT: usize = 64;
const MAX: usize = 8192;
const OPEN: u32 = 1;
const SELECT: u32 = 2;
const CLOSE: u32 = 3;
const GO: u32 = 4;
const BACK: u32 = 5;
const FORWARD: u32 = 6;
const RELOAD: u32 = 7;

#[repr(C)]
pub struct Message {
    id: u64,
    op: u32,
    flags: u32,
    size: u32,
    text: [u8; MAX],
}

#[derive(Default)]
struct Native {
    operation: u32,
    url: Option<Url>,
    events: Vec<EngineEvent>,
}

fn allowed(url: &Url) -> bool {
    url.as_str().len() <= MAX
        && (url.as_str() == "about:blank"
            || (url.username().is_empty()
                && url.password().is_none()
                && url.host().is_some()
                && (url.scheme() == "https"
                    || (url.scheme() == "http" && url.host_str() == Some("127.0.0.1")))))
}

impl EngineHost for Native {
    fn open(&mut self, tab: TabId, url: &Url) -> Result<(), EngineError> {
        self.navigate(tab, url)?;
        self.operation = OPEN;
        Ok(())
    }
    fn activate(&mut self, _: TabId) -> Result<(), EngineError> {
        // Closing the active tab also selects its successor.
        if self.operation != CLOSE {
            self.operation = SELECT;
        }
        Ok(())
    }
    fn navigate(&mut self, _: TabId, url: &Url) -> Result<(), EngineError> {
        if !allowed(url) {
            return Err(EngineError::Unavailable);
        }
        self.url = Some(url.clone());
        self.operation = GO;
        Ok(())
    }
    fn traverse(&mut self, _: TabId, forward: bool) -> Result<(), EngineError> {
        self.operation = if forward { FORWARD } else { BACK };
        Ok(())
    }
    fn reload(&mut self, _: TabId) -> Result<(), EngineError> {
        self.operation = RELOAD;
        Ok(())
    }
    fn close(&mut self, _: TabId) -> Result<(), EngineError> {
        self.operation = CLOSE;
        Ok(())
    }
    fn events(&mut self) -> Vec<EngineEvent> {
        std::mem::take(&mut self.events)
    }
}

type Controller = BrowserController<Native>;
thread_local! {
    static CONTROLLER: RefCell<Option<Controller>> = const { RefCell::new(None) };
}

fn dispatch(state: &mut Option<Controller>, msg: &mut Message) -> Option<()> {
    let text = std::str::from_utf8(msg.text.get(..msg.size as usize)?).ok()?;
    let blank = || Url::parse("about:blank").ok();
    if msg.op == 0 {
        if state.is_some() {
            return None;
        }
        let initial = web(text)
            .filter(|url| url.scheme() == "https" && allowed(url) && address::persistable(url))
            .or_else(blank)?;
        *state = Some(Controller::new(Native::default(), initial).ok()?);
    } else {
        let c = state.as_mut()?;
        let active = c.active();
        let find = |c: &Controller| c.snapshot().tabs.into_iter().find(|t| t.id.key() == msg.id);
        match msg.op {
            OPEN | 10 | 16 if c.snapshot().tabs.len() >= LIMIT => return None,
            13..=15 | 17 => {
                let id = if msg.id == 0 { active } else { find(c)?.id };
                let pos = c.snapshot().tabs.iter().position(|t| t.id == id)?;
                match msg.op {
                    17 => c.move_tab(pos, text.parse().ok()?).ok()?,
                    13 => c.toggle_pin(pos).ok()?,
                    14 => c.move_tab(pos, pos.saturating_sub(1)).ok()?,
                    _ => c
                        .move_tab(pos, (pos + 1).min(c.snapshot().tabs.len() - 1))
                        .ok()?,
                }
                msg.id = id.key();
                msg.size = 0;
                msg.flags = (c.pinned() as u32) << 16
                    | c.snapshot().tabs.iter().position(|t| t.id == id)? as u32;
                return Some(());
            }
            16 => {
                let url = c.active_view()?.url.clone();
                c.new_tab(url).ok()?;
            }
            OPEN if text.is_empty() => {
                c.new_tab(blank()?).ok()?;
            }
            SELECT => c.select_tab(find(c)?.id).ok()?,
            CLOSE => {
                let target = if msg.id == 0 { active } else { find(c)?.id };
                c.close_tab(target).ok()?;
            }
            OPEN | GO => {
                if text.contains('\\')
                    || text.chars().any(char::is_control)
                    || text.contains('@') && !text.contains("://")
                {
                    return None;
                }
                let url = Url::parse(&address(text, pages::engine())?).ok()?;
                if msg.op == OPEN {
                    if !allowed(&url) {
                        return None;
                    }
                    c.new_tab(url).ok()?;
                } else {
                    c.navigate(active, url).ok()?;
                }
            }
            BACK => c.back(active).ok()?,
            FORWARD => c.forward(active).ok()?,
            RELOAD => c.reload(active).ok()?,
            8 | 9 => c.cycle(msg.op == 9).ok()?,
            10 => c.reopen().ok()?,
            11 => {
                let old = find(c)?;
                // Invalid/internal URLs must not leave the previous address
                // eligible for reopening when this tab closes.
                let url = web(text).filter(allowed).or_else(blank)?;
                if msg.flags & 1 == 0 {
                    pages::record(&url);
                }
                c.engine_mut().events.push(EngineEvent::Page(TabView {
                    url,
                    loading: msg.flags & 1 != 0,
                    can_back: msg.flags & 2 != 0,
                    can_forward: msg.flags & 4 != 0,
                    ..old
                }));
                c.poll();
                return Some(());
            }
            12 => {
                c.shutdown();
                pages::apply_update();
                *state = None;
                return Some(());
            }
            _ => return None,
        }
    }
    let c = state.as_mut()?;
    msg.id = c.active().key();
    let engine = c.engine_mut();
    msg.op = std::mem::take(&mut engine.operation);
    msg.size = 0;
    if let Some(url) = engine.url.take() {
        let bytes = url.as_str().as_bytes();
        msg.text.get_mut(..bytes.len())?.copy_from_slice(bytes);
        msg.size = bytes.len() as u32;
    }
    Some(())
}

/// # Safety
/// Caller provides a unique, initialized Message for this synchronous call.
/// No pointers cross the call boundary after return.
#[no_mangle]
pub unsafe extern "C" fn cirrio_dispatch_v1(message: *mut Message) -> bool {
    let Some(msg) = message.as_mut() else {
        return false;
    };
    CONTROLLER.with_borrow_mut(|s| dispatch(s, msg).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn message(op: u32, id: u64, text: &str) -> Message {
        let mut m = Message {
            id,
            op,
            flags: 0,
            size: text.len() as u32,
            text: [0; MAX],
        };
        m.text[..text.len()].copy_from_slice(text.as_bytes());
        m
    }
    #[test]
    fn navigation_events_with_many_tabs() {
        let mut state = None;
        dispatch(&mut state, &mut message(0, 0, "")).unwrap();
        for i in 1..LIMIT {
            dispatch(&mut state, &mut message(OPEN, 0, &format!("https://example.org/{i}"))).unwrap();
        }
        let mut event = message(11, 1, "https://example.org/changed");
        let start = std::time::Instant::now();
        for i in 0..10_000 {
            event.flags = 1 | (i % 2) << 1;
            dispatch(&mut state, &mut event).unwrap();
        }
        eprintln!("10000 background tab events: {:?}", start.elapsed());
        let snapshot = state.unwrap().snapshot();
        assert_eq!(snapshot.active.key(), LIMIT as u64);
        assert_eq!(snapshot.tabs[0].url.as_str(), "https://example.org/changed");
        assert!(snapshot.tabs[0].can_back);
        assert_eq!(snapshot.tabs[1].url.as_str(), "https://example.org/1");
    }
    #[test]
    fn reopen_unvisited_restored_tab() {
        let mut state = None;
        dispatch(&mut state, &mut message(0, 0, "https://a.test/saved")).unwrap();
        dispatch(&mut state, &mut message(OPEN, 0, "")).unwrap();
        dispatch(&mut state, &mut message(CLOSE, 1, "")).unwrap();
        let mut m = message(10, 0, "");
        dispatch(&mut state, &mut m).unwrap();
        assert_eq!(&m.text[..m.size as usize], b"https://a.test/saved");
        for bad in ["http://a.test", "https://a.test/?token=secret", "file:///x"] {
            let mut first = message(0, 0, bad);
            dispatch(&mut None, &mut first).unwrap();
            assert_eq!(&first.text[..first.size as usize], b"about:blank");
        }
    }
    #[test]
    fn commits_and_reopen() {
        let mut state = None;
        for mut m in [
            message(0, 0, ""),
            message(11, 1, "https://a.test/final"),
            message(1, 0, ""),
            message(2, 1, ""),
            message(3, 0, ""),
        ] {
            dispatch(&mut state, &mut m).unwrap();
        }
        let mut m = message(10, 0, "");
        dispatch(&mut state, &mut m).unwrap();
        assert_eq!((m.op, m.id), (OPEN, 3));
        assert_eq!(&m.text[..m.size as usize], b"https://a.test/final");
        assert!(dispatch(&mut state, &mut message(2, 1, "")).is_none());
    }
    #[test]
    fn close_background_by_id_keeps_selection() {
        let mut state = None;
        dispatch(&mut state, &mut message(0, 0, "")).unwrap();
        dispatch(&mut state, &mut message(OPEN, 0, "")).unwrap();
        let mut close = message(CLOSE, 1, "");
        dispatch(&mut state, &mut close).unwrap();
        assert_eq!((close.op, close.id), (CLOSE, 2));
        assert!(dispatch(&mut state, &mut message(CLOSE, 1, "")).is_none());
    }
    #[test]
    fn duplicate_pin_and_reorder_report_visible_indexes() {
        let mut state = None;
        dispatch(&mut state, &mut message(0, 0, "")).unwrap();
        dispatch(&mut state, &mut message(11, 1, "https://a.test/")).unwrap();
        let mut duplicate = message(16, 0, "");
        dispatch(&mut state, &mut duplicate).unwrap();
        assert_eq!((duplicate.op, duplicate.id), (OPEN, 2));
        assert_eq!(
            &duplicate.text[..duplicate.size as usize],
            b"https://a.test/"
        );
        for (op, flags) in [(13, 1 << 16), (13, 0), (15, 1), (14, 0)] {
            let mut action = message(op, 0, "");
            dispatch(&mut state, &mut action).unwrap();
            assert_eq!((action.id, action.flags), (2, flags));
        }
    }
    #[test]
    fn boundary() {
        assert_eq!(std::mem::size_of::<Message>(), 8216);
        let mut state = None;
        dispatch(&mut state, &mut message(0, 0, "")).unwrap();
        for bad in [
            "file:///etc",
            "https://a:b@host.test",
            "http://host.test",
            "a@b.test",
            "javascript:alert(1)",
        ] {
            assert!(dispatch(&mut state, &mut message(GO, 0, bad)).is_none());
            assert!(dispatch(&mut state, &mut message(OPEN, 0, bad)).is_none());
        }
        let mut query = message(GO, 0, "rust language");
        dispatch(&mut state, &mut query).unwrap();
        assert_eq!(
            &query.text[..query.size as usize],
            b"https://html.duckduckgo.com/html/?q=rust+language"
        );
        assert_eq!(
            cirrio::address("rust language", "DuckDuckGo Lite").as_deref(),
            Some("https://html.duckduckgo.com/html/?q=rust+language")
        );
        query.size = u32::MAX;
        assert!(dispatch(&mut state, &mut query).is_none());
        let mut other = message(OPEN, 0, "rust language");
        dispatch(&mut state, &mut other).unwrap();
        assert_eq!(other.op, OPEN);
        assert_eq!(
            &other.text[..other.size as usize],
            b"https://html.duckduckgo.com/html/?q=rust+language"
        );
        for _ in 2..LIMIT {
            dispatch(&mut state, &mut message(OPEN, 0, "")).unwrap();
        }
        assert!(dispatch(&mut state, &mut message(OPEN, 0, "")).is_none());
        assert!(dispatch(&mut state, &mut message(10, 0, "")).is_none());
    }
}
