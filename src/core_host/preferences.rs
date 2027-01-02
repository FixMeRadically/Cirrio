use serde_json::{json, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
pub(super) fn template(kind: &str, title: &str, dark: bool) -> String {
    let html = if matches!(kind, "home" | "bookmarks" | "history") {
        include_str!("home.html")
    } else {
        include_str!("panel.html")
    };
    html.replace(
        "<html lang=",
        if dark {
            r#"<html class="dark" lang="#
        } else {
            "<html lang="
        },
    )
    .replace("@studioHTML", include_str!("appearance.html"))
    .replace("@studioJS", include_str!("appearance.js"))
    .replace("@catalog", include_str!("visual.json"))
    .replace("@studioCSS", include_str!("appearance.css"))
    .replace("@boardCSS", include_str!("board.css"))
    .replace("@popup", include_str!("popup.js"))
    .replace("@boardJS", include_str!("board.js"))
    .replace("@wall", include_str!("wall.css"))
    .replace("@brands", include_str!("brands.html"))
    .replace("@kind", kind)
    .replace("@title", title)
}

// Grid positions and display variants only. Never accept CSS, HTML or native commands.
pub(super) fn valid_board(value: &Value) -> bool {
    let Some(rows) = value.as_array() else {
        return false;
    };
    if rows.len() > 24 {
        return false;
    }
    let mut unique = std::collections::HashSet::new();
    rows.iter().all(|row| {
        let Some(fields) = row.as_object() else {
            return false;
        };
        if fields.len() != 7 {
            return false;
        }
        let [Some(x), Some(y), Some(w), Some(h)] =
            ["x", "y", "w", "h"].map(|k| row[k].as_u64().filter(|n| *n <= 24))
        else {
            return false;
        };
        if w < 2 || h < 2 || x + w > 24 || y + h > 24 {
            return false;
        }
        let [Some(kind), Some(style), Some(text)] =
            ["kind", "style", "text"].map(|k| row[k].as_str())
        else {
            return false;
        };
        if (catalog()["clock"].get(style).is_none()
            && (kind == "clock" || catalog()["shapes"].get(style).is_none()))
            || text.len() > 2048
        {
            return false;
        }
        match kind {
            "link" => crate::web(text)
                .as_ref()
                .is_some_and(crate::address::persistable),
            "note" => true,
            "tiles" | "search" => text.is_empty() && unique.insert(kind),
            "progressWeek" | "progressMonth" | "progressQuarter"
            | "utc" | "progressDay" | "progressYear" | "greeting" | "clock" | "date" | "calendar"
            | "settings" | "downloads" | "history" | "bookmarks" => text.is_empty(),
            _ => false,
        }
    })
}

fn catalog() -> &'static Value {
    static DATA: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("visual.json")).unwrap())
}

// Only static token names cross the WebUI boundary. Never deserialize general
// browser preferences, file paths or CSS from an appearance command.
pub(super) fn valid_visual(v: &Value) -> bool {
    v.as_object().is_some_and(|fields| {
        fields.iter().all(|(key, value)| match key.as_str() {
            "name" => value.as_str().is_some_and(|s| {
                s.chars().count() <= 60
                    && !s.chars().any(|c| {
                        c.is_control()
                            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    })
            }),
            "greeting" | "splash" => value.is_boolean(),
            "accentCustom" | "backgroundCustom" => value.as_str().is_some_and(|color| {
                color.len() == 7
                    && color.starts_with('#')
                    && color[1..].bytes().all(|b| b.is_ascii_hexdigit())
            }),
            "mainmenu" | "tabmenu" | "confirm" => value
                .as_str()
                .is_some_and(|token| catalog()["popup"].get(token).is_some()),
            _ => value
                .as_str()
                .is_some_and(|token| catalog()[key].get(token).is_some()),
        })
    })
}

const TILE_SIZES: [u8; 5] = [44, 56, 68, 84, 100];

