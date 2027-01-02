#![windows_subsystem = "windows"]
// Standalone so a slow request cannot block CEF shutdown.
mod update_transport;
use update_transport::*;
use serde_json::Value;
use std::{
    env,
    fs::{self, File},
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    process::Command,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CURRENT: &str = env!("CARGO_PKG_VERSION");
fn verify_manifest(tag: &str, asset: &Value, m: &Value) -> Result<String> {
    let hash = verify_signed_digest(tag, m)?;
    if asset["digest"] != format!("sha256:{hash}") {
        return Err("SHA-256 не совпадает с релизом".into());
    }
    Ok(hash)
}
fn latest(releases: &Value) -> Result<(&str, &Value)> {
    releases
        .as_array()
        .ok_or("Некорректный ответ GitHub")?
        .iter()
        .filter(|r| r["draft"] == false)
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?.strip_prefix('v')?;
            let number = version(tag)?;
            let assets = r["assets"].as_array()?;
            let name = format!("Cirrio-{tag}-offline.exe");
            let exe = assets.iter().find(|a| a["name"] == name)?;
            assets.iter().find(|a| a["name"] == "cirrio.json")?;
            Some((number, tag, exe))
        })
        .max_by_key(|r| r.0)
        .map(|(_, tag, exe)| (tag, exe))
        .ok_or_else(|| "Нет сборки с манифестом".into())
}

fn dialog(message: &str, flags: u32) -> i32 {
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(message).as_ptr(),
            wide("Обновление Cirrio").as_ptr(),
            flags | MB_SETFOREGROUND,
        )
    }
}

fn run(dry: bool) -> Result<String> {
    let releases = metadata(
        &format!("https://api.github.com/repos/{REPO}/releases?per_page=20"),
        2_000_000,
    )?;
    let (tag, asset) = latest(&releases)?;
    let url = format!("https://github.com/{REPO}/releases/download/v{tag}");
    let manifest = metadata(&format!("{url}/cirrio.json"), 8192)?;
    let hash = verify_manifest(tag, asset, &manifest)?;
    let current = version(CURRENT).ok_or("Неверная версия приложения")?;
    let next = version(tag).ok_or("Неверный тег")?;
    if next <= current && !dry {
        return Ok(format!(
            "Cirrio {CURRENT}\nБолее свежих сборок на GitHub нет."
        ));
    }
    let size = asset["size"]
        .as_u64()
        .filter(|v| (1..=768 * 1024 * 1024).contains(v))
        .ok_or("Неверный размер файла")?;
    if !dry && dialog(&format!("Доступна предварительная версия Cirrio {tag} ({} МБ).\n\nСкачать, проверить и установить? Новая версия откроется после перезапуска браузера.",size/1_000_000),MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2)!=IDYES {
        return Ok(String::new())
    }
    let dir = env::temp_dir().join(format!("CirrioUpdate-{tag}-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let name = format!("Cirrio-{tag}-offline.exe");
    let path = dir.join(&name);
    let result = (|| -> Result<String> {
        let mut file = File::create_new(&path)?;
        let mut stream = fetch(&format!("{url}/{name}"), 600)?.take(size + 1);
        if std::io::copy(&mut stream, &mut file)? != size {
            return Err("Размер файла не совпадает с релизом".into());
        }
        file.flush()?;
        drop(file);
        // Keep a read-only sharing handle until NSIS exits.
        let locked = File::options().read(true).share_mode(1).open(&path)?;
        verify_file(&locked, &hash)?;
        if dry {
            return Ok(format!("Cirrio {tag} Ed25519 OK, SHA-256 {hash}"));
        }
        if !Command::new(&path)
            .arg("/S")
            .current_dir(&dir)
            .status()?
            .success()
        {
            return Err("Установщик завершился с ошибкой".into());
        }
        Ok(format!(
            "Cirrio {tag} установлен. Закрой все окна Cirrio и открой браузер через ярлык."
        ))
    })();
    let _ = fs::remove_file(path);
    let _ = fs::remove_dir(dir);
    result
}

fn main() {
    let dry = env::args_os().nth(1).is_some_and(|s| s == "--dry-run");
    let (message, error) = match run(dry) {
        Ok(msg) => (msg, false),
        Err(e) => (format!("Не удалось обновить Cirrio.\n{e}"), true),
    };
    if dry {
        println!("{message}")
    } else if !message.is_empty() {
        dialog(
            &message,
            MB_OK
                | if error {
                    MB_ICONERROR
                } else {
                    MB_ICONINFORMATION
                },
        );
    }
    if error {
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn release_order_is_numeric_and_rejects_drafts() {
        let r = |v: &str, draft: bool| json!({"tag_name":format!("v{v}"),"draft":draft,"assets":[{"name":"cirrio.json"},{"name":format!("Cirrio-{v}-offline.exe")}]});
        let data = json!([
            r("0.3.9", false),
            r("1.0.0", true),
            r("0.3.10", false),
            r("../9", false)
        ]);
        assert_eq!(latest(&data).unwrap().0, "0.3.10");
        for bad in ["0.03.1", "1.2.3.4", "-1.0.0", "1.2.3-beta", "1.2"] {
            assert!(version(bad).is_none())
        }
    }
    #[test]
    fn released_manifest_and_tampering() {
        let mut m = json!({"version":"0.3.5","digest":"5a344c3a6e1b06a1b7455f5739b5f8df56e6b39de42955b2b3e8aae67047d39e","signature":"FkiqEcE+RDkwM5TkFHGyjE5H1sub5ub8RbGnjHhBbPAmMX/ogsALCmDUxDgadT9sSqzt7X4K+ptkYbYA3psGCg=="});
        let asset = json!({"digest":format!("sha256:{}",m["digest"].as_str().unwrap())});
        let digest = verify_manifest("0.3.5", &asset, &m).unwrap();
        assert!(verify_file(&b"truncated"[..], &digest).is_err());
        assert!(verify_manifest("0.3.5", &Value::Null, &m).is_err());
        m["version"] = json!("0.3.6");
        assert!(verify_manifest("0.3.6", &asset, &m).is_err());
    }
}
