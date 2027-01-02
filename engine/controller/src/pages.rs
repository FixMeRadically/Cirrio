//! Native WebUI adapter. Only built-in templates enter the script response.
//! Preferences and user text travel separately as JSON, never as executable JS.
use super::{
    chromium::ChromiumEngine,
    private_window,
    profile::{Panel, Profile},
    protection,
};
use crate::preferences::{read_limited, save, template, Settings};
use serde_json::{json, Value};
use std::{cell::RefCell, fs::File, path::Path};
use std::{
    path::PathBuf,
    process::{Child, Command},
    time::Instant,
};
const MAX_STATE: usize = 512 * 1024;
const PAGES: [(&str, &str, Panel); 5] = [
    ("home", "Новая вкладка", Panel::Home),
    ("bookmarks", "Закладки", Panel::Bookmarks),
    ("history", "История", Panel::History),
    ("settings", "Настройки", Panel::Settings),
    ("downloads", "Загрузки", Panel::Downloads),
];
struct Session {
    profile: Profile,
    _lock: File,
    previous: String,
    welcomed: bool,
    updater: Option<Child>,
    last_check: Option<Instant>,
}
fn update_paths() -> Option<(PathBuf, PathBuf)> {
    if private_window() {
        return None;
    }
    let root = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    let exe = std::env::current_exe().ok()?;
    if exe != root.join("Programs/CirrioNativePreview/cirrio_native.exe") {
        return None;
    }
    let helper = exe.with_file_name("cirrio_update.exe");
    helper
        .is_file()
        .then(|| (helper, root.join("CirrioNative/Updates")))
}
pub fn apply_update() {
    if let Some((helper, dir)) = update_paths() {
        if dir.join("ready-native.json").is_file() {
            let _ = Command::new(helper).arg("--apply").current_dir(dir).spawn();
        }
    }
}
impl Session {
    fn checking(&mut self) -> bool {
        if let Some(child) = self.updater.as_mut() {
            if matches!(child.try_wait(), Ok(None)) {
                return true;
            }
            self.updater = None;
        }
        false
    }
    fn check(&mut self, manual: bool) -> Option<()> {
        if self.checking()
            || (!manual
                && self
                    .last_check
                    .is_some_and(|t| t.elapsed().as_secs() < 21600))
        {
            return Some(());
        }
        self.last_check = Some(Instant::now());
        let (helper, _) = update_paths()?;
        self.updater = Some(
            Command::new(helper)
                .arg(if manual { "--check" } else { "--auto" })
                .spawn()
                .ok()?,
        );
        Some(())
    }
}
thread_local! {static SESSION:RefCell<Option<Session>>=const{RefCell::new(None)};}
fn session<T>(run: impl FnOnce(&mut Session) -> Option<T>) -> Option<T> {
    SESSION.with(|slot| {
        let mut slot = slot.try_borrow_mut().ok()?;
        if slot.is_none() {
            let root = super::root()?;
            let session = open(&root)?;
            let _ = std::fs::create_dir_all(root.join("Cirrio/CoreProfile"));
            protection::initialize();
            *slot = Some(session);
        }
        run(slot.as_mut()?)
    })
}
pub(super) fn popup_settings() -> Option<Settings> {
    session(|s| Some(s.profile.settings.clone()))
}
fn open(root: &Path) -> Option<Session> {
    std::fs::create_dir_all(root).ok()?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("layout.lock"))
        .ok()?;
    lock.try_lock().ok()?;
    Profile::recover(root).ok()?;
    crate::preferences::migrate(root).ok()?;
    let old = root.join("layout-v1.json");
    let settings = root.join("settings.json");
    let links = root.join("favorites.json");
    if old.exists() && !settings.exists() {
        let data: Value =
            serde_json::from_slice(&read_limited(&old, MAX_STATE as u64).ok()?).ok()?;
        if !valid_links(data["links"].as_array()?) || !data["settings"].is_object() {
            return None;
        }
        let mut safe = data["settings"].clone();
        safe.as_object_mut()?.remove("directory");
        if !links.exists() {
            save(&links, &data["links"]).ok()?
        }
        save(&settings, &Settings::from(&safe).value()).ok()?;
    }
    // Refuse to overwrite damaged stores with default settings.
    for (path, object) in [
        (settings, true),
        (links, false),
        (root.join("history.json"), false),
        (root.join("downloads.json"), false),
    ] {
        if path.exists() {
            let v: Value =
                serde_json::from_slice(&read_limited(&path, 64 * 1024 * 1024).ok()?).ok()?;
            if (object && !v.is_object()) || (!object && !v.is_array()) {
                return None;
            }
        }
    }
    Some(Session {
        profile: Profile::open(root).ok()?,
        _lock: lock,
        previous: String::new(),
        welcomed: false,
        updater: None,
        last_check: None,
    })
}
pub fn engine() -> &'static str {
    SESSION.with_borrow(|slot| {
        slot.as_ref()
            .map(|s| s.profile.settings.search_engine)
            .unwrap_or("DuckDuckGo Lite")
    })
}
pub fn record(url: &url::Url) {
    if url.scheme() != "https" || !crate::address::persistable(url) || url.as_str().len() > 2048 {
        return;
    }
    SESSION.with_borrow_mut(|slot| {
        let s = slot.as_mut()?;
        if s.previous != url.as_str() {
            s.profile
                .record(url.as_str(), url.host_str().unwrap_or_default());
            s.previous = url.to_string()
        }
        Some(())
    });
}
fn resource(page: usize, script: bool) -> Option<String> {
    let (kind, title, _) = *PAGES.get(page)?;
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
    let head=head.replace("</style>",r#"#settings [data-action=cookies],#settings .row:has([data-action=ask-each-time],[data-action=ask]),#settings .row:has(#vault){display:none!important}</style>"#)
      .replace("Ограничить сторонние cookie", "Сторонние cookie ограничены")
      .replace("Обнови открытые сайты после изменения. Некоторые формы входа могут перестать работать.", "Встроенные сторонние сайты ограничены в доступе к cookie. Некоторые формы входа могут потребовать открыть сайт отдельно.")
      .replace("Cirrio спрашивает перед доступом к камере, микрофону, геолокации и уведомлениям.","Геолокация разрешается до смены вкладки или страницы. Остальные запросы отклоняются.")
      .replace("Для программ и архивов появится дополнительный запрос.","Доступны TXT, PNG, JPEG и WebM до 100 МиБ с подтверждением.")
      .replace("Заполнение остаётся привязано к активному HTTPS-источнику.","Автозаполнение в Preview отключено.")
      .replace("Чтобы очистить также локальное хранилище и базы отдельного сайта, открой его и выбери «Удалить данные сайта» в меню.","");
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
fn state(session: &mut Session, page: usize, action: &str) -> Option<String> {
    let (_, _, panel) = *PAGES.get(page)?;
    let action = if panel == Panel::Settings && action == "update" {
        session.check(true)?;
        "sync"
    } else {
        action
    };
    let p = &mut session.profile;
    let mut engine = ChromiumEngine::default();
    let permitted = if action.starts_with("studio:") {
        panel == Panel::Home && p.settings.changed(action).is_some()
    } else if let Some(raw) = action.strip_prefix("visual:") {
        matches!(panel, Panel::Home | Panel::Settings)
            && action.len() <= 2048
            && serde_json::from_str(raw)
                .ok()
                .is_some_and(|v| crate::preferences::valid_visual(&v))
    } else {
        match panel {
            Panel::Settings => {
                matches!(
                    action,
                    "clear-cache"
                        | "clear-cookies"
                        | "permissions-reset"
                        | "folder"
                        | "default-folder"
                        | "allow"
                        | "remember"
                        | "restore"
                        | "reset"
                        | "https"
                        | "theme"
                        | "motion"
                        | "compact_menu"
                        | "duck"
                        | "duck-lite"
                        | "google"
                        | "yandex"
                        | "columns4"
                        | "columns6"
                        | "columns8"
                        | "corner-round"
                        | "corner-square"
                        | "corner-soft"
                        | "bg-pearl"
                        | "bg-plain"
                        | "bg-mist"
                        | "tint-brand"
                        | "tint-mint"
                        | "tint-mono"
                        | "tint-violet"
                        | "accent0"
                        | "accent1"
                        | "accent2"
                        | "accent3"
                        | "shape0"
                        | "shape1"
                        | "shape2"
                ) || crate::preferences::tile_size_action(action).is_some()
                    || (!private_window()
                    && (matches!(action, "update-threats" | "forget-all-logins")
                        || action.starts_with("forget-login:")))
            }
            Panel::History => action == "clear-history" || action.starts_with("remove-history:"),
            Panel::Downloads => {
                matches!(action, "clear" | "folder")
                    || matches!(
                        action.split_once(':'),
                        Some((
                            "pause" | "resume" | "cancel" | "show" | "forget" | "retry",
                            _
                        ))
                    )
            }
            Panel::Home | Panel::Bookmarks => {
                if let Some(data) = action.strip_prefix("links:") {
                    valid_links(&serde_json::from_str::<Vec<Value>>(data).ok()?)
                } else {
                    panel == Panel::Home
                        && (action == "theme"
                            || action.strip_prefix("board:").is_some_and(|s| {
                                serde_json::from_str(s)
                                    .ok()
                                    .is_some_and(|v| crate::preferences::valid_board(&v))
                            }))
                }
            }
        }
    };
    if action != "sync" {
        if !permitted {
            return None;
        }
        p.action(&mut engine, panel, action);
        if panel == Panel::History {
            session.previous.clear()
        }
    }
    if panel == Panel::Settings {
        p.poll_update()
    }
    let mut result = p.view(panel, &Default::default());
    if panel == Panel::Home && action == "sync" && !session.welcomed && !private_window() {
        result["welcome"] = json!(true);
        session.welcomed = true;
    }
    if panel == Panel::Settings {
        result["version"] = json!(concat!(env!("CARGO_PKG_VERSION"), " · Native Preview"));
        let paths = update_paths();
        result["updateDisabled"] = json!(paths.is_none());
        result["checking"] = json!(session.checking());
        if let Some((_, dir)) = paths {
            if let Ok(bytes) = read_limited(&dir.join("status.txt"), 512) {
                result["releaseState"] = json!(String::from_utf8_lossy(&bytes));
            }
        }
    }
    if let Some(effect) = engine.effect {
        result["effect"] = json!(effect);
    }
    Some(result.to_string())
}
fn picker_purpose(cmd: &str, private: bool) -> Option<u32> {
    Some(match cmd {
        "pick-folder" => super::PICK_FOLDER,
        _ if private => return None,
        "import-bookmarks" => super::PICK_BOOKMARKS,
        "import-history" => super::PICK_HISTORY,
        "import-browser-profile" => super::PICK_BROWSER_PROFILE,
        "import-passwords" => super::PICK_PASSWORDS,
        "backup-profile" => super::PICK_BACKUP,
        "restore-profile" => super::PICK_RESTORE,
        _ => return None,
    })
}
fn pick(action: &str) -> Option<String> {
    let (owner, cmd) = action.split_once(':')?;
    let owner = owner.parse::<usize>().ok()? as *mut std::ffi::c_void;
    if owner.is_null()
        || unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } != owner
    {
        return None;
    }
    let purpose = picker_purpose(cmd, private_window())?;
    let path = unsafe {
        if matches!(
            purpose,
            super::PICK_BOOKMARKS | super::PICK_HISTORY | super::PICK_PASSWORDS
        ) {
            super::pick_file(owner, purpose)
        } else {
            super::pick_directory(owner, purpose)
        }
    };
    if let Ok(path) = path {
        session(|s| {
            let mut engine = ChromiumEngine::default();
            if purpose == super::PICK_FOLDER {
                s.profile.choose_folder(&mut engine, path)
            } else {
                s.profile.selected_path(&mut engine, purpose, &path)
            }
            Some(())
        })?;
    }
    Some("ok".into())
}
fn safe_tabs(input: &Value) -> Option<Value> {
    let rows = input["tabs"].as_array()?;
    if rows.len() > crate::LIMIT {
        return None;
    }
    let mut out = Vec::new();
    for row in rows {
        let url = row.as_str().and_then(crate::web).filter(|u| {
            u.scheme() == "https" && crate::allowed(u) && crate::address::persistable(u)
        });
        out.push(url.map(String::from).unwrap_or_default());
    }
    let groups = input["groups"]
        .as_array()
        .filter(|groups| groups.len() == rows.len())
        .map(|groups| {
            groups
                .iter()
                .map(|v| {
                    v.as_u64()
                        .filter(|n| *n <= crate::LIMIT as u64)
                        .unwrap_or(0)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| vec![0; rows.len()]);
    Some(json!({
        "tabs":out,
        "active":input["active"].as_u64().unwrap_or(0).min(rows.len().saturating_sub(1) as u64),
        "pins":input["pins"].as_u64().unwrap_or(0).min(rows.len() as u64),
        "groups":groups,
        "folded":input["folded"].as_array().into_iter().flatten().take(crate::LIMIT).filter_map(Value::as_u64).filter(|n| (1..=crate::LIMIT as u64).contains(n)).collect::<Vec<_>>()
    }))
}
fn command(op: u32, action: &str) -> Option<String> {
    if op < 10 {
        return resource((op % 5) as usize, op >= 5);
    }
    if op == 20 {
        return pick(action);
    }
    if op == 21 {
        let url = crate::web(action)?;
        if protection::blocked(&url) {
            return None;
        }
        return Some("ok".into());
    }
    session(|s| {
        if op < 15 {
            return state(s, (op - 10) as usize, action);
        }
        let p = &mut s.profile;
        match op {
            15 => Some(
                json!({
                    "path": p.directory(),
                    "allow": p.settings.allow_downloads,
                    "dark": p.settings.dark_mode,
                    "motion": p.settings.motion && p.settings.visual["motion"] != "none",
                    "accentCustom": p.settings.visual["accentCustom"].as_str()
                        .and_then(|hex| u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()),
                    "tabs": p.settings.visual["tabs"], "shapes": p.settings.visual["shapes"], "accent":p.settings.visual["accent"], "buttons":p.settings.visual["buttons"],
                    "https": p.settings.https_only,
                    "restore": p.settings.restore,
                    "private": private_window()
                })
                .to_string(),
            ),
            16 if p.settings.restore && !private_window() => {
                let bytes = read_limited(&p.root.join("tabs.json"), MAX_STATE as u64).ok()?;
                let v = serde_json::from_slice(&bytes).ok()?;
                Some(safe_tabs(&v)?.to_string())
            }
            17 if p.settings.restore && !private_window() => {
                let v = safe_tabs(&serde_json::from_str(action).ok()?)?;
                save(&p.root.join("tabs.json"), &v).ok()?;
                Some("ok".into())
            }
            18 => {
                let v: Value = serde_json::from_str(action).ok()?;
                let url = crate::web(v["url"].as_str()?)?;
                if !crate::allowed(&url) || !crate::address::persistable(&url) {
                    return None;
                }
                p.bookmark(&url, v["title"].as_str()?).ok()?;
                Some(if p.marked(&url) { "added" } else { "removed" }.into())
            }
            19 => {
                let v: Value = serde_json::from_str(action).ok()?;
                p.download(true, &v);
                p.download(false, &v);
                Some("ok".into())
            }
            22 if !action.is_empty() && !private_window() => p.suggest(action),
            23 => {
                protection::poll();
                let _ = s.check(false);
                Some("ok".into())
            }
            _ => None,
        }
    })
}
/// # Safety
/// Caller provides exclusive, valid, non-overlapping input and output buffers.
#[no_mangle]
pub unsafe extern "C" fn cirrio_page_v1(
    op: u32,
    input: *const u8,
    len: usize,
    output: *mut u8,
    cap: usize,
) -> usize {
    if input.is_null() || output.is_null() || len > MAX_STATE {
        return 0;
    }
    let Ok(action) = std::str::from_utf8(std::slice::from_raw_parts(input, len)) else {
        return 0;
    };
    let Some(body) = command(op, action).filter(|v| v.len() <= cap) else {
        return 0;
    };
    std::ptr::copy_nonoverlapping(body.as_ptr(), output, body.len());
    body.len()
}

#[cfg(test)]
mod tests {
    #[test]
    fn import_picker_requires_regular_window_and_exact_action() {
        assert_eq!(super::picker_purpose("import-browser-profile", false), Some(super::super::PICK_BROWSER_PROFILE));
        for cmd in ["import-browser-profile", "import-passwords", "import-history", "import-bookmarks"] {
            assert_eq!(super::picker_purpose(cmd, true), None);
        }
        assert_eq!(super::picker_purpose("import-browser-profile:folder", false), None);
    }
    use super::*;
    #[test]
    fn restore_keeps_order_without_replaying_secrets_or_invalid_schemes() {
        let rows = json!({"active": 100, "pins": 100, "tabs": [
            "https://a.test/path", "http://127.0.0.1/", "file:///test",
            "https://a.test/?token=example", "https://a.test/#access_token=x",
            "https://user:pass@a.test/", "chrome://cirrio/settings",
            format!("https://a.test/{}", "a".repeat(8192))
        ]});
        let safe = safe_tabs(&rows).unwrap();
        assert_eq!(
            safe["tabs"],
            json!(["https://a.test/path", "", "", "", "", "", "", ""])
        );
        assert_eq!(safe["active"], 7);
        assert_eq!(safe["pins"], 8);
        assert_eq!(safe["groups"], json!([0, 0, 0, 0, 0, 0, 0, 0]));
        let grouped = json!({"tabs":["","","",""], "groups":[4,2,-1,65], "folded":[2,0,65]});
        assert_eq!(safe_tabs(&grouped).unwrap()["folded"], json!([2]));
        assert_eq!(safe_tabs(&grouped).unwrap()["groups"], json!([4, 2, 0, 0]));
        assert!(safe_tabs(&json!({"tabs":vec!["";crate::LIMIT+1]})).is_none());
    }

    #[test]
    fn history_import_deduplicates_before_commit() {
        let root = std::env::temp_dir().join(format!("cirrio-takeout-{}", std::process::id()));
        let mut session = open(&root).unwrap();
        let file = root.join("BrowserHistory.json");
        std::fs::write(
            &file,
            json!({"Browser History":[
                {"url":"https://safe.example/a","time_usec":21000000},
                {"url":"https://safe.example/a","time_usec":41000000},
                {"url":"https://safe.example/?token=hidden"},
                {"url":"javascript:alert(1)"}
            ]})
            .to_string(),
        )
        .unwrap();
        assert_eq!(session.profile.import_history(&file), Ok(1));
        assert!(session.profile.import_history(&file).is_err());
        let history: Value =
            serde_json::from_slice(&read_limited(&root.join("history.json"), 8192).unwrap())
                .unwrap();
        assert_eq!(history[0]["time"], 41);
        assert_eq!(history.as_array().unwrap().len(), 1);
        drop(session);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn preview_layout_migrates_once_without_inheriting_download_path() {
        let root = std::env::temp_dir().join(format!("cirrio-layout-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let old = root.join("layout-v1.json");
        let links = json!([{"url":"https://example.org/","title":"Existing"}]);
        save(
            &old,
            &json!({"links":links, "settings":{"dark_mode":true,"directory":root}}),
        )
        .unwrap();
        let mut session = open(&root).unwrap();
        assert!(open(&root).is_none());
        assert!(session.profile.settings.dark_mode);
        assert_eq!(session.profile.directory(), root.join("Downloads"));
        let data: Value = serde_json::from_str(&state(&mut session, 1, "sync").unwrap()).unwrap();
        assert_eq!(data["links"], links);
        state(&mut session, 3, "theme").unwrap();
        drop(session);
        assert!(!open(&root).unwrap().profile.settings.dark_mode);
        assert!(old.exists());
        std::fs::remove_dir_all(root).unwrap();
    }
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
    fn all_tile_sizes_roundtrip_from_settings_to_home() {
        let root = std::env::temp_dir().join(format!("cirrio-size-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut session = open(&root).unwrap();
        for size in [44, 56, 68, 84, 100] {
            let action = format!("size{size}");
            let raw = state(&mut session, 3, &action).expect(&action);
            assert_eq!(serde_json::from_str::<Value>(&raw).unwrap()["settings"]["tile_size"], size);
            drop(session);
            session = open(&root).unwrap();
            let home = state(&mut session, 0, "sync").unwrap();
            assert_eq!(serde_json::from_str::<Value>(&home).unwrap()["size"], size);
        }
        for invalid in ["size52", "size0", "size044", "size255", "size44x"] {
            assert!(state(&mut session, 3, invalid).is_none());
        }
        drop(session);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn page_scope_persistence_and_corruption() {
        let root = std::env::temp_dir().join(format!("cirrio-pages-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut session = open(&root).unwrap();
        for action in [
            "ask",
            "ask-each-time",
            "backup-profile",
            "update-source",
            "shell",
            "update",
            "cookies",
        ] {
            assert!(state(&mut session, 3, action).is_none());
        }
        assert!(state(&mut session, 2, "theme").is_none());
        assert!(state(&mut session, 0, "board:[{}]").is_none());
        let studio = r#"studio:{"visual":{"clock":"dial"},"board":[{"kind":"clock","style":"bold","text":"","x":1,"y":1,"w":8,"h":6}]}"#;
        for page in 1..=4 {
            assert!(state(&mut session, page, studio).is_none());
        }
        state(&mut session, 0, studio).unwrap();
        drop(session);
        let mut session = open(&root).unwrap();
        for invalid in [
            r#"studio:{"visual":{"clock":"light"},"board":[{}]}"#,
            r#"studio:{"visual":{"https_only":false},"board":[]}"#,
            r#"studio:{"visual":{},"board":[],"directory":"bad"}"#,
        ] {
            assert!(state(&mut session, 0, invalid).is_none());
        }
        assert_eq!(session.profile.settings.visual["clock"], "dial");
        assert_eq!(session.profile.settings.board[0]["style"], "bold");
        let visual = r##"visual:{"name":"Тест","buttons":"glow","tabs":"glass","greeting":true,"accentCustom":"#AA013d","backgroundCustom":"#000000"}"##;
        for page in [1, 2, 4] {
            assert!(state(&mut session, page, visual).is_none());
        }
        for page in [0, 3] {
            assert!(state(&mut session, page, r#"visual:{"https_only":false}"#).is_none());
            for bad in ["", "#abc", "#00000000", "#12345g", "url(x)", "1234567"] {
                for key in ["accentCustom", "backgroundCustom"] {
                    let invalid = format!("visual:{}", json!({ (key):bad }));
                    assert!(state(&mut session, page, &invalid).is_none());
                }
            }
            state(&mut session, page, visual).unwrap();
        }
        drop(session);
        let mut session = open(&root).unwrap();
        assert_eq!(session.profile.settings.visual["name"], "Тест");
        assert_eq!(session.profile.settings.visual["accentCustom"], "#AA013d");
        assert_eq!(session.profile.settings.visual["backgroundCustom"], "#000000");
        assert!(session.profile.settings.https_only);
        assert!(state(
            &mut session,
            0,
            r#"links:[{"title":"x","url":"https://example.org/?token=test"}]"#
        )
        .is_none());
        state(&mut session, 3, "theme").unwrap();
        state(&mut session, 3, "google").unwrap();
        state(
            &mut session,
            0,
            r#"links:[{"title":"</script>","url":"https://example.org/"}]"#,
        )
        .unwrap();
        let data: Value = serde_json::from_str(&state(&mut session, 0, "sync").unwrap()).unwrap();
        assert_eq!(data["dark"], true);
        assert_eq!(data["engine"], "Google");
        assert_eq!(data["links"][0]["title"], "</script>");
        drop(session);
        let file = root.join("settings.json");
        std::fs::write(&file, b"{").unwrap();
        assert!(open(&root).is_none());
        assert_eq!(std::fs::read(&file).unwrap(), b"{");
        std::fs::remove_file(file).unwrap();
        std::fs::remove_file(root.join("layout.lock")).unwrap();
        std::fs::remove_file(root.join("sealed-v1")).unwrap();
        std::fs::remove_file(root.join("favorites.json")).unwrap();
        std::fs::remove_dir(root.join("Downloads")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
