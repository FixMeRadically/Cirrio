//! Native WebUI adapter. Only built-in templates enter the script response.
//! Preferences and user text travel separately as JSON, never as executable JS.
use crate::preferences::{default_links, read_limited, save, template, Settings};
use serde_json::{json, Value};
use std::{cell::RefCell, path::Path};

const PAGES: [(&str, &str); 4] = [
    ("home", "Новая вкладка"),
    ("bookmarks", "Закладки"),
    ("history", "История"),
    ("settings", "Настройки"),
];
const MAX_STATE: usize = 512 * 1024;
thread_local! {
    static SEARCH: RefCell<&'static str> = const {RefCell::new("DuckDuckGo")};
    static RECENT: RefCell<Vec<Value>> = const {RefCell::new(Vec::new())};
}
pub fn engine() -> &'static str {
    SEARCH.with_borrow(|s| *s)
}
pub fn record(url: &url::Url) {
    if url.scheme() != "https" || !crate::address::persistable(url) || url.as_str().len() > 2048 {
        return;
    }
    RECENT.with_borrow_mut(|rows| {
        if rows.first().is_some_and(|v| v["url"] == url.as_str()) {
            return;
        }
        rows.retain(|v| v["url"] != url.as_str());
        rows.insert(0, json!({"title":url.host_str(),"url":url.as_str()}));
        rows.truncate(100);
    })
}

