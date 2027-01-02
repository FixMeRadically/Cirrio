use super::chromium::ChromiumEngine;
use super::preferences::*;
pub(super) use super::preferences::{read_limited, save, Settings};
use serde_json::{json, Value};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
    time::SystemTime,
};
use url::Url;
#[path = "profile/transfer.rs"]
mod transfer;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Panel {
    Home,
    Bookmarks,
    History,
    Settings,
    Downloads,
}

impl Panel {
    #[cfg(test)]
    pub fn url(self) -> &'static Url {
        self.themed(false)
    }

    pub fn themed(self, dark: bool) -> &'static Url {
        static URLS: [OnceLock<Url>; 10] = [const { OnceLock::new() }; 10];
        let slot = &URLS[self as usize + if dark { 5 } else { 0 }];
        let (kind, title) = match self {
            Self::Home => ("home", "Новая вкладка"),
            Self::Bookmarks => ("bookmarks", "Закладки"),
            Self::History => ("history", "История"),
            Self::Settings => ("settings", "Настройки"),
            Self::Downloads => ("downloads", "Загрузки"),
        };
        slot.get_or_init(|| {
            use base64::{engine::general_purpose::STANDARD, Engine};
            let html = template(kind, title, dark);
            Url::parse(&format!(
                "data:text/html;charset=utf-8;base64,{}",
                STANDARD.encode(html)
            ))
            .unwrap()
        })
    }

    pub fn identify(url: &Url) -> Option<Self> {
        if url.scheme() != "data" {
            return None;
        }
        [
            Self::Home,
            Self::Bookmarks,
            Self::History,
            Self::Settings,
            Self::Downloads,
        ]
        .into_iter()
        .find(|p| p.themed(false) == url || p.themed(true) == url)
    }
}

