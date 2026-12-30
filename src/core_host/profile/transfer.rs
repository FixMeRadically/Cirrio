use super::*;
use crate::core_host::{
    PICK_BACKUP, PICK_BOOKMARKS, PICK_BROWSER_PROFILE, PICK_HISTORY, PICK_PASSWORDS, PICK_RESTORE,
};
use std::os::windows::fs::MetadataExt;

const INVALID: &str = "Копия повреждена или неполна. Выбери папку с четырьмя файлами профиля.";
const WRITE_ERROR: &str = "Не удалось записать профиль. Проверь свободное место и права на папку.";

struct Transfer {
    settings: Settings,
    links: Vec<Value>,
    recent: Vec<Value>,
    items: Vec<Value>,
}

fn regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & 0x400 == 0)
}
fn load(dir: &Path, name: &str, limit: u64) -> Result<Value, &'static str> {
    let path = dir.join(name);
    if !regular(&path) {
        return Err(INVALID);
    }
    serde_json::from_slice(&read_limited(&path, limit).map_err(|_| INVALID)?).map_err(|_| INVALID)
}
const FILES: [&str; 4] = [
    "favorites.json",
    "history.json",
    "downloads.json",
    "settings.json",
];
const APPEARANCE: [&str; 12] = [
    "dark_mode",
    "board",
    "visual",
    "motion",
    "menu_accent",
    "menu_shape",
    "compact_menu",
    "tile_size",
    "tint",
    "backdrop",
    "tile_columns",
    "corner_style",
];

fn portable(v: &Value) -> Option<Url> {
    cirrio::web(v.as_str()?).filter(|u| {
        u.query().is_none() && u.fragment().is_none() && super::super::protection::persistable(u)
    })
}

const MARKER: &[u8] = b"Cirrio restore v1";
fn owned(path: &Path) -> bool {
    let file = path.join("journal");
    regular(path) && regular(&file) && read_limited(&file, 64).is_ok_and(|v| v == MARKER)
}
fn discard(stage: &Path) -> io::Result<()> {
    if !owned(stage) {
        return fs::remove_dir(stage);
    }
    for entry in fs::read_dir(stage)? {
        let entry = entry?;
        if entry.file_name() != "journal" && entry.file_type()?.is_file() {
            fs::remove_file(entry.path())?;
        }
    }
    fs::remove_file(stage.join("journal"))?;
    fs::remove_dir(stage)
}

// Only a fully staged directory can become pending. Keep the originals
// until the entire rollback succeeds, including across a second interruption.
pub(super) fn recover(root: &Path) -> io::Result<()> {
    let stage = root.join("restore.preparing");
    let pending = root.join("restore.pending");
    if stage.try_exists()? {
        if !regular(&stage) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        discard(&stage)?;
    }
    if !pending.try_exists()? {
        return Ok(());
    }
    if !owned(&pending) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    for file in FILES.into_iter().rev() {
        // An unconsumed new file means the live file was never replaced.
        if pending.join(file).try_exists()? {
            continue;
        }
        let old = pending.join(format!("{file}.old"));
        let absent = pending.join(format!("{file}.absent"));
        let live = root.join(file);
        if regular(&old) && old.is_file() && !absent.try_exists()? {
            let tmp = pending.join(format!("{file}.rollback"));
            if tmp.try_exists()? {
                fs::remove_file(&tmp)?;
            }
            fs::copy(&old, &tmp)?;
            fs::File::options().write(true).open(&tmp)?.sync_all()?;
            fs::rename(tmp, live)?;
        } else if regular(&absent) && absent.is_file() && !old.try_exists()? {
            if live.try_exists()? {
                fs::remove_file(live)?;
            }
        } else {
            return Err(io::ErrorKind::InvalidData.into());
        }
        #[cfg(test)]
        tests::interrupt("rollback", file);
    }
    fs::rename(pending, &stage)?;
    discard(&stage)
}

