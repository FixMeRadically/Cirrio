#![windows_subsystem = "windows"]
// Standalone so a slow request cannot block CEF shutdown.
use aws_lc_rs::{digest, signature};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use std::{
    env,
    fs::{self, File},
    io::{Read, Write},
    os::windows::fs::OpenOptionsExt,
    process::Command,
    time::Duration,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const REPO: &str = "FixMeRadically/Cirrio";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.');
    let mut v = [0; 3];
    for n in &mut v {
        let p = parts.next()?;
        *n = p.parse().ok()?;
        if n.to_string() != p {
            return None;
        }
    }
    parts.next().is_none().then_some(v)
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

fn verify_manifest(tag: &str, asset: &Value, m: &Value) -> Result<String> {
    let hash = m["digest"].as_str().ok_or("Нет SHA-256")?;
    if m["version"] != tag
        || version(tag).is_none()
        || hash.len() != 64
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        || asset["digest"] != format!("sha256:{hash}")
    {
        return Err("Версия или SHA-256 не совпадает с релизом".into());
    }
    let der = STANDARD.decode(
        include_str!("../public.pem")
            .lines()
            .nth(1)
            .ok_or("Нет ключа")?,
    )?;
    let key = signature::UnparsedPublicKey::new(
        &signature::ED25519,
        der.get(12..).ok_or("Неверный ключ")?,
    );
    let sig = STANDARD.decode(m["signature"].as_str().ok_or("Нет подписи")?)?;
    key.verify(format!("{tag}:{hash}").as_bytes(), &sig)
        .map_err(|_| "Неверная подпись Cirrio")?;
    Ok(hash.to_owned())
}

fn fetch(url: &str, seconds: u64) -> Result<impl Read> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(seconds)))
        .user_agent(concat!("CirrioUpdate/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let response = match agent.get(url).call() {
        Err(ureq::Error::Io(_)) => {
            std::thread::sleep(Duration::from_millis(800));
            agent.get(url).call()?
        }
        other => other?,
    };
    if response.status() != 200 {
        return Err("Сервер не вернул файл целиком".into());
    }
    Ok(response.into_body().into_reader())
}

fn metadata(url: &str, limit: u64) -> Result<Value> {
    let mut buf = Vec::new();
    fetch(url, 30)?.take(limit + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > limit {
        return Err("Слишком большой ответ сервера".into());
    }
    Ok(serde_json::from_slice(&buf)?)
}

fn verify_file(mut file: impl Read, expected: &str) -> Result<()> {
    let mut ctx = digest::Context::new(&digest::SHA256);
    let mut bytes = [0u8; 65536];
    loop {
        let n = file.read(&mut bytes)?;
        if n == 0 {
            break;
        }
        ctx.update(&bytes[..n]);
    }
    let actual: String = ctx
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if actual != expected {
        return Err("Файл повреждён. Установка отменена".into());
    }
    Ok(())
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