fn read(path: &Path) -> Value {
    read_limited(path, 64 * 1024 * 1024)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
pub(super) fn retry_url(raw: &str) -> Option<Url> {
    cirrio::web(raw).filter(|url| url.scheme() == "https" && super::protection::persistable(url))
}

pub(super) struct Profile {
    links: Vec<Value>,
    recent: Vec<Value>,
    pub settings: Settings,
    pub root: PathBuf,
    items: Vec<Value>,
    message: (Panel, String),
    updater: Option<std::process::Child>,
    pub revision: u64,
    threats: String,
}

impl Profile {
    pub(super) fn recover(root: &Path) -> io::Result<()> {
        transfer::recover(root)
    }

    pub fn open(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root.join("Downloads"))?;
        Self::recover(root)?;
        let mut items: Vec<Value> = read(&root.join("downloads.json"))
            .as_array()
            .cloned()
            .unwrap_or_default();
        items.retain(|d| d["guid"].is_string() && d["name"].is_string());
        for item in &mut items {
            if item["state"] != "completed" {
                item["path"] = Value::Null;
            }
            if item["reason"] == "blocked" {
                item["url"] = Value::Null;
            }
            if !item["url"]
                .as_str()
                .and_then(retry_url)
                .is_some_and(|url| item["source"] == url.origin().ascii_serialization())
            {
                item["url"] = Value::Null;
            }
            if item["state"] == "inProgress" {
                item["paused"] = json!(false);
                item["state"] = json!("interrupted");
            }
        }
        Ok(Self {
            links: read(&root.join("favorites.json"))
                .as_array()
                .cloned()
                .unwrap_or_else(default_links)
                .into_iter()
                .filter(|v| {
                    v["title"].is_string()
                        && v["url"]
                            .as_str()
                            .and_then(cirrio::web)
                            .as_ref()
                            .is_some_and(super::protection::persistable)
                })
                .take(400)
                .collect(),
            recent: read(&root.join("history.json"))
                .as_array()
                .into_iter()
                .flatten()
                .filter(|v| {
                    v["url"]
                        .as_str()
                        .and_then(cirrio::web)
                        .as_ref()
                        .is_some_and(super::protection::persistable)
                        && v["title"].is_string()
                })
                .take(2000)
                .cloned()
                .collect(),
            settings: if super::private_window() {
                let mut p = Settings::from(&Value::Null);
                p.restore = false;
                p.remember = false;
                p.ask = true;
                p.directory = super::local_app_data()
                    .ok()
                    .map(|base| base.join("Cirrio/CoreProfile/Downloads"));
                p.dark_mode = true;
                p
            } else {
                Settings::from(&read(&root.join("settings.json")))
            },
            root: root.to_owned(),
            items,
            message: (Panel::Settings, String::new()),
            updater: None,
            revision: 1,
            threats: String::new(),
        })
    }
    pub fn directory(&self) -> PathBuf {
        self.settings
            .directory
            .clone()
            .unwrap_or_else(|| self.root.join("Downloads"))
    }
    pub fn suggest(&self, input: &str) -> Option<String> {
        if input.chars().any(char::is_whitespace) {
            return None;
        }
        let prefix = input.to_ascii_lowercase();
        self.recent
            .iter()
            .chain(&self.links)
            .filter_map(|entry| {
                let raw = entry["url"].as_str()?;
                let label = raw.split(['#', '?']).next()?;
                let label = if prefix.contains("://") {
                    label
                } else {
                    label.strip_prefix("https://").unwrap_or(label)
                };
                // Complete just the host until the user actually enters a path.
                let label = if !prefix.contains('/') {
                    let end = label.find('/')?;
                    if label.starts_with("http://") {
                        return None;
                    }
                    &label[..=end]
                } else {
                    label
                };
                (label.len() > prefix.len()
                    && label.get(..prefix.len())?.eq_ignore_ascii_case(&prefix))
                .then(|| format!("{}{}", input, &label[prefix.len()..]))
            })
            .next()
    }
    fn store_history(&self) -> io::Result<()> {
        if super::private_window() {
            return Ok(());
        }
        save(&self.root.join("history.json"), &json!(self.recent))
    }
    pub fn record(&mut self, url: &str, title: &str) {
        if super::private_window() || !self.settings.remember {
            return;
        }
        let Some(url) = cirrio::web(url).filter(super::protection::persistable) else {
            return;
        };
        self.recent.retain(|v| v["url"] != url.as_str());
        self.recent.insert(0,json!({"url":url.as_str(),"title":title,"time":SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs()}));
        self.recent.truncate(2000);
        let _ = self.store_history();
        self.revision += 1;
    }
    pub fn marked(&self, url: &Url) -> bool {
        self.links.iter().any(|v| v["url"] == url.as_str())
    }
    pub fn bookmark(&mut self, url: &Url, title: &str) -> Result<(), &'static str> {
        let url = cirrio::web(url.as_str()).ok_or("Нужен адрес сайта")?;
        if !self.marked(&url) && !super::protection::persistable(&url) {
            return Err("Похоже, ссылка содержит ключ или код входа. Удали его из адреса перед сохранением.");
        }
        let mut next = self.links.clone();
        if self.marked(&url) {
            next.retain(|v| v["url"] != url.as_str())
        } else {
            if next.len() >= 400 {
                return Err("В закладках уже 400 страниц");
            }
            let title = title.trim().chars().take(80).collect::<String>();
            next.insert(0,json!({"url":url.as_str(),"title": if title.is_empty(){url.host_str().unwrap_or_default()}else{&title}}))
        }
        self.save_links(next)
    }
    fn save_links(&mut self, next: Vec<Value>) -> Result<(), &'static str> {
        save(&self.root.join("favorites.json"), &json!(next))
            .map_err(|_| "Не удалось сохранить закладки")?;
        self.links = next;
        self.revision += 1;
        Ok(())
    }

    fn import_candidate(out: &mut Vec<Value>, title: &str, raw_url: &str) {
        if out.len() >= 400 {
            return;
        }
        let Some(url) = cirrio::web(raw_url).filter(super::protection::persistable) else {
            return;
        };
        if url.as_str().len() > 4096 || out.iter().any(|v| v["url"] == url.as_str()) {
            return;
        }
        let title = title.trim().chars().take(80).collect::<String>();
        let title = if title.is_empty() {
            url.host_str().unwrap_or("Страница").to_string()
        } else {
            title
        };
        out.push(json!({"title":title,"url":url.as_str()}));
    }

    fn collect_chromium_bookmarks(node: &Value, out: &mut Vec<Value>) {
        if out.len() >= 400 {
            return;
        }
        if let Some(url) = node["uri"].as_str() {
            Self::import_candidate(out, node["title"].as_str().unwrap_or_default(), url);
        }
        if node["type"] == "url" {
            if let (Some(title), Some(url)) = (node["name"].as_str(), node["url"].as_str()) {
                Self::import_candidate(out, title, url);
            }
        }
        if let Some(children) = node["children"].as_array() {
            for child in children {
                Self::collect_chromium_bookmarks(child, out);
            }
        }
        if let Some(roots) = node["roots"].as_object() {
            for child in roots.values() {
                Self::collect_chromium_bookmarks(child, out);
            }
        }
    }

    fn html_entity_decode(value: &str) -> String {
        value
            .replace("&amp;", "&")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
    }

    fn collect_netscape_bookmarks(text: &str, out: &mut Vec<Value>) {
        let upper = text.to_ascii_uppercase();
        for (start, _) in upper.match_indices("HREF=") {
            if out.len() >= 400 {
                break;
            }
            let rest = &text[start + 5..];
            let Some(quote) = rest.chars().next() else {
                continue;
            };
            if quote != '"' && quote != '\'' {
                continue;
            }
            let value = &rest[quote.len_utf8()..];
            let Some(end) = value.find(quote) else {
                continue;
            };
            let url = Self::html_entity_decode(&value[..end]);
            let after = &value[end + quote.len_utf8()..];
            let Some(gt) = after.find('>') else {
                continue;
            };
            let after = &after[gt + 1..];
            let Some(close) = after.to_ascii_uppercase().find("</A>") else {
                continue;
            };
            let title = Self::html_entity_decode(after[..close].trim());
            Self::import_candidate(out, &title, &url);
        }
    }

    pub fn import_bookmarks(&mut self, path: &Path) -> Result<usize, &'static str> {
        let bytes = read_limited(path, 8 * 1024 * 1024).map_err(|e| match e.kind() {
            io::ErrorKind::InvalidData => "Выбери обычный файл закладок до 8 МБ",
            _ => "Не удалось прочитать файл закладок",
        })?;
        let text =
            std::str::from_utf8(&bytes).map_err(|_| "Файл закладок имеет неверную кодировку")?;
        let text = text.trim_start_matches('\u{feff}');
        let mut imported = Vec::new();
        if let Ok(value) = serde_json::from_str::<Value>(text) {
            Self::collect_chromium_bookmarks(&value, &mut imported);
        } else {
            Self::collect_netscape_bookmarks(text, &mut imported);
        }
        if imported.is_empty() {
            return Err("В файле не найдено безопасных веб-закладок");
        }
        let before = self.links.len();
        let mut next = self.links.clone();
        for item in imported {
            if next.len() >= 400 {
                break;
            }
            if !next.iter().any(|v| v["url"] == item["url"]) {
                next.push(item);
            }
        }
        let count = next.len().saturating_sub(before);
        if count == 0 {
            return Err("Все закладки уже есть в Cirrio");
        }
        self.save_links(next)?;
        Ok(count)
    }

    pub fn import_history(&mut self, path: &Path) -> Result<usize, &'static str> {
        if !self.settings.remember || super::private_window() {
            return Err("Для импорта включи сохранение истории");
        }
        let bytes = read_limited(path, 16 * 1024 * 1024)
            .map_err(|_| "Не удалось прочитать файл истории до 16 МБ")?;
        let text = std::str::from_utf8(&bytes).map_err(|_| "Нужен файл истории в UTF-8")?;
        let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|_| "Выбери историю Chrome из Google Takeout или JSON с полями url и title")?;
        let rows = value
            .as_array()
            .or_else(|| value["Browser History"].as_array())
            .or_else(|| value["history"].as_array())
            .ok_or("Некорректный файл истории")?;
        let mut next = self.recent.clone();
        let existing: std::collections::HashSet<_> = self
            .recent
            .iter()
            .filter_map(|v| v["url"].as_str())
            .collect();
        for row in rows {
            let Some(url) = row["url"]
                .as_str()
                .filter(|s| s.len() <= 4096)
                .and_then(cirrio::web)
                .filter(super::protection::persistable)
            else {
                continue;
            };
            if existing.contains(url.as_str()) {
                continue;
            }
            let title: String = row["title"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| url.host_str().unwrap_or(""))
                .chars()
                .take(256)
                .collect();
            let time = row["time_usec"]
                .as_u64()
                .map(|n| n / 1_000_000)
                .or_else(|| row["lastVisitTime"].as_f64().map(|n| (n / 1000.) as u64))
                .or_else(|| row["time"].as_u64())
                .unwrap_or_default();
            next.push(json!({"url":url.as_str(),"title":title,"time":time}));
        }
        next.sort_by_key(|row| std::cmp::Reverse(row["time"].as_u64().unwrap_or_default()));
        // Preserve the user's existing history even when an export exceeds the cap.
        let mut slots = 2000usize.saturating_sub(self.recent.len());
        let mut seen = std::collections::HashSet::new();
        next.retain(|row| {
            let Some(url) = row["url"].as_str() else {
                return false;
            };
            if existing.contains(url) {
                return true;
            }
            if slots == 0 || !seen.insert(url.to_owned()) {
                return false;
            }
            slots -= 1;
            true
        });
        let count = seen.len();
        if count == 0 {
            return Err("Нет новых записей или история заполнена (2000 адресов)");
        }
        save(&self.root.join("history.json"), &json!(next))
            .map_err(|_| "Не удалось сохранить историю")?;
        self.recent = next;
        Ok(count)
    }

    pub fn backup_to(&self, parent: &Path) -> Result<(), &'static str> {
        if !local_directory(parent) {
            return Err("Выбери существующую папку на локальном диске");
        }
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        self.publish_backup(parent, stamp).map_err(|_| {
            "Не удалось сохранить полную копию. Проверь свободное место и права на папку."
        })
    }
    pub fn choose_folder(&mut self, engine: &mut ChromiumEngine, folder: PathBuf) {
        if !local_directory(&folder) {
            self.message = (Panel::Settings, "Выбери папку на локальном диске".into())
        } else {
            let mut next = self.settings.clone();
            next.directory = Some(folder);
            self.message = (
                Panel::Settings,
                match self.commit(engine, next) {
                    Ok(s) | Err(s) => s.to_string(),
                },
            );
        }
        self.revision += 1;
    }
    fn active(&self, guid: &str) -> bool {
        self.items
            .iter()
            .any(|d| d["guid"] == guid && d["state"] == "inProgress")
    }
    fn store(&mut self) {
        let mut count = 0;
        self.items.retain(|d| {
            if d["state"] == "inProgress" {
                return true;
            }
            count += 1;
            count <= 200
        });
        if save(&self.root.join("downloads.json"), &json!(self.items)).is_err() {
            self.message = (
                Panel::Downloads,
                "Не удалось сохранить историю загрузок".into(),
            );
        }
    }
    pub fn download(&mut self, start: bool, event: &Value) {
        let Some(guid) = event["guid"].as_str() else {
            return;
        };
        if start {
            if self.items.iter().any(|d| d["guid"] == guid) {
                return;
            }
            let source = event["url"]
                .as_str()
                .and_then(cirrio::web)
                .map(|url| url.origin().ascii_serialization())
                .unwrap_or_else(|| "Локальный источник".into());
            let name = event["suggestedFilename"].as_str().unwrap_or("Файл");
            let time = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let url = event["url"]
                .as_str()
                .and_then(retry_url)
                .map(|u| u.to_string());
            self.items.insert(0,json!({"guid":guid,"name":name,"source":source,"url":url,"time":time,"received":0,"total":0,"state":"inProgress"}));
            self.store();
        } else {
            let Some(item) = self
                .items
                .iter_mut()
                .find(|d| d["guid"] == guid && d["state"] == "inProgress")
            else {
                return;
            };
            let Some(state @ ("inProgress" | "completed" | "canceled" | "interrupted")) =
                event["state"].as_str()
            else {
                return;
            };
            let paused = state == "inProgress" && event["paused"] == true;
            let changed = paused != (item["paused"] == true);
            item["paused"] = json!(paused);
            item["received"] = event["receivedBytes"].clone();
            item["total"] = event["totalBytes"].clone();
            item["state"] = json!(state);
            if state == "interrupted" {
                item["reason"] = event["reason"].clone();
                if item["reason"] == "blocked" {
                    item["url"] = Value::Null;
                }
            }
            if state == "completed" {
                item["path"] = event["filePath"].clone();
                if let Some(name) = event["filePath"]
                    .as_str()
                    .and_then(|s| Path::new(s).file_name())
                {
                    item["name"] = json!(name.to_string_lossy());
                }
            }
            if changed || state != "inProgress" {
                self.store()
            }
        }
        self.revision += 1;
    }
    pub fn view(
        &self,
        panel: Panel,
        permissions: &std::collections::BTreeMap<String, bool>,
    ) -> Value {
        if matches!(panel, Panel::Home | Panel::Bookmarks | Panel::History) {
            return json!({"private":super::private_window(),"dark":self.settings.dark_mode,"engine":self.settings.search_engine,"columns":self.settings.tile_columns,"corner":self.settings.corner_style,"motion":self.settings.motion,"menu_accent":self.settings.menu_accent,"menu_shape":self.settings.menu_shape,"compact_menu":self.settings.compact_menu,"backdrop":self.settings.backdrop,"size":self.settings.tile_size,"tint":self.settings.tint,"visual":self.settings.visual,"board":if panel==Panel::Home {Some(&self.settings.board)}else{None},"links":self.links,"history":if panel==Panel::History{Some(&self.recent)}else{None},"message":if panel==self.message.0{&self.message.1}else{""}});
        }
        let mut data = json!({"private":super::private_window(),"settings":self.settings.value(),"message":if panel==self.message.0{&self.message.1}else{""},
          "path":self.directory().display().to_string()});
        data["settings"].as_object_mut().unwrap().remove("board");
        if panel == Panel::Downloads {
            data["items"] = json!(self.items);
        } else {
            if !super::private_window() {
                data["logins"] = json!(super::vault::origins(&self.root));
            }
            data["threats"] = json!(self.threats);
            data["version"] = json!(env!("CARGO_PKG_VERSION"));
            data["checking"] = json!(self.updater.is_some());
            let mut rows = Vec::new();
            for (key, &allowed) in permissions {
                let mut parts = key.split('|');
                let origin = parts.next().unwrap_or("unknown");
                let kind = parts.next().unwrap_or("site");
                let bits = parts
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or_default();
                if allowed && !kind.starts_with("v2-") {
                    continue;
                }
                rows.push(json!({
                        "key":key,
                        "origin":origin,
                        "kind":super::chromium::permission_label(bits,kind.trim_start_matches("v2-")).unwrap_or("доступ к сайту"),
                        "allowed":allowed,
                    }));
            }
            data["permissions"] = json!(rows);
        }
        data
    }
    pub fn poll_update(&mut self) {
        super::protection::poll();
        if self.threats != super::protection::status() {
            self.threats = super::protection::status();
            self.revision += 1;
        }
        if let Some(child) = &mut self.updater {
            if !matches!(child.try_wait(), Ok(None)) {
                self.updater = None;
                self.revision += 1;
            }
        }
    }
    pub fn action(&mut self, engine: &mut ChromiumEngine, panel: Panel, action: &str) {
        self.message = (
            panel,
            match self.apply(engine, panel, action) {
                Ok(msg) | Err(msg) => msg.to_string(),
            },
        );
        self.revision += 1;
    }
    fn commit(
        &mut self,
        engine: &mut ChromiumEngine,
        next: Settings,
    ) -> Result<&'static str, &'static str> {
        engine
            .configure(&next)
            .map_err(|_| "Не удалось применить настройки")?;
        if save(&self.root.join("settings.json"), &next.value()).is_err() {
            let _ = engine.configure(&self.settings);
            return Err("Не удалось сохранить настройки");
        }
        self.settings = next;
        if !self.settings.restore {
            save(&self.root.join("tabs.json"), &json!({"active":0,"tabs":[]}))
                .map_err(|_| "Не удалось очистить сессию")?;
        }
        Ok("Настройки сохранены")
    }
    fn apply(
        &mut self,
        engine: &mut ChromiumEngine,
        panel: Panel,
        action: &str,
    ) -> Result<&'static str, &'static str> {
        if panel != Panel::Home && (action.starts_with("board:") || action.starts_with("studio:")) {
            return Err("Неизвестная команда");
        }
        if panel == Panel::History {
            if action == "clear-history" {
                self.recent.clear();
                self.store_history()
                    .map_err(|_| "Не удалось очистить историю на диске")?;
                return Ok("История очищена");
            }
            if let Some(url) = action.strip_prefix("remove-history:") {
                self.recent.retain(|v| v["url"] != url);
                self.store_history()
                    .map_err(|_| "Не удалось удалить запись на диске")?;
                return Ok("");
            }
            return Err("Неизвестная команда");
        }
        if matches!(panel, Panel::Home | Panel::Bookmarks) {
            if let Some(data) = action.strip_prefix("links:") {
                let next =
                    serde_json::from_str::<Vec<Value>>(data).map_err(|_| "Неверные данные")?;
                if next.len() > 400
                    || !next.iter().all(|v| {
                        v["url"].as_str().and_then(cirrio::web).is_some_and(|url| {
                            super::protection::persistable(&url) || self.marked(&url)
                        }) && v["title"]
                            .as_str()
                            .is_some_and(|s| !s.trim().is_empty() && s.chars().count() <= 80)
                            && v.as_object().is_some_and(|o| o.len() == 2)
                    })
                {
                    return Err(
                        "Проверь название и адрес. Ссылки с кодом входа или ключом не сохраняются.",
                    );
                }
                self.save_links(next)?;
                return Ok("");
            }
            if action != "theme"
                && !(panel == Panel::Home
                    && (action.starts_with("board:")
                        || action.starts_with("visual:")
                        || action.starts_with("studio:")))
            {
                return Err("Неизвестная команда");
            }
        }
        if action == "folder" && matches!(panel, Panel::Downloads | Panel::Settings) {
            let explorer = PathBuf::from(env::var_os("WINDIR").ok_or("Проводник недоступен")?)
                .join("explorer.exe");
            fs::create_dir_all(self.directory()).map_err(|_| "Папка недоступна")?;
            Command::new(explorer)
                .arg(self.directory())
                .spawn()
                .map_err(|_| "Не удалось открыть папку")?;
            return Ok("");
        }
        if panel == Panel::Settings {
            if let Some(origin) = action.strip_prefix("forget-login:") {
                super::vault::forget(&self.root, origin)?;
                return Ok("Запись удалена");
            }
            if action == "forget-all-logins" {
                super::vault::forget_all(&self.root)?;
                return Ok("Все записи паролей удалены");
            }
            if action == "update-threats" {
                super::protection::refresh();
                return Ok("");
            }
            if action == "clear-cache" {
                engine.clear_cache().map_err(|_| "Кеш недоступен")?;
                return Ok("Запрошена очистка HTTP-кеша");
            }
            if action == "clear-cookies" {
                engine
                    .clear_cookies(None)
                    .map_err(|_| "Cookie недоступны")?;
                return Ok("Запрошена очистка cookie всех сайтов");
            }
        }
        if panel == Panel::Settings && action == "update" {
            if self.updater.is_none() {
                let path = env::current_exe()
                    .map_err(|_| "Папка Cirrio недоступна")?
                    .with_file_name("CirrioUpdate.exe");
                self.updater = Some(Command::new(path).spawn().map_err(|_| {
                    "Не удалось запустить проверку обновлений. Переустанови Cirrio."
                })?);
            }
            return Ok("");
        }
        if panel == Panel::Settings && action == "permissions-reset" {
            engine
                .clear_permissions()
                .map_err(|_| "Не удалось очистить решения разрешений")?;
            return Ok("Решения разрешений очищены");
        }
        if panel == Panel::Settings {
            if let Some(key) = action.strip_prefix("permissions-remove:") {
                engine
                    .clear_permission(key)
                    .map_err(|_| "Не удалось удалить решение разрешения")?;
                return Ok("Решение разрешения удалено");
            }
        }
        if matches!(panel, Panel::Settings | Panel::Home | Panel::Bookmarks) {
            let mut next = self
                .settings
                .changed(action)
                .ok_or("Неизвестная настройка")?;
            if super::private_window() {
                next.restore = false;
                next.remember = false;
                next.ask = true;
                if next.directory.is_none() {
                    next.directory = super::local_app_data()
                        .ok()
                        .map(|base| base.join("Cirrio/CoreProfile/Downloads"));
                }
            }
            return self.commit(engine, next);
        }
        if panel != Panel::Downloads {
            return Err("Неизвестная команда");
        }
        if let Some((cmd @ ("pause" | "resume" | "cancel"), id)) =
            action.split_once(':').filter(|(_, id)| self.active(id))
        {
            engine
                .control_download(id, cmd)
                .map_err(|_| "Загрузка уже недоступна")?;
            return Ok("");
        }
        if let Some(id) = action.strip_prefix("retry:") {
            let url = self
                .items
                .iter()
                .find(|d| {
                    d["guid"] == id
                        && matches!(d["state"].as_str(), Some("interrupted" | "canceled"))
                })
                .and_then(|d| d["url"].as_str())
                .ok_or("У этой загрузки нет безопасного адреса")?;
            engine
                .retry_download(url)
                .map_err(|_| "Не удалось повторить загрузку")?;
            return Ok("Загрузка запущена заново");
        }
        if let Some(id) = action.strip_prefix("show:") {
            let path = self
                .items
                .iter()
                .find(|d| d["guid"] == id && d["state"] == "completed")
                .and_then(|d| d["path"].as_str())
                .ok_or("Файл ещё не сохранён")?;
            let path = PathBuf::from(path);
            if path.parent().is_none_or(|dir| !local_directory(dir)) || !path.is_file() {
                return Err("Файл больше не найден");
            }
            let explorer = PathBuf::from(env::var_os("WINDIR").ok_or("Проводник недоступен")?)
                .join("explorer.exe");
            Command::new(explorer)
                .arg("/select,")
                .arg(path)
                .spawn()
                .map_err(|_| "Не удалось открыть папку")?;
            return Ok("");
        }
        if action == "clear" || action.starts_with("forget:") {
            let id = action.strip_prefix("forget:");
            self.items
                .retain(|d| d["state"] == "inProgress" || id.is_some_and(|id| d["guid"] != id));
            save(&self.root.join("downloads.json"), &json!(self.items))
                .map_err(|_| "Не удалось сохранить историю")?;
            return Ok("Файлы остались на диске");
        }
        Err("Загрузка уже завершилась")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_exact_builtin_documents_are_panels() {
        for panel in [
            Panel::Home,
            Panel::Bookmarks,
            Panel::History,
            Panel::Settings,
            Panel::Downloads,
        ] {
            assert_eq!(Panel::identify(panel.url()), Some(panel));
            assert_eq!(Panel::identify(panel.themed(true)), Some(panel));
            let mut altered = panel.url().clone();
            altered.set_fragment(Some("cirrio-action=theme-dark"));
            assert_eq!(Panel::identify(&altered), None);
        }
        for value in [
            "https://example.org/#cirrio-action=toggle-third-party",
            "data:text/html,settings",
        ] {
            assert_eq!(Panel::identify(&Url::parse(value).unwrap()), None);
        }
    }

    #[test]
    fn interrupted_downloads_and_backup_exclude_sensitive_data() {
        let root = env::temp_dir().join(format!(
            "cirrio-recovery-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        for file in ["vault.json", "permissions.json"] {
            fs::write(root.join(file), b"private").unwrap();
        }
        let rows: Vec<_> = ["https://a.test/file","http://a.test/file","https://a.test/?code=one","https://b.test/file"]
            .into_iter().enumerate().map(|(i,url)|json!({"state":"inProgress","paused":true,"guid":i.to_string(),"name":"a.txt","url":url,"source":"https://a.test","path":"local-file"})).collect();
        save(&root.join("downloads.json"), &json!(rows)).unwrap();
        assert!(read_limited(&root.join("downloads.json"), 4).is_err());
        let profile = Profile::open(&root).unwrap();
        assert_eq!(profile.items[0]["url"], "https://a.test/file");
        assert!(profile.items[1..].iter().all(|d| d["url"].is_null()));
        assert!(profile
            .items
            .iter()
            .all(|d| d["state"] == "interrupted" && d["paused"] == false));
        profile.backup_to(&root).unwrap();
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
        assert!(!backup.join("vault.json").exists() && !backup.join("permissions.json").exists());
        let exported = read(&backup.join("downloads.json"));
        assert_eq!(exported.as_array().unwrap().len(), 4);
        assert!(exported
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d.get("url").is_none() && d.get("path").is_none()));
        assert_eq!(fs::read(root.join("vault.json")).unwrap(), b"private");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn settings_reflect_live_permissions_without_a_disk_file() {
        let root = env::temp_dir().join(format!(
            "cirrio-permissions-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let profile = Profile::open(&root).unwrap();
        let mut decisions =
            std::collections::BTreeMap::from([("https://login.test|v2-media|1".into(), true)]);
        let data = profile.view(Panel::Settings, &decisions);
        assert_eq!(data["permissions"][0]["origin"], "https://login.test");
        assert_eq!(data["permissions"][0]["allowed"], true);
        decisions.clear();
        assert_eq!(
            profile.view(Panel::Settings, &decisions)["permissions"],
            json!([])
        );
        assert!(!root.join("permissions.json").exists());
        fs::remove_dir(root.join("Downloads")).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn search_choice_survives_reload() {
        let defaults = Settings::from(&Value::Null);
        assert_eq!(defaults.search_engine, "DuckDuckGo Lite");
        for action in ["duck", "duck-lite", "google", "yandex"] {
            let selected = defaults.changed(action).unwrap();
            assert_eq!(
                Settings::from(&selected.value()).search_engine,
                selected.search_engine
            );
        }
    }

    #[test]
    fn settings_validate_and_roundtrip() {
        let defaults = Settings::from(&Value::Null);
        assert_eq!(
            defaults,
            Settings::from(
                &json!({"search_engine":"file:///bad","block_third_party":"false","restore":3})
            )
        );
        let changed = defaults
            .changed("yandex")
            .unwrap()
            .changed("restore")
            .unwrap();
        assert!(!changed.restore);
        assert!(cirrio::address("a b", changed.search_engine)
            .unwrap()
            .starts_with("https://ya.ru/search/"));
        assert_eq!(Settings::from(&changed.value()), changed);
        assert_eq!(changed.changed("reset"), Some(defaults));
        assert!(changed.changed("delete").is_none());
    }

    #[test]
    fn bookmark_import_accepts_chromium_and_rejects_secrets() {
        let value = json!({"roots":{"bookmark_bar":{"children":[
            {"type":"url","name":"Safe","url":"https://example.org/article"},
            {"type":"url","name":"Secret","url":"https://example.org/?token=hidden"},
            {"type":"url","name":"Local","url":"file:///private.txt"}
        ]}}});
        let mut out = Vec::new();
        Profile::collect_chromium_bookmarks(&value, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["url"], "https://example.org/article");
    }

    #[test]
    fn bookmark_import_accepts_netscape_html_entities() {
        let html = r#"<DT><A HREF="https://example.org/?a=1&amp;b=2">Example &amp; page</A>
            <DT><A HREF="javascript:alert(1)">Unsafe</A>"#;
        let mut out = Vec::new();
        Profile::collect_netscape_bookmarks(html, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["title"], "Example & page");
        assert_eq!(out[0]["url"], "https://example.org/?a=1&b=2");
    }
    #[test]
    fn bounded_board_and_preferences() {
        let a = Settings::from(&Value::Null);
        let row = json!({"kind":"link","style":"bold","text":"https://example.org/","x":2,"y":1,"w":10,"h":4});
        let b = a
            .changed(&format!("board:{}", json!([row])))
            .unwrap()
            .changed("tint-mint")
            .unwrap();
        assert_eq!(Settings::from(&b.value()), b);
        assert!(a.changed(r#"visual:{"directory":"bad"}"#).is_none());
        assert!(a.changed(r#"visual:{"motion":"url()"}"#).is_none());
        for (key, bad) in [
            ("x", json!(u64::MAX)),
            ("h", json!(0)),
            ("kind", json!("update")),
            ("style", json!("<b>")),
            ("text", json!("javascript:void(0)")),
            ("text", json!("https://example.com/?access_token=test")),
            ("text", json!("https://user:pass@example.org/")),
        ] {
            let mut item = row.clone();
            item[key] = bad;
            assert!(!valid_board(&json!([item])));
        }
        assert!(!valid_board(&json!(vec![row; 25])));
    }
}