impl Profile {
    // Expose the backup under its final name only after every file is durable.
    pub(super) fn publish_backup(&self, parent: &Path, stamp: u128) -> io::Result<()> {
        use io::Write;
        let target = parent.join(format!("Cirrio-profile-backup-{stamp}"));
        let stage = parent.join(format!(
            ".cirrio-backup-{stamp}-{}.partial",
            std::process::id()
        ));
        fs::create_dir(&stage)?;
        let mut created = Vec::new();
        let result = (|| {
            for (name, data) in self.export_records() {
                let path = stage.join(name);
                let mut file = fs::File::create_new(&path)?;
                created.push(path);
                file.write_all(&serde_json::to_vec_pretty(&data)?)?;
                file.sync_all()?;
            }
            if target.try_exists()? {
                return Err(io::ErrorKind::AlreadyExists.into());
            }
            fs::rename(&stage, target)
        })();
        if result.is_err() && regular(&stage) {
            for file in created {
                let _ = fs::remove_file(file);
            }
            let _ = fs::remove_dir(stage);
        }
        result
    }

    pub(super) fn export_records(&self) -> [(&'static str, Value); 4] {
        let settings = self.settings.value();
        let mut prefs = json!({});
        for key in APPEARANCE {
            prefs[key] = settings[key].clone();
        }
        if let Some(v) = prefs["visual"].as_object_mut() {
            v.remove("name");
        }
        if let Some(rows) = prefs["board"].as_array_mut() {
            rows.retain(|row| {
                row["kind"] != "note" && (row["kind"] != "link" || portable(&row["text"]).is_some())
            });
        }
        let links: Vec<_> = self
            .links
            .iter()
            .filter_map(|row| {
                let url = portable(&row["url"])?;
                Some(json!({"title":row["title"].as_str()?,"url":url.as_str()}))
            })
            .collect();
        let history: Vec<_> = self
            .recent
            .iter()
            .filter(|_| self.settings.remember)
            .filter_map(|row| {
                let url = portable(&row["url"])?;
                Some(
                    json!({"title":url.host_str()?,"url":url.as_str(),"time":row["time"].as_u64()}),
                )
            })
            .collect();
        let items:Vec<_>=self.items.iter().filter_map(|row|{
            let source=row["source"].as_str().and_then(cirrio::web).map(|u|u.origin().ascii_serialization());
            Some(json!({"guid":row["guid"].as_str()?,"name":row["name"].as_str()?,"source":source,
                "time":row["time"].as_u64(),"received":row["received"].as_u64()}))
        }).collect();
        [
            (FILES[0], json!(links)),
            (FILES[1], json!(history)),
            (FILES[2], json!(items)),
            (FILES[3], prefs),
        ]
    }
    // Paths come directly from the native picker, never from renderer strings.
    pub(crate) fn selected_path(&mut self, engine: &mut ChromiumEngine, purpose: u32, path: &Path) {
        if crate::core_host::private_window() {
            return;
        }
        let result = match purpose {
            PICK_BOOKMARKS => self
                .import_bookmarks(path)
                .map(|n| format!("Добавлено закладок: {n}")),
            PICK_HISTORY => self
                .import_history(path)
                .map(|n| format!("Добавлено записей истории: {n}")),
            PICK_PASSWORDS => super::super::vault::import_passwords(&self.root, path)
                .map(|n| format!("Импортировано записей паролей: {n}")),
            PICK_BROWSER_PROFILE => self.import_browser_profile(path),
            PICK_BACKUP => self
                .backup_to(path)
                .map(|_| "Резервная копия профиля создана".to_owned()),
            PICK_RESTORE => self.prepare_transfer(path).and_then(|next| {
                engine.configure(&next.settings).map_err(|_| WRITE_ERROR)?;
                let result = self.install_transfer(next);
                if result.is_err() {
                    let _ = engine.configure(&self.settings);
                }
                result
            }),
            _ => return,
        };
        self.message = (Panel::Settings, result.unwrap_or_else(str::to_owned));
        self.revision += 1;
    }

    fn browser_file(root: &Path, names: &[&str]) -> Option<PathBuf> {
        let mut queue = vec![(root.to_path_buf(), 0u8)];
        let mut visited = 0usize;
        while let Some((dir, depth)) = queue.pop() {
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            for entry in entries.flatten() {
                visited += 1;
                if visited > 256 { return None; }
                let path = entry.path();
                let Ok(meta) = fs::symlink_metadata(&path) else { continue };
                if meta.file_attributes() & 0x400 != 0 { continue; }
                if meta.is_file() {
                    let name = entry.file_name();
                    if names.iter().any(|wanted| name.eq_ignore_ascii_case(wanted)) {
                        return Some(path);
                    }
                } else if meta.is_dir() && depth < 3 {
                    queue.push((path, depth + 1));
                }
            }
        }
        None
    }

    fn import_browser_profile(&mut self, root: &Path) -> Result<String, &'static str> {
        if !local_directory(root) || !regular(root) {
            return Err("Выбери папку профиля на локальном диске");
        }
        let bookmarks = Self::browser_file(
            root,
            &["Bookmarks", "bookmarks.html", "bookmarks.json", "Bookmarks.html"],
        );
        let history = Self::browser_file(
            root,
            &["history.json", "History.json", "BrowserHistory.json"],
        );
        let passwords = Self::browser_file(
            root,
            &["passwords.csv", "Passwords.csv", "Login Data.csv"],
        );
        let mut b = 0usize;
        let mut h = 0usize;
        let mut p = 0usize;
        if let Some(path) = bookmarks {
            b = self.import_bookmarks(&path).unwrap_or_default();
        }
        if let Some(path) = history {
            h = self.import_history(&path).unwrap_or_default();
        }
        if let Some(path) = passwords {
            p = super::super::vault::import_passwords(&self.root, &path).unwrap_or_default();
        }
        if b == 0 && h == 0 && p == 0 {
            return Err("В папке не найдены новые экспортированные данные. Для истории и паролей используй JSON и CSV экспорт браузера.");
        }
        Ok(format!("Импорт завершён. Закладки: {b}, история: {h}, пароли: {p}. Cookies, сессии и разрешения не переносились."))
    }