fn resource(page: usize, script: bool) -> Option<String> {
    let (kind, title) = *PAGES.get(page)?;
    let source = template(kind, title, false);
    let (before, tail) = source.split_once("<script>")?;
    let (js, end) = tail.split_once("</script>")?;
    if script {
        return Some(format!(
            "{js}\n{}",
            include_str!("../../../engine/native/bridge.js")
        ));
    }
    let head = before.replace("script-src 'unsafe-inline'", "script-src 'self'");
    // Only the appearance and search sections are connected in Preview.
    let head = if kind == "settings" {
        head.replace("</style>", "#settings section:not(:first-of-type),#settings .row:has([data-action=restore]),header [data-action=update]{display:none!important}</style>")
    } else {
        head
    };
    Some(format!(r#"{head}<script src="/{kind}.js"></script>{end}"#))
}
fn valid_links(links: &[Value]) -> bool {
    links.len() <= 400
        && links.iter().all(|v| {
            v.as_object().is_some_and(|o| o.len() == 2)
                && v["title"]
                    .as_str()
                    .is_some_and(|t| !t.trim().is_empty() && t.chars().count() <= 80)
                && v["url"]
                    .as_str()
                    .and_then(crate::web)
                    .is_some_and(|u| crate::allowed(&u) && crate::address::persistable(&u))
        })
}
fn state(root: &Path, page: usize, action: &str) -> Option<String> {
    let (kind, _) = *PAGES.get(page)?;
    std::fs::create_dir_all(root).ok()?;
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("layout.lock"))
        .ok()?;
    lock.try_lock().ok()?;
    let path = root.join("layout-v1.json");
    let (mut prefs, mut links) = match read_limited(&path, MAX_STATE as u64) {
        Ok(bytes) => {
            let value: Value = serde_json::from_slice(&bytes).ok()?;
            let links = value["links"].as_array()?;
            if !valid_links(links) || !value["settings"].is_object() {
                return None;
            }
            // Never probe file system paths supplied by a WebUI profile.
            let mut raw = value["settings"].clone();
            raw.as_object_mut()?.remove("directory");
            (Settings::from(&raw), links.clone())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            (Settings::from(&Value::Null), default_links())
        }
        _ => return None,
    };
    match action {
        "sync" => {}
        "clear-history" if kind == "history" => RECENT.with_borrow_mut(Vec::clear),
        s if kind == "history" && s.starts_with("remove-history:") => {
            RECENT.with_borrow_mut(|rows| rows.retain(|v| v["url"] != s[15..]));
        }
        s => {
            match s {
                "theme" if kind == "home" => prefs = prefs.changed(s)?,
                s if kind == "home" && s.starts_with("board:") => prefs = prefs.changed(s)?,
                s if matches!(kind, "home" | "bookmarks") && s.starts_with("links:") => {
                    links = serde_json::from_str(&s[6..]).ok()?;
                    if !valid_links(&links) {
                        return None;
                    }
                }
                "duck" | "google" | "yandex" | "theme" | "motion" | "compact_menu" | "columns4"
                | "columns6" | "columns8" | "size52" | "size68" | "size84" | "corner-round"
                | "corner-square" | "corner-soft" | "bg-pearl" | "bg-plain" | "bg-mist"
                | "tint-brand" | "tint-mint" | "tint-mono" | "tint-violet" | "accent0"
                | "accent1" | "accent2" | "accent3" | "shape0" | "shape1" | "shape2"
                    if kind == "settings" =>
                {
                    prefs = prefs.changed(s)?
                }
                _ => return None,
            }
            let data = json!({"settings":prefs.value(),"links":links});
            if serde_json::to_vec_pretty(&data).ok()?.len() > MAX_STATE {
                return None;
            }
            save(&path, &data).ok()?;
        }
    }
    SEARCH.set(prefs.search_engine);
    if kind == "settings" {
        return Some(
            json!({"settings":prefs.value(),"message":"","version":"Native Preview"}).to_string(),
        );
    }
    let history = if kind == "history" {
        RECENT.with_borrow(Clone::clone)
    } else {
        Vec::new()
    };
    Some(json!({"dark":prefs.dark_mode,"engine":prefs.search_engine,"columns":prefs.tile_columns,"corner":prefs.corner_style,
        "motion":prefs.motion,"menu_accent":prefs.menu_accent,"menu_shape":prefs.menu_shape,"compact_menu":prefs.compact_menu,
        "backdrop":prefs.backdrop,"size":prefs.tile_size,"tint":prefs.tint,"board":prefs.board,"links":links,"history":history,"message":"","private":false}).to_string())
}

/// # Safety
/// Caller provides non-overlapping input and output buffers valid for the
/// supplied lengths for the duration of this synchronous call.
#[no_mangle]
pub unsafe extern "C" fn cirrio_page_v1(
    op: u32,
    input: *const u8,
    len: usize,
    output: *mut u8,
    cap: usize,
) -> usize {
    if input.is_null() || output.is_null() || len > MAX_STATE || op >= 12 {
        return 0;
    }
    let Ok(action) = std::str::from_utf8(std::slice::from_raw_parts(input, len)) else {
        return 0;
    };
    let page = (op % 4) as usize;
    let result = if op < 8 {
        resource(page, op >= 4)
    } else {
        std::env::var_os("LOCALAPPDATA")
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .and_then(|p| state(&p.join("CirrioNative/Preview"), page, action))
    };
    let Some(s) = result.filter(|s| s.len() <= cap) else {
        return 0;
    };
    std::ptr::copy_nonoverlapping(s.as_ptr(), output, s.len());
    s.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_pages_share_assets_without_inline_scripts() {
        for n in 0..PAGES.len() {
            let html = resource(n, false).unwrap();
            let script = resource(n, true).unwrap();
            assert!(html.contains("script-src 'self'"));
            assert!(!html.contains("<script>") && !html.contains("@wall"));
            assert!(script.contains("window.syncCirrio") && !script.contains("innerHTML"));
            if n == 0 {
                assert!(html.contains("brand-github.com") && script.contains("syncBoard"))
            }
        }
    }
    #[test]
    fn page_scope_persistence_and_corruption() {
        let root = std::env::temp_dir().join(format!("cirrio-pages-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        for action in [
            "allow",
            "https",
            "backup-profile",
            "restore",
            "folder",
            "update",
            "cookies",
        ] {
            assert!(state(&root, 3, action).is_none());
        }
        assert!(state(&root, 2, "theme").is_none());
        assert!(state(&root, 0, "board:[{}]").is_none());
        assert!(state(
            &root,
            0,
            r#"links:[{"title":"x","url":"https://example.org/?token=test"}]"#
        )
        .is_none());
        state(&root, 3, "theme").unwrap();
        state(&root, 3, "google").unwrap();
        state(
            &root,
            0,
            r#"links:[{"title":"</script>","url":"https://example.org/"}]"#,
        )
        .unwrap();
        let data: Value = serde_json::from_str(&state(&root, 0, "sync").unwrap()).unwrap();
        assert_eq!(data["dark"], true);
        assert_eq!(data["engine"], "Google");
        assert_eq!(data["links"][0]["title"], "</script>");
        let file = root.join("layout-v1.json");
        std::fs::write(&file, b"{").unwrap();
        assert!(state(&root, 0, "theme").is_none());
        assert_eq!(std::fs::read(&file).unwrap(), b"{");
        std::fs::remove_file(file).unwrap();
        std::fs::remove_file(root.join("layout.lock")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
