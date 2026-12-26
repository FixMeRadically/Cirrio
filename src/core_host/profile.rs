use super::chromium::ChromiumEngine;
use serde_json::{json, Value};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
    time::SystemTime,
};
use url::Url;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Panel {
    Settings,
    Downloads,
}

impl Panel {
    pub fn url(self) -> &'static Url {
        static SETTINGS: OnceLock<Url> = OnceLock::new();
        static DOWNLOADS: OnceLock<Url> = OnceLock::new();
        let (slot, kind, title) = match self {
            Self::Settings => (&SETTINGS, "settings", "Настройки"),
            Self::Downloads => (&DOWNLOADS, "downloads", "Загрузки"),
        };
        slot.get_or_init(|| {
            use base64::{engine::general_purpose::STANDARD, Engine};
            let html = include_str!("panel.html")
                .replace("@kind", kind)
                .replace("@title", title);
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
        [Self::Settings, Self::Downloads]
            .into_iter()
            .find(|p| p.url() == url)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Settings {
    pub search_engine: &'static str,
    pub dark_mode: bool,
    pub restore: bool,
    pub block_third_party: bool,
    pub allow_downloads: bool,
}
impl Settings {
    pub fn from(v: &Value) -> Self {
        Self {
            search_engine: match v["search_engine"].as_str() {
                Some("Google") => "Google",
                Some("Яндекс") => "Яндекс",
                _ => "DuckDuckGo",
            },
            dark_mode: v["dark_mode"].as_bool().unwrap_or(false),
            restore: v["restore"].as_bool().unwrap_or(true),
            block_third_party: v["block_third_party"].as_bool().unwrap_or(true),
            allow_downloads: v["allow_downloads"].as_bool().unwrap_or(true),
        }
    }
    fn value(&self) -> Value {
        json!({"search_engine":self.search_engine,"dark_mode":self.dark_mode,"restore":self.restore,
        "block_third_party":self.block_third_party,"allow_downloads":self.allow_downloads})
    }
    fn changed(&self, action: &str) -> Option<Self> {
        let mut next = self.clone();
        match action {
            "duck" => next.search_engine = "DuckDuckGo",
            "google" => next.search_engine = "Google",
            "yandex" => next.search_engine = "Яндекс",
            "theme" => next.dark_mode = !self.dark_mode,
            "restore" => next.restore = !self.restore,
            "cookies" => next.block_third_party = !self.block_third_party,
            "allow" => next.allow_downloads = !self.allow_downloads,
            "reset" => next = Self::from(&Value::Null),
            _ => return None,
        }
        Some(next)
    }
}

fn read(path: &Path) -> Value {
    fs::read(path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
fn save(path: &Path, data: &Value) -> io::Result<()> {
    let tmp = path.with_extension("json.part");
    fs::write(&tmp, serde_json::to_vec_pretty(data)?)?;
    fs::rename(tmp, path)
}

pub(super) struct Profile {
    pub settings: Settings,
    root: PathBuf,
    items: Vec<Value>,
    message: (Panel, String),
    updater: Option<std::process::Child>,
    pub revision: u64,
}

impl Profile {
    pub fn open(root: &Path) -> io::Result<Self> {
        fs::create_dir_all(root.join("Downloads"))?;
        let mut items: Vec<Value> = read(&root.join("downloads.json"))
            .as_array()
            .cloned()
            .unwrap_or_default();
        items.retain(|d| d["guid"].is_string() && d["name"].is_string());
        for item in &mut items {
            if item["state"] == "inProgress" {
                item["state"] = json!("interrupted");
            }
        }
        Ok(Self {
            settings: Settings::from(&read(&root.join("settings.json"))),
            root: root.to_owned(),
            items,
            message: (Panel::Settings, String::new()),
            updater: None,
            revision: 1,
        })
    }
    pub fn directory(&self) -> PathBuf {
        self.root.join("Downloads")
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
            self.items.insert(0,json!({"guid":guid,"name":name,"source":source,"time":time,"received":0,"total":0,"state":"inProgress"}));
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
            item["received"] = event["receivedBytes"].clone();
            item["total"] = event["totalBytes"].clone();
            item["state"] = json!(state);
            if state == "completed" {
                if let Some(name) = event["filePath"]
                    .as_str()
                    .and_then(|s| Path::new(s).file_name())
                {
                    item["name"] = json!(name.to_string_lossy());
                }
            }
            if state != "inProgress" {
                self.store()
            }
        }
        self.revision += 1;
    }
    pub fn view(&self, panel: Panel) -> Value {
        let mut data = json!({"settings":self.settings.value(),"message":if panel==self.message.0{&self.message.1}else{""},
          "path":self.directory().display().to_string()});
        if panel == Panel::Downloads {
            data["items"] = json!(self.items);
        } else {
            data["version"] = json!(env!("CARGO_PKG_VERSION"));
            data["checking"] = json!(self.updater.is_some());
            let permissions = read(&self.root.join("permissions.json"));
            let mut rows = Vec::new();
            if let Some(values) = permissions.as_object() {
                let mut keys = values.keys().cloned().collect::<Vec<_>>();
                keys.sort();
                for (index, key) in keys.into_iter().enumerate() {
                    let mut parts = key.split('|');
                    rows.push(json!({
                        "index": index,
                        "origin": parts.next().unwrap_or("unknown"),
                        "kind": parts.next().unwrap_or("site"),
                        "allowed": values[&key].as_bool().unwrap_or(false),
                    }));
                }
            }
            data["permissions"] = json!(rows);
        }
        data
    }
    pub fn poll_update(&mut self) {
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
    fn apply(
        &mut self,
        engine: &mut ChromiumEngine,
        panel: Panel,
        action: &str,
    ) -> Result<&'static str, &'static str> {
        if action == "folder" {
            let explorer = PathBuf::from(env::var_os("WINDIR").ok_or("Проводник недоступен")?)
                .join("explorer.exe");
            fs::create_dir_all(self.directory()).map_err(|_| "Папка недоступна")?;
            Command::new(explorer)
                .arg(self.directory())
                .spawn()
                .map_err(|_| "Не удалось открыть папку")?;
            return Ok("");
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
            if let Some(index) = action.strip_prefix("permissions-remove:") {
                let index = index
                    .parse::<usize>()
                    .map_err(|_| "Некорректный индекс решения")?;
                engine
                    .clear_permission(index)
                    .map_err(|_| "Не удалось удалить решение разрешения")?;
                return Ok("Решение разрешения удалено");
            }
        }
        if panel == Panel::Settings {
            let next = self
                .settings
                .changed(action)
                .ok_or("Неизвестная настройка")?;
            engine
                .configure(&next)
                .map_err(|_| "Не удалось применить параметры движка")?;
            if save(&self.root.join("settings.json"), &next.value()).is_err() {
                let _ = engine.configure(&self.settings);
                return Err("Не удалось сохранить настройки");
            }
            self.settings = next;
            if !self.settings.restore {
                save(&self.root.join("tabs.json"), &json!({"active":0,"tabs":[]}))
                    .map_err(|_| "Не удалось очистить сохранённую сессию")?;
            }
            return Ok("Настройки сохранены");
        }
        if let Some(id) = action.strip_prefix("cancel:").filter(|id| self.active(id)) {
            engine
                .cancel(id)
                .map_err(|_| "Не удалось отменить загрузку")?;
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
        for panel in [Panel::Settings, Panel::Downloads] {
            assert_eq!(Panel::identify(panel.url()), Some(panel));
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
}