pub(super) fn tile_size_action(action: &str) -> Option<u8> {
    let raw = action.strip_prefix("size")?;
    let size = raw.parse::<u8>().ok()?;
    (TILE_SIZES.contains(&size) && raw == size.to_string()).then_some(size)
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Settings {
    pub search_engine: &'static str,
    pub dark_mode: bool,
    pub restore: bool,
    pub block_third_party: bool,
    pub ask: bool,
    pub https_only: bool,
    pub remember: bool,
    pub directory: Option<PathBuf>,
    pub allow_downloads: bool,
    pub board: Value,
    pub visual: Value,
    pub motion: bool,
    pub ask_each_time: bool,
    pub menu_accent: u8,
    pub menu_shape: u8,
    pub compact_menu: bool,
    pub tile_size: u8,
    pub tint: &'static str,
    pub backdrop: &'static str,
    pub tile_columns: u8,
    pub corner_style: &'static str,
}
impl Settings {
    pub fn from(v: &Value) -> Self {
        Self {
            search_engine: match v["search_engine"].as_str() {
                Some("Google") => "Google",
                Some("Яндекс") => "Яндекс",
                Some("DuckDuckGo Lite") => "DuckDuckGo Lite",
                _ => "DuckDuckGo Lite",
            },
            dark_mode: v["dark_mode"].as_bool().unwrap_or(false),
            restore: v["restore"].as_bool().unwrap_or(true),
            block_third_party: v["block_third_party"].as_bool().unwrap_or(true),
            remember: v["remember"].as_bool().unwrap_or(true),
            https_only: v["https_only"].as_bool().unwrap_or(true),
            ask: v["ask"].as_bool().unwrap_or(false),
            directory: v["directory"]
                .as_str()
                .map(PathBuf::from)
                .filter(|p| local_directory(p)),
            allow_downloads: v["allow_downloads"].as_bool().unwrap_or(true),
            visual: if valid_visual(&v["visual"]) {
                v["visual"].clone()
            } else {
                json!({})
            },
            board: if valid_board(&v["board"]) {
                v["board"].clone()
            } else {
                json!([])
            },
            motion: v["motion"].as_bool().unwrap_or(true),
            ask_each_time: v["ask_each_time"].as_bool().unwrap_or(true),
            menu_accent: v["menu_accent"].as_u64().unwrap_or(0).min(3) as u8,
            menu_shape: v["menu_shape"].as_u64().unwrap_or(0).min(2) as u8,
            compact_menu: v["compact_menu"].as_bool().unwrap_or(false),
            tile_size: v["tile_size"]
                .as_u64()
                .and_then(|v| u8::try_from(v).ok())
                .filter(|v| TILE_SIZES.contains(v))
                .unwrap_or(68),
            tint: match v["tint"].as_str() {
                Some("mono") => "mono",
                Some("mint") => "mint",
                Some("violet") => "violet",
                _ => "brand",
            },
            backdrop: match v["backdrop"].as_str() {
                Some("plain") => "plain",
                Some("mist") => "mist",
                _ => "pearl",
            },
            tile_columns: v["tile_columns"].as_u64().unwrap_or(8).clamp(4, 8) as u8,
            corner_style: match v["corner_style"].as_str() {
                Some("soft") => "soft",
                Some("square") => "square",
                _ => "round",
            },
        }
    }
    pub(super) fn value(&self) -> Value {
        json!({"search_engine":self.search_engine,"dark_mode":self.dark_mode,"restore":self.restore,
        "remember":self.remember,"block_third_party":self.block_third_party,"allow_downloads":self.allow_downloads,"https_only":self.https_only,"ask":self.ask,"directory":self.directory,"tile_columns":self.tile_columns,"corner_style":self.corner_style,"board":self.board,"visual":self.visual,"motion":self.motion,"ask_each_time":self.ask_each_time,"menu_shape":self.menu_shape,"menu_accent":self.menu_accent,"compact_menu":self.compact_menu,"tile_size":self.tile_size,"tint":self.tint,"backdrop":self.backdrop})
    }
    pub(super) fn changed(&self, action: &str) -> Option<Self> {
        let mut next = self.clone();
        match action {
            "duck" => next.search_engine = "DuckDuckGo",
            "duck-lite" => next.search_engine = "DuckDuckGo Lite",
            "google" => next.search_engine = "Google",
            "yandex" => next.search_engine = "Яндекс",
            "theme" => next.dark_mode = !self.dark_mode,
            "restore" => next.restore = !self.restore,
            "remember" => next.remember = !self.remember,
            "cookies" => next.block_third_party = !self.block_third_party,
            "https" => next.https_only = !self.https_only,
            "ask" => next.ask = !self.ask,
            "default-folder" => next.directory = None,
            "allow" => next.allow_downloads = !self.allow_downloads,
            "accent0" | "accent1" | "accent2" | "accent3" => {
                next.menu_accent = action[6..].parse().ok()?
            }
            "shape0" | "shape1" | "shape2" => next.menu_shape = action[5..].parse().ok()?,
            "ask-each-time" => next.ask_each_time = !self.ask_each_time,
            "motion" => next.motion = !self.motion,
            "compact_menu" => next.compact_menu = !self.compact_menu,
            s if s.starts_with("size") => next.tile_size = tile_size_action(s)?,
            "tint-brand" => next.tint = "brand",
            "tint-mono" => next.tint = "mono",
            "tint-mint" => next.tint = "mint",
            "tint-violet" => next.tint = "violet",
            "bg-pearl" => next.backdrop = "pearl",
            "bg-plain" => next.backdrop = "plain",
            "bg-mist" => next.backdrop = "mist",
            s if s.starts_with("studio:") && s.len() <= 128 * 1024 => {
                let mut v: Value = serde_json::from_str(&s[7..]).ok()?;
                if v.as_object()?.len() != 2
                    || !valid_visual(&v["visual"])
                    || !valid_board(&v["board"])
                {
                    return None;
                }
                next.visual = v["visual"].take();
                next.board = v["board"].take();
                next.backdrop = "pearl";
            }
            s if s.starts_with("visual:") && s.len() <= 2048 => {
                let v: Value = serde_json::from_str(&s[7..]).ok()?;
                if !valid_visual(&v) {
                    return None;
                }
                next.visual = v;
                next.backdrop = "pearl";
            }
            s if s.starts_with("board:") => {
                let board = serde_json::from_str(&s[6..]).ok()?;
                if !valid_board(&board) {
                    return None;
                }
                next.board = board;
            }
            "columns4" => next.tile_columns = 4,
            "columns6" => next.tile_columns = 6,
            "columns8" => next.tile_columns = 8,
            "corner-round" => next.corner_style = "round",
            "corner-soft" => next.corner_style = "soft",
            "corner-square" => next.corner_style = "square",
            "reset" => next = Self::from(&Value::Null),
            _ => return None,
        }
        // Legacy individual controls take precedence when edited after a theme.
        for (prefix, token) in [
            ("bg-", "background"),
            ("corner-", "shapes"),
            ("accent", "accent"),
            ("shape", "popup"),
            ("tint-", "icons"),
        ] {
            if action.starts_with(prefix) {
                if let Some(fields) = next.visual.as_object_mut() {
                    fields.remove(token);
                    if matches!(token, "accent" | "background") {
                        fields.remove(&format!("{token}Custom"));
                    }
                }
            }
        }
        Some(next)
    }
}

pub(super) fn read_limited(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    use io::Read;
    let file = fs::File::open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.len() > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}
pub(super) fn save(path: &Path, data: &Value) -> io::Result<()> {
    use io::Write;
    let bytes = serde_json::to_vec_pretty(data)?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let tmp = path.with_extension(format!("json.{}.part", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| {
        file.write_all(&bytes)?;
        if path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|s| s == "restore.preparing")
            || matches!(
                path.file_name().and_then(|n| n.to_str()),
                Some("vault.json" | "permissions.json")
            )
        {
            file.sync_all()?;
        }
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

pub(super) fn local_directory(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        && path.is_dir()
}
pub(super) fn default_links() -> Vec<Value> {
    [
        ("YouTube", "youtube.com"),
        ("Telegram", "web.telegram.org"),
        ("GitHub", "github.com"),
        ("ChatGPT", "chatgpt.com"),
        ("Figma", "figma.com"),
        ("Музыка", "music.yandex.ru"),
        ("Почта", "mail.google.com"),
    ]
    .into_iter()
    .map(|(name, host)| json!({"title":name,"url":format!("https://{host}/")}))
    .collect()
}
