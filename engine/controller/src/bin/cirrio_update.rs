#![windows_subsystem = "windows"]
// Run out of process. No PowerShell, Git, tokens or elevation on client machines.
#[path = "../../../../src/update_transport.rs"]
mod transport;
use serde_json::{json, Value};
use std::{
    env,
    fs::{self, File},
    io::{Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
    thread::sleep,
    time::{Duration, SystemTime},
};
use transport::*;

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const PIN: &str = include_str!("../../../chromium.json");
const MAX: u64 = 240 * 1024 * 1024;
const READY: &str = "ready-native.json";
const STATUS: &str = "status.txt";
const INSTALL: &str = "Programs/CirrioNativePreview";

fn read(path: &Path) -> Result<Value> {
    let mut buf = Vec::new();
    File::open(path)?.take(65537).read_to_end(&mut buf)?;
    if buf.len() > 65536 {
        return Err("Слишком большой манифест".into());
    }
    Ok(serde_json::from_slice(
        buf.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&buf),
    )?)
}
fn atomic(path: &Path, data: &[u8]) -> Result<()> {
    let tmp = path.with_extension(format!("part-{}", std::process::id()));
    let mut f = File::create_new(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    fs::rename(tmp, path)?;
    Ok(())
}
fn regular(path: &Path) -> Result<()> {
    if path.symlink_metadata()?.file_attributes() & 0x400 != 0 {
        return Err("Недопустимая ссылка".into());
    }
    Ok(())
}
fn lock(path: &Path) -> Result<File> {
    Ok(File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .share_mode(0)
        .open(path)?)
}
fn engine(s: &str) -> Option<[u32; 4]> {
    let mut v = [0; 4];
    let mut parts = s.split('.');
    for n in &mut v {
        let p = parts.next()?;
        *n = p.parse().ok()?;
        if n.to_string() != p {
            return None;
        }
    }
    parts.next().is_none().then_some(v)
}
fn allows(old: &Value, new: &Value) -> Result<bool> {
    let app = |m: &Value| {
        m["version"]
            .as_str()
            .and_then(version)
            .ok_or("Некорректная версия")
    };
    let chrome = |m: &Value| {
        m["chromium"]
            .as_str()
            .and_then(engine)
            .ok_or("Некорректный движок")
    };
    let rev = |m: &Value| {
        m["revision"]
            .as_u64()
            .filter(|n| (1..=999999).contains(n))
            .ok_or("Некорректная ревизия")
    };
    let (a, b) = (app(old)?, app(new)?);
    let (c, d) = (chrome(old)?, chrome(new)?);
    let (r, s) = (rev(old)?, rev(new)?);
    Ok(b >= a && d >= c && (b > a || d > c || s > r) && (d > c || s >= r))
}
fn current() -> Result<Value> {
    let mut v: Value = serde_json::from_str(PIN)?;
    v["chromium"] = v["version"].take();
    v["version"] = json!(CURRENT);
    v["revision"] = v["previewRevision"].take();
    Ok(v)
}
fn validate(m: &Value) -> Result<(&str, String, u64)> {
    let v = m["version"].as_str().ok_or("Нет версии")?;
    let hash = verify_signed_digest(v, m)?;
    let size = m["size"]
        .as_u64()
        .filter(|s| (1..=MAX).contains(s))
        .ok_or("Неверный размер")?;
    let chrome = m["chromium"].as_str().ok_or("Нет версии Chromium")?;
    let rev = m["revision"].as_u64().ok_or("Нет ревизии")?;
    verify_signature(
        &format!("Cirrio/native/windows-x64/v1:{v}:{chrome}:{rev}:{size}:{hash}"),
        &m["nativeSignature"],
    )?;
    Ok((v, hash, size))
}
fn cached(dir: &Path, hash: &str, size: u64) -> Result<(PathBuf, File)> {
    let path = dir.join(format!("{hash}.exe"));
    regular(&path)?;
    let file = File::options().read(true).share_mode(1).open(&path)?;
    if file.metadata()?.len() != size {
        return Err("Неполный установщик".into());
    }
    verify_file(&file, hash)?;
    Ok((path, file))
}
fn download(dir: &Path, m: &Value) -> Result<()> {
    let (v, hash, size) = validate(m)?;
    if cached(dir, &hash, size).is_ok() {
        return Ok(());
    }
    let tmp = dir.join(format!("{hash}.part"));
    if tmp.exists() {
        regular(&tmp)?;
        fs::remove_file(&tmp)?;
    }
    let mut file = File::create_new(&tmp)?;
    let url = format!("https://github.com/{REPO}/releases/download/v{v}/Cirrio-{v}.exe");
    let mut body = fetch(&url, 600)?.take(size + 1);
    if std::io::copy(&mut body, &mut file)? != size {
        return Err("Неполный установщик".into());
    }
    file.sync_all()?;
    drop(file);
    verify_file(File::open(&tmp)?, &hash)?;
    fs::rename(tmp, dir.join(format!("{hash}.exe")))?;
    Ok(())
}
fn check(dir: &Path, force: bool) -> Result<()> {
    let _guard = lock(&dir.join("fetch.lock"))?;
    let status = |s: &str| atomic(&dir.join(STATUS), s.as_bytes());
    let last = dir.join(format!("checked-{CURRENT}"));
    if !force
        && last
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age < Duration::from_secs(6 * 3600))
    {
        return Ok(());
    }
    let result = (|| -> Result<()> {
        status("Проверяю GitHub…")?;
        let url = format!("https://github.com/{REPO}/releases/latest/download/cirrio.json");
        let m = metadata(&url, 4096)?;
        let (v, digest, _) = validate(&m)?;
        // A release can be withdrawn or superseded between checks.
        let ready = dir.join(READY);
        if ready.try_exists()? {
            let old = read(&ready)
                .ok()
                .and_then(|v| validate(&v).ok().map(|(_, hash, _)| hash));
            if old.as_deref() != Some(&digest) || !allows(&current()?, &m)? {
                fs::remove_file(&ready)?;
                if let Some(hash) = old {
                    let _ = fs::remove_file(dir.join(format!("{hash}.exe")));
                }
            }
        }
        if allows(&current()?, &m)? {
            status(&format!("Загружаю и проверяю Cirrio {v}…"))?;
            if download(dir, &m).is_err() {
                sleep(Duration::from_secs(2));
                download(dir, &m)?
            }
            atomic(&dir.join(READY), &serde_json::to_vec(&m)?)?;
            status(&format!(
                "Cirrio {v} готов. Обновление установится после закрытия браузера."
            ))?;
        } else {
            status(&format!(
                "Установлена версия {CURRENT}. Новых совместимых обновлений нет."
            ))?;
        }
        atomic(&last, b"ok")
    })();
    if result.is_err() {
        status("Не удалось получить или проверить обновление. Повтори проверку позже.")?
    }
    result
}
fn apply(dir: &Path) -> Result<()> {
    let _guard = lock(&dir.join("fetch.lock"))?;
    let m = read(&dir.join(READY))?;
    let (_, hash, size) = validate(&m)?;
    if !allows(&current()?, &m)? {
        return Ok(());
    }
    let (path, _file) = cached(dir, &hash, size)?;
    Command::new(path).arg("/S").current_dir(dir).spawn()?;
    Ok(())
}

