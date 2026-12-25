#![windows_subsystem = "windows"]
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};
mod core;
#[cfg(windows)]
mod core_host;
mod packages;
mod private;
mod shell;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const HIDDEN: u32 = 0x08000000;
const ID: &str = "doidfhhojjfphbjglecbgonpmcajgeob";
const ORIGIN: &str = "chrome-extension://doidfhhojjfphbjglecbgonpmcajgeob/";
const ENGINE: &str = "chrome.exe";
fn local() -> Result<PathBuf> {
    Ok(PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA")?).join("Cirrio"))
}
fn browser(root: &Path, profile: &Path) -> Result<Command> {
    let first = profile.join("Default/Preferences");
    if !first.exists() {
        fs::create_dir_all(profile.join("Default"))?;
        let defaults = json!({
        "browser":{"check_default_browser":false,"show_home_button":true},
        "homepage":format!("{ORIGIN}index.html"),"homepage_is_newtabpage":true,
        "extensions":{"pinned_extensions":[packages::SHAZAM,packages::VOT,ID]},
        "credentials_enable_service":false,
        "profile":{"default_content_setting_values":{"notifications":2,"geolocation":2,"media_stream_mic":2,"media_stream_camera":2,"automatic_downloads":2}},
        "webrtc":{"ip_handling_policy":"disable_non_proxied_udp"},
        "safebrowsing":{"enabled":true},
        "download":{"prompt_for_download":true},
        "dns_prefetching":{"enabled":false},
        "net":{"network_prediction_options":2}
        });
        fs::write(first, serde_json::to_vec(&defaults)?)?;
    }
    let mut c = Command::new(root.join("engine").join(ENGINE));
    c.arg(format!("--user-data-dir={}", profile.display()))
        .args([
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-mode",
            "--disable-search-engine-choice-screen",
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
        ]);
    Ok(c)
}
fn normal(root: &Path, profile: &Path) -> Result<Command> {
    let mut c = browser(root, profile)?;
    let paths = ["ui", "shazam", "vot"].map(|p| root.join(p).to_string_lossy().to_string());
    if paths.iter().any(|p| p.contains(',')) {
        return Err("Путь к программе не должен содержать запятую".into());
    }
    c.arg(format!("--load-extension={}", paths.join(",")));
    Ok(c)
}
fn cleanup_old_versions(root: &Path) {
    let Some(parent) = root.parent() else { return };
    let Ok(entries) = fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == root || !path.is_dir() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if name.starts_with("app-") {
            let _ = fs::remove_dir_all(path);
        }
    }
}
fn import_bookmarks(source: &str) -> Result<Value> {
    let local = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA")?);
    let relative = match source {
        "chrome" => PathBuf::from("Google/Chrome/User Data/Default/Bookmarks"),
        "edge" => PathBuf::from("Microsoft/Edge/User Data/Default/Bookmarks"),
        "brave" => PathBuf::from("BraveSoftware/Brave-Browser/User Data/Default/Bookmarks"),
        _ => return Err("Неизвестный источник".into()),
    };
    let data: Value = serde_json::from_slice(&fs::read(local.join(relative))?)?;
    fn walk(node: &Value, out: &mut Vec<Value>) {
        if node["type"] == "url" {
            if let (Some(title), Some(url)) = (node["name"].as_str(), node["url"].as_str()) {
                if matches!(url.split(':').next(), Some("http" | "https")) {
                    out.push(json!({"title":title,"url":url}));
                }
            }
        }
        if let Some(children) = node["children"].as_array() {
            for child in children {
                walk(child, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(&data["roots"], &mut out);
    Ok(Value::Array(out))
}
fn read_message() -> Result<Value> {
    let mut head = [0; 4];
    let mut r = std::io::stdin().lock();
    r.read_exact(&mut head)?;
    let n = u32::from_le_bytes(head) as usize;
    if n > 65536 {
        return Err("Слишком большой запрос".into());
    }
    let mut bytes = vec![0; n];
    r.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}
fn reply(msg: Value) -> Result<()> {
    let data = serde_json::to_vec(&msg)?;
    let mut w = std::io::stdout().lock();
    w.write_all(&(data.len() as u32).to_le_bytes())?;
    w.write_all(&data)?;
    w.flush()?;
    Ok(())
}
fn host(root: &Path) -> Result<()> {
    let msg = read_message()?;
    let cmd = msg["cmd"].as_str().ok_or("Нет команды")?;
    let data = match cmd {
        "tor" => {
            return private::run(
                root,
                msg["mode"].as_str().unwrap_or("auto"),
                msg["bridge"].as_str().unwrap_or(""),
                false,
            )
        }
        "default" => {
            let explorer =
                PathBuf::from(env::var_os("WINDIR").ok_or("Windows")?).join("explorer.exe");
            Command::new(explorer)
                .arg("ms-settings:defaultapps?registeredAppUser=Cirrio")
                .spawn()?;
            json!(true)
        }
        "check" | "install" => packages::update(&local()?, cmd == "install")?,
        "import" => import_bookmarks(msg["source"].as_str().unwrap_or(""))?,
        "status" => json!({"version":env!("CARGO_PKG_VERSION")}),
        _ => return Err("Недоступная команда".into()),
    };
    reply(json!({"value":data}))
}
fn run() -> Result<()> {
    let exe = env::current_exe()?;
    let root = exe.parent().unwrap();
    let args: Vec<_> = env::args().skip(1).collect();
    let first = args.first().map(String::as_str);
    if !matches!(
        first,
        Some("--prepare" | "--register" | "--tor-test" | "--ui-test")
    ) {
        cleanup_old_versions(&root);
    }
    match first {
        Some(ORIGIN) => {
            if let Err(e) = host(root) {
                let _ = reply(json!({"error":e.to_string()}));
            }
        }
        Some("--prepare") => {
            let component = args.get(1).ok_or("Укажи пакет")?;
            packages::setup(root, component)?;
        }
        Some("--register") => {
            fs::write(
                root.join("host.json"),
                serde_json::to_vec(
                    &json!({"name":"io.cirrio.browser","description":"Cirrio","path":exe,"type":"stdio","allowed_origins":[ORIGIN]}),
                )?,
            )?;
        }
        Some("--tor-test") => private::run(root, "obfs4", "", true)?,
        Some("--ui-test") => shell::start(
            root,
            &root.join(format!("frame-test-{}", std::process::id())),
            None,
            true,
        )?,
        Some("--tor") => private::run(root, "auto", "", false)?,
        Some("--core") => {
            #[cfg(windows)]
            core_host::start(root)?;
        }
        _ => {
            shell::start(root, &local()?.join("Profile"), first, false)?;
        }
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        let message = format!("Cirrio • {e}");
        if matches!(
            env::args().nth(1).as_deref(),
            Some(ORIGIN | "--ui-test" | "--prepare" | "--tor-test" | "--register" | "--core")
        ) {
            eprintln!("{message}");
            if let Ok(exe) = env::current_exe() {
                let _ = fs::write(exe.with_extension("error.txt"), message);
            }
        } else {
            use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};
            let data: Vec<_> = message.encode_utf16().chain([0]).collect();
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    data.as_ptr(),
                    std::ptr::null(),
                    MB_ICONERROR,
                );
            }
        }
        std::process::exit(1)
    }
}