    fn prepare_transfer(&self, dir: &Path) -> Result<Transfer, &'static str> {
        if !local_directory(dir)
            || !regular(dir)
            || dir
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("partial"))
        {
            return Err(INVALID);
        }
        if self.items.iter().any(|d| d["state"] == "inProgress") {
            return Err("Дождись завершения загрузок.");
        }
        let raw = load(dir, "settings.json", 256 * 1024)?;
        if !raw["dark_mode"].is_boolean() || !valid_board(&raw["board"]) {
            return Err(INVALID);
        }
        // Copy only appearance keys. In particular do not probe any imported directory.
        let mut settings = self.settings.value();
        let local_name = self.settings.visual.get("name");
        for key in APPEARANCE {
            if let Some(v) = raw.get(key) {
                settings[key] = v.clone();
            }
        }
        if let Some(fields) = settings["visual"].as_object_mut() {
            fields.remove("name");
            if let Some(name) = local_name {
                fields.insert("name".into(), name.clone());
            }
        }
        let mut next = Transfer {
            settings: Settings::from(&settings),
            links: self.links.clone(),
            recent: self.recent.clone(),
            items: self.items.clone(),
        };
        let favorites = load(dir, "favorites.json", 8 * 1024 * 1024)?;
        for row in favorites
            .as_array()
            .filter(|v| v.len() <= 400)
            .ok_or(INVALID)?
        {
            Self::import_candidate(
                &mut next.links,
                row["title"].as_str().ok_or(INVALID)?,
                row["url"].as_str().ok_or(INVALID)?,
            );
        }
        let history = load(dir, "history.json", 32 * 1024 * 1024)?;
        for row in history
            .as_array()
            .filter(|v| v.len() <= 2000)
            .ok_or(INVALID)?
        {
            if !self.settings.remember || next.recent.len() >= 2000 {
                break;
            }
            let Some(url) = row["url"]
                .as_str()
                .and_then(cirrio::web)
                .filter(super::super::protection::persistable)
            else {
                continue;
            };
            if !next.recent.iter().any(|v| v["url"] == url.as_str()) {
                let title: String = row["title"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .take(256)
                    .collect();
                next.recent.push(json!({"url":url.as_str(),"title":title,"time":row["time"].as_u64().unwrap_or(0)}));
            }
        }
        let downloads = load(dir, "downloads.json", 4 * 1024 * 1024)?;
        for row in downloads
            .as_array()
            .filter(|v| v.len() <= 512)
            .ok_or(INVALID)?
        {
            if next.items.len() >= 200 {
                break;
            }
            let Some(id) = row["guid"].as_str().filter(|s| {
                !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_digit() || b == b'-')
            }) else {
                continue;
            };
            if next.items.iter().any(|v| v["guid"] == id) {
                continue;
            }
            let Some(name) = row["name"].as_str().filter(|n| {
                n.len() <= 1024
                    && !n.chars().any(|c| {
                        c.is_control()
                            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    })
            }) else {
                continue;
            };
            let source = row["source"]
                .as_str()
                .and_then(cirrio::web)
                .map(|s| s.origin().ascii_serialization())
                .unwrap_or_default();
            next.items.push(json!({"guid":id,"name":name,"source":source,"received":row["received"].as_u64().unwrap_or(0),"time":row["time"].as_u64().unwrap_or(0),"state":"archived"}));
        }
        Ok(next)
    }

    fn install_transfer(&mut self, next: Transfer) -> Result<String, &'static str> {
        let records = [
            ("favorites.json", json!(next.links)),
            ("history.json", json!(next.recent)),
            ("downloads.json", json!(next.items)),
            ("settings.json", next.settings.value()),
        ];
        let stage = self.root.join("restore.preparing");
        let pending = self.root.join("restore.pending");
        if pending.try_exists().map_err(|_| WRITE_ERROR)? {
            return Err("Перезапусти Cirrio для восстановления профиля.");
        }
        fs::create_dir(&stage).map_err(|_| WRITE_ERROR)?;
        let result = (|| -> io::Result<()> {
            use std::io::Write;
            let mut marker = fs::File::create_new(stage.join("journal"))?;
            marker.write_all(MARKER)?;
            marker.sync_all()?;
            drop(marker);
            for (file, value) in &records {
                save(&stage.join(file), value)?;
                let live = self.root.join(file);
                if live.try_exists()? {
                    if !regular(&live) || !live.is_file() {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    let old = stage.join(format!("{file}.old"));
                    fs::copy(&live, &old)?;
                    fs::File::options().write(true).open(old)?.sync_all()?;
                } else {
                    fs::File::create_new(stage.join(format!("{file}.absent")))?.sync_all()?;
                }
            }
            fs::rename(&stage, &pending)?;
            for file in FILES {
                fs::rename(pending.join(file), self.root.join(file))?;
                #[cfg(test)]
                tests::interrupt("replace", file);
            }
            // Single directory rename is the commit point.
            fs::rename(&pending, &stage)?;
            #[cfg(test)]
            tests::interrupt("commit", "");
            Ok(())
        })();
        if result.is_err() {
            recover(&self.root).map_err(|_| {
                "Не удалось завершить откат. Закрой Cirrio и перезапусти его для восстановления."
            })?;
            return Err(WRITE_ERROR);
        }
        let _ = discard(&stage);
        let message = format!(
            "Профиль восстановлен. Добавлено закладок: {}, страниц: {}, записей загрузок: {}.",
            next.links.len() - self.links.len(),
            next.recent.len() - self.recent.len(),
            next.items.len() - self.items.len()
        );
        self.settings = next.settings;
        self.links = next.links;
        self.recent = next.recent;
        self.items = next.items;
        Ok(message)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    thread_local! {
        static STOP: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    }

    pub(super) fn interrupt(phase: &str, file: &str) {
        if STOP.with(|s| *s.borrow() == format!("{phase}/{file}")) {
            // End the child without unwinding, dropping a transaction, or running cleanup.
            std::process::exit(86);
        }
    }

    #[test]
    fn browser_profile_import_scans_only_known_exports() {
        let root = env::temp_dir().join(format!(
            "cirrio-browser-import-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let source = root.join("Chrome").join("Default");
        fs::create_dir_all(&source).unwrap();
        fs::write(
            source.join("Bookmarks"),
            br#"{"roots":{"bookmark_bar":{"children":[{"type":"url","name":"Safe","url":"https://safe.example/"},{"type":"url","name":"Secret","url":"https://safe.example/two"}]}}}"#,
        )
        .unwrap();
        fs::write(
            source.join("history.json"),
            br#"[{"title":"Article","url":"https://news.example/article","time":12},{"title":"Bad","url":"file:///private","time":13}]"#,
        )
        .unwrap();
        fs::write(source.join("Cookies"), b"PRIVATE_COOKIE").unwrap();
        let mut profile = Profile::open(&root.join("Cirrio")).unwrap();
        let result = profile.import_browser_profile(&root).unwrap();
        assert!(result.contains("Закладки: 2"));
        assert!(result.contains("история: 1"));
        assert_eq!(profile.links.len(), 9);
        assert_eq!(profile.recent.len(), 1);
        assert!(!String::from_utf8_lossy(&fs::read(root.join("Cirrio/favorites.json")).unwrap())
            .contains("PRIVATE_COOKIE"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_writer_and_rollback() {
        const MODE: &str = "CIRRIO_TEST_TRANSFER_STOP";
        const PREFIX: &str = "cirrio-journal-child-";
        if let Ok(mode) = env::var(MODE) {
            let id: u128 = env::var("CIRRIO_TEST_TRANSFER_ID")
                .unwrap()
                .parse()
                .unwrap();
            let dir = env::temp_dir().join(format!("{PREFIX}{id}"));
            STOP.with(|s| *s.borrow_mut() = mode.clone());
            if mode.starts_with("rollback/") {
                assert_eq!(fs::read(dir.join("fixture")).unwrap(), b"test-only");
                recover(&dir).unwrap();
            } else {
                fs::create_dir(&dir).unwrap();
                fs::write(dir.join("fixture"), b"test-only").unwrap();
                fs::write(dir.join("favorites.json"), b"[]").unwrap();
                fs::write(dir.join("settings.json"), br#"{"dark_mode":false}"#).unwrap();
                let mut profile = Profile::open(&dir).unwrap();
                let mut settings = profile.settings.clone();
                settings.dark_mode = true;
                profile
                    .install_transfer(Transfer {
                        settings,
                        links: vec![json!({"url":"https://unit.invalid/","title":"Test"})],
                        recent: vec![],
                        items: vec![],
                    })
                    .unwrap();
            }
            panic!("Child missed its interruption point");
        }
        let run = |id: u128, mode: &str| {
            let output = std::process::Command::new(env::current_exe().unwrap())
                .args([
                    "--exact",
                    "core_host::profile::transfer::tests::interrupted_writer_and_rollback",
                ])
                .env(MODE, mode)
                .env("CIRRIO_TEST_TRANSFER_ID", id.to_string())
                .output()
                .unwrap();
            assert_eq!(
                output.status.code(),
                Some(86),
                "{mode}: {}",
                String::from_utf8_lossy(&output.stdout)
            );
        };
        for mode in FILES
            .map(|name| format!("replace/{name}"))
            .into_iter()
            .chain(["commit/".to_owned()])
        {
            let id = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = env::temp_dir().join(format!("{PREFIX}{id}"));
            run(id, &mode);
            if mode == "replace/settings.json" {
                for file in FILES.into_iter().rev() {
                    run(id, &format!("rollback/{file}"));
                }
            }
            let profile = Profile::open(&dir).unwrap();
            let committed = mode == "commit/";
            assert_eq!(profile.settings.dark_mode, committed);
            assert_eq!(profile.links.len(), usize::from(committed));
            for name in ["history.json", "downloads.json"] {
                assert_eq!(dir.join(name).exists(), committed);
            }
            assert!(!dir.join("restore.pending").exists());
            assert!(!dir.join("restore.preparing").exists());
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    #[ignore = "requires tests/core-low-space.ps1 on a disposable Windows runner"]
    fn full_volume_recovery() {
        assert_eq!(env::var("CIRRIO_RUNNER").as_deref(), Ok("github-hosted"));
        let root = PathBuf::from(env::var_os("CIRRIO_TEST_LOW_SPACE").unwrap());
        let id = root.file_name().unwrap().to_str().unwrap();
        assert!(id.len() == 32 && id.bytes().all(|c| c.is_ascii_hexdigit()));
        assert!(root.join("reserve").is_file());
        let live = root.join("profile");
        let mut profile = Profile::open(&live).unwrap();
        let mut original = b"[]".to_vec();
        original.resize(8 * 1024 * 1024, b' ');
        let file = live.join(FILES[0]);
        fs::write(&file, &original).unwrap();
        let large = json!({"title":"a".repeat(original.len()), "url":"https://unit.invalid/"});
        profile.links.push(large);
        let full = |e: io::Error| {
            assert!(matches!(e.raw_os_error(), Some(39 | 112)), "{e}");
        };
        let backups = root.join("backups");
        fs::create_dir(&backups).unwrap();
        full(profile.publish_backup(&backups, 1).unwrap_err());
        assert_eq!(fs::read_dir(&backups).unwrap().count(), 0);
        let next = Transfer {
            settings: profile.settings.clone(),
            links: profile.links.clone(),
            recent: vec![],
            items: vec![],
        };
        assert_eq!(profile.install_transfer(next).unwrap_err(), WRITE_ERROR);
        assert_eq!(fs::read(&file).unwrap(), original);
        assert!(!live.join("restore.preparing").exists());
        let pending = live.join("restore.pending");
        fs::create_dir(&pending).unwrap();
        fs::write(pending.join("journal"), MARKER).unwrap();
        for name in &FILES[1..] {
            fs::write(pending.join(name), b"[]").unwrap();
        }
        let saved = pending.join("favorites.json.old");
        fs::rename(&file, &saved).unwrap();
        fs::write(&file, b"[{}]").unwrap();
        full(recover(&live).unwrap_err());
        assert_eq!(fs::read(&saved).unwrap(), original);
        assert_eq!(fs::read(&file).unwrap(), b"[{}]");
        fs::remove_file(root.join("reserve")).unwrap();
        recover(&live).unwrap();
        assert_eq!(fs::read(&file).unwrap(), original);
        assert!(!pending.exists());
        fs::write(root.join("verified"), b"ok").unwrap();
    }

    #[test]
    fn backup_collision_preserves_existing_copy_and_cleans_stage() {
        let root = env::temp_dir().join(format!(
            "cirrio-backup-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut profile = Profile::open(&root.join("from")).unwrap();
        profile.settings.dark_mode = false;
        profile.publish_backup(&root, 1).unwrap();
        let first = root.join("Cirrio-profile-backup-1");
        assert_eq!(fs::read_dir(&first).unwrap().count(), 4);
        profile.settings.dark_mode = true;
        assert_eq!(
            profile.publish_backup(&root, 1).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read_dir(&root).unwrap().count(), 2);
        assert!(!profile.prepare_transfer(&first).unwrap().settings.dark_mode);
        let partial = root.join(".cirrio-backup-1-42.partial");
        fs::rename(first, &partial).unwrap();
        assert!(profile.prepare_transfer(&partial).is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn interrupted_transfer_recovers_before_open() {
        let root = env::temp_dir().join(format!(
            "cirrio-journal-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        for count in 0..=4 {
            let dir = root.join(count.to_string());
            let journal = dir.join("restore.pending");
            fs::create_dir_all(&journal).unwrap();
            fs::write(journal.join("journal"), MARKER).unwrap();
            for (i, file) in FILES.iter().enumerate() {
                if i % 2 == 0 {
                    fs::write(journal.join(format!("{file}.old")), b"[]").unwrap();
                    fs::write(dir.join(file), b"[]").unwrap();
                } else {
                    fs::write(journal.join(format!("{file}.absent")), b"").unwrap();
                }
                fs::write(journal.join(file), b"{}").unwrap();
                if i < count {
                    fs::rename(journal.join(file), dir.join(file)).unwrap();
                }
            }
            Profile::open(&dir).unwrap();
            assert!(!journal.exists());
            for (i, file) in FILES.iter().enumerate() {
                if i % 2 == 0 {
                    assert_eq!(fs::read(dir.join(file)).unwrap(), b"[]");
                } else {
                    assert!(!dir.join(file).exists());
                }
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn export_uses_only_portable_fields() {
        let root = env::temp_dir().join(format!("cirrio-export-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let mut p = Profile::open(&root).unwrap();
        p.links = vec![
            json!({"url":"https://safe.test/","title":"OK","cookie":"PRIVATE"}),
            json!({"url":"https://safe.test/?q=PRIVATE","title":"drop"}),
        ];
        p.settings.board = json!([{"kind":"note","text":"PRIVATE"}]);
        p.settings.visual = json!({"name":"PRIVATE","background":"aurora"});
        p.items = vec![
            json!({"name":"file","guid":"1","source":"https://safe.test/PRIVATE","token":"PRIVATE","path":"PRIVATE"}),
        ];
        p.record("https://safe.test/read", "PRIVATE");
        let exported = json!(p.export_records()).to_string();
        assert!(!exported.contains("PRIVATE"));
        assert!(exported.contains("safe.test/read"));
        assert!(exported.contains("aurora"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn backup_roundtrip_and_failed_restore() {
        let root = env::temp_dir().join(format!(
            "cirrio-transfer-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut from = Profile::open(&root.join("from")).unwrap();
        from.settings.dark_mode = true;
        from.settings.https_only = false;
        from.settings.ask_each_time = false;
        from.settings.directory = Some(root.clone());
        from.links = vec![
            json!({"url":"https://safe.test/","title":"Test"}),
            json!({"url":"https://safe.test/?token=secret","title":"drop"}),
        ];
        from.record("https://safe.test/article", "Article");
        from.items.push(json!({"guid":"123-1","name":"readme.txt","source":"https://safe.test","path":"local-file","url":"https://safe.test/private"}));
        from.backup_to(&root).unwrap();
        let backup = fs::read_dir(&root)
            .unwrap()
            .flatten()
            .find(|f| {
                f.file_name()
                    .to_string_lossy()
                    .starts_with("Cirrio-profile-backup-")
            })
            .unwrap()
            .path();
        assert!(read(&backup.join("settings.json"))["directory"].is_null());
        let target = root.join("to");
        let mut to = Profile::open(&target).unwrap();
        for file in ["permissions.json", "vault.json"] {
            fs::write(target.join(file), b"untouched").unwrap();
        }
        let count = to.links.len();
        let downloads = backup.join("downloads.json");
        let mut rows = read(&downloads);
        rows[0]["path"] = json!("fake");
        rows[0]["url"] = json!("https://test.invalid/");
        save(&downloads, &rows).unwrap();
        for _ in 0..2 {
            let plan = to.prepare_transfer(&backup).unwrap();
            to.install_transfer(plan).unwrap();
            to = Profile::open(&target).unwrap();
            assert!(to.settings.dark_mode && to.settings.https_only && to.settings.ask_each_time);
            assert!(to.settings.directory.is_none());
            assert_eq!(to.links.len(), count + 1);
            assert_eq!(to.recent.len(), 1);
            assert_eq!(to.items.len(), 1);
            assert_eq!(to.items[0]["state"], "archived");
            assert!(to.items[0]["url"].is_null() && to.items[0]["path"].is_null());
        }
        let before = fs::read(target.join("favorites.json")).unwrap();
        let mut plan = to.prepare_transfer(&backup).unwrap();
        plan.links
            .push(json!({"url":"https://second.test/","title":"test"}));
        use std::os::windows::fs::OpenOptionsExt;
        let lock = fs::File::options()
            .read(true)
            .share_mode(1)
            .open(target.join("settings.json"))
            .unwrap();
        assert!(to.install_transfer(plan).is_err());
        drop(lock);
        assert_eq!(fs::read(target.join("favorites.json")).unwrap(), before);
        fs::write(downloads, b"[").unwrap();
        assert!(to.prepare_transfer(&backup).is_err());
        for file in ["permissions.json", "vault.json"] {
            assert_eq!(fs::read(target.join(file)).unwrap(), b"untouched");
        }
        fs::remove_dir_all(root).unwrap();
    }
}