#[path = "deploy/mod.rs"]
mod deploy;
fn run() -> Result<()> {
    let base = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("Нет каталога приложения")?);
    if !base.is_absolute() {
        return Err("Неверный путь".into());
    }
    let dir = base.join("CirrioNative/Updates");
    fs::create_dir_all(&dir)?;
    regular(&dir)?;
    let args: Vec<_> = env::args_os().skip(1).collect();
    match args.as_slice() {
        [mode, stage, setup] if mode == "--deploy" => {
            deploy::install(&base, Path::new(stage), Path::new(setup))
        }
        [mode] if mode == "--check" || mode == "--auto" => check(&dir, mode == "--check"),
        [mode] if mode == "--apply" => apply(&dir),
        [mode] if mode == "--verify-latest" => {
            let m = metadata(
                &format!("https://github.com/{REPO}/releases/latest/download/cirrio.json"),
                4096,
            )?;
            if validate(&m)?.0 != CURRENT {
                return Err("Не совпадает версия Latest".into());
            }
            download(&dir, &m)
        }
        _ => Err("Unknown operation".into()),
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_downgrades() {
        let old = current().unwrap();
        assert!(!allows(&old, &old).unwrap());
        for v in ["0.1.0", "0.2.9", "0.3.17", "0.4.5"] {
            let mut older = old.clone();
            older["version"] = json!(v);
            older["revision"] = json!(1);
            assert!(allows(&older, &old).unwrap());
            assert!(!allows(&old, &older).unwrap());
        }
        let mut bad = old.clone();
        bad["chromium"] = json!("1.2.3.4");
        bad["version"] = json!("9.0.0");
        assert!(!allows(&old, &bad).unwrap());
        assert!(validate(&bad).is_err());
    }
}
