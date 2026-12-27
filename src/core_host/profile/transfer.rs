use super::*;
use crate::core_host::{PICK_BACKUP, PICK_BOOKMARKS, PICK_RESTORE};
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
impl Profile {
    // Paths come directly from the native picker, never from renderer strings.
    pub(crate) fn selected_path(&mut self, engine: &mut ChromiumEngine, purpose: u32, path: &Path) {
        if crate::core_host::private_window() {
            return;
        }
        let result = match purpose {
            PICK_BOOKMARKS => self
                .import_bookmarks(path)
                .map(|n| format!("Добавлено закладок: {n}")),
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

    fn prepare_transfer(&self, dir: &Path) -> Result<Transfer, &'static str> {
        if !local_directory(dir) || !regular(dir) {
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
        for key in [
            "dark_mode",
            "board",
            "motion",
            "menu_accent",
            "menu_shape",
            "compact_menu",
            "tile_size",
            "tint",
            "backdrop",
            "tile_columns",
            "corner_style",
        ] {
            if let Some(v) = raw.get(key) {
                settings[key] = v.clone();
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
        // Validate and stage all four writes before changing any live file.
        let stage = self
            .root
            .join(format!("transfer-{}-{}", std::process::id(), self.revision));
        fs::create_dir(&stage).map_err(|_| WRITE_ERROR)?;
        let result = (|| {
            for (file, value) in &records {
                save(&stage.join(file), value).map_err(|_| WRITE_ERROR)?;
                let live = self.root.join(file);
                if live.try_exists().map_err(|_| WRITE_ERROR)? {
                    if !regular(&live) || !live.is_file() {
                        return Err(WRITE_ERROR);
                    }
                    fs::copy(&live, stage.join(format!("{file}.old"))).map_err(|_| WRITE_ERROR)?;
                }
            }
            for (i, (file, _)) in records.iter().enumerate() {
                if fs::rename(stage.join(file), self.root.join(file)).is_err() {
                    for (prev, _) in records[..i].iter().rev() {
                        let old = stage.join(format!("{prev}.old"));
                        let current = self.root.join(prev);
                        let restored = if old.exists() {
                            fs::rename(old, current)
                        } else {
                            fs::remove_file(current)
                        };
                        if restored.is_err() {
                            return Err(
                                "Ошибка отката. Исходные файлы оставлены в папке transfer профиля.",
                            );
                        }
                    }
                    return Err(WRITE_ERROR);
                }
            }
            Ok(())
        })();
        if result.is_ok() || result == Err(WRITE_ERROR) {
            let _ = fs::remove_dir_all(stage);
        }
        result?;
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
