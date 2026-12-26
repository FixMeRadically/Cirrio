use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::{digest, signature};
use std::io::{BufReader, Read};
use std::time::Duration;

pub const SHAZAM: &str = "mmioliijnhnoblpgimnlajmefafdfilb";
pub const VOT: &str = "lhcjcppagcbccdfahjleanbanmjeedag";
const PACKAGES:[(&str,&str,&str,&str);3]=[
 ("engine","chromium.zip","https://github.com/ungoogled-software/ungoogled-chromium-windows/releases/download/159.0.8154.112-1.1/ungoogled-chromium_159.0.8154.112-1.1_windows_x64.zip","0605aabc71e05a580023bc660d07ba2bbc704c2605f641d955e35d01d27d311f"),
 ("vot","vot.zip","https://github.com/ilyhalight/voice-over-translation/releases/download/1.12.10/vot-extension-chrome.zip","2a46b7af6b445522c3d9efe6321feec97ed4b261f439a35baae70cf79a03f88a"),
 ("shazam","shazam.crx","https://clients2.google.com/service/update2/crx?response=redirect&prodversion=159.0.0.0&acceptformat=crx3&x=id%3Dmmioliijnhnoblpgimnlajmefafdfilb%26installsource%3Dondemand%26uc","e6596433db464e4e70f5f150a11b3a098f3bb6da550a2da56e25ea1226f61ac1")
];
fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}
fn hash(file: &Path) -> Result<String> {
    let mut f = fs::File::open(file)?;
    let mut ctx = digest::Context::new(&digest::SHA256);
    let mut buf = vec![0; 128 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        ctx.update(&buf[..n]);
    }
    Ok(hex(ctx.finish().as_ref()))
}
fn request(url: &str, start: u64) -> Result<ureq::http::Response<ureq::Body>> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(900)))
        .timeout_per_read(Some(Duration::from_secs(25)))
        .timeout_recv_response(Some(Duration::from_secs(40)))
        .timeout_connect(Some(Duration::from_secs(20)))
        .https_only(true)
        .build()
        .new_agent();
    let mut req = agent
        .get(url)
        .header("User-Agent", "Cirrio/0.2")
        .header("Accept", "application/octet-stream")
        .header("Cache-Control", "no-cache");
    if start > 0 {
        req = req.header("Range", format!("bytes={start}-"))
    }
    Ok(req.call()?)
}
fn get(url: &str) -> Result<impl Read> {
    Ok(request(url, 0)?.into_body().into_reader())
}
fn fetch(url: &str, path: &Path, expected: &str) -> Result<()> {
    if hash(path).is_ok_and(|v| v == expected) {
        return Ok(());
    }
    let tmp = path.with_extension("part");
    let mut last = String::new();
    for _attempt in 0..5 {
        let attempt = (|| -> Result<()> {
            let offset = fs::metadata(&tmp).map(|m| m.len()).unwrap_or_default();
            let res = request(url, offset)?;
            let resume = res.status() == 206 && offset != 0;
            if resume
                && !res
                    .headers()
                    .get("content-range")
                    .and_then(|v| v.to_str().ok())
                    .is_some_and(|s| s.starts_with(&format!("bytes {offset}-")))
            {
                return Err("Неверное смещение файла".into());
            }
            let mut reader = res
                .into_body()
                .into_reader()
                .take(320_000_000u64.saturating_sub(if resume { offset } else { 0 }));
            let mut file = fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(!resume)
                .append(resume)
                .open(&tmp)?;
            std::io::copy(&mut reader, &mut file)?;
            file.sync_all()?;
            drop(file);
            if hash(&tmp)? != expected {
                fs::remove_file(&tmp)?;
                return Err("Пакет изменился, обнови установщик Cirrio".into());
            }
            fs::rename(&tmp, path)?;
            Ok(())
        })();
        match attempt {
            Ok(()) => return Ok(()),
            Err(e) => {
                last = e.to_string();
                if last.contains("416") {
                    let _ = fs::remove_file(&tmp);
                }
                if last.contains("Пакет изменился") {
                    break;
                }
            }
        }
    }
    Err(last.into())
}
fn extension_id(dir: &Path) -> Result<String> {
    let manifest: Value = serde_json::from_slice(&fs::read(dir.join("manifest.json"))?)?;
    let key = STANDARD.decode(manifest["key"].as_str().ok_or("Нет ключа")?)?;
    Ok(hex(&digest::digest(&digest::SHA256, &key).as_ref()[..16])
        .chars()
        .map(|c| (b'a' + c.to_digit(16).unwrap() as u8) as char)
        .collect())
}
pub fn setup(root: &Path, component: &str) -> Result<()> {
    let &(name, file, url, sum) = PACKAGES
        .iter()
        .find(|p| p.0 == component)
        .ok_or("Нет пакета")?;
    let archive = root.join(file);
    fetch(url, &archive, sum)?;
    let dir = root.join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir)?;
    }
    let mut zip = zip::ZipArchive::new(BufReader::new(fs::File::open(&archive)?))?;
    zip.extract(&dir)?;
    if name == "engine" {
        let nested = {
            let entries: Vec<_> = fs::read_dir(&dir)?.collect::<std::result::Result<_, _>>()?;
            (entries.len() == 1)
                .then(|| entries.into_iter().next().unwrap().path())
                .filter(|path| path.is_dir())
        };
        if let Some(nested) = nested {
            for entry in fs::read_dir(&nested)? {
                let entry = entry?;
                let target = dir.join(entry.file_name());
                if target.exists() {
                    if target.is_dir() {
                        fs::remove_dir_all(&target)?;
                    } else {
                        fs::remove_file(&target)?;
                    }
                }
                fs::rename(entry.path(), target)?;
            }
            fs::remove_dir_all(nested)?;
        }
    }
    if name != "engine" && extension_id(&dir)? != if name == "shazam" { SHAZAM } else { VOT } {
        return Err("Неверный ID расширения".into());
    }
    if name == "shazam" {
        let metadata = dir.join("_metadata");
        if metadata.is_dir() {
            fs::remove_dir_all(metadata)?;
        }
    }
    fs::remove_file(archive)?;
    Ok(())
}
const BASE: &str = "https://github.com/FixMeRadically/Cirrio/releases";
pub(crate) fn version(v: &str) -> Option<[u32; 3]> {
    let mut out = [0; 3];
    let mut it = v.split('.');
    for part in &mut out {
        let s = it.next()?;
        *part = s.parse().ok()?;
        if s != part.to_string() {
            return None;
        }
    }
    it.next().is_none().then_some(out)
}
pub fn verify(m: &Value) -> Result<(&str, &str)> {
    let v = m["version"].as_str().ok_or("Нет версии")?;
    let sha = m["digest"].as_str().ok_or("Нет SHA-256")?;
    if version(v).is_none() || sha.len() != 64 || !sha.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Неверный манифест".into());
    }
    let sig = STANDARD.decode(m["signature"].as_str().ok_or("Нет подписи")?)?;
    let public = STANDARD.decode(
        include_str!("../public.pem")
            .lines()
            .nth(1)
            .ok_or("Нет открытого ключа")?,
    )?;
    signature::UnparsedPublicKey::new(&signature::ED25519, &public[12..])
        .verify(format!("{v}:{sha}").as_bytes(), &sig)
        .map_err(|_| "Неверная подпись обновления")?;
    Ok((v, sha))
}
pub fn update(dir: &Path, install: bool) -> Result<Value> {
    let dir = dir.join("Updates");
    fs::create_dir_all(&dir)?;
    let m: Value = if install {
        serde_json::from_slice(&fs::read(dir.join("ready.json"))?)?
    } else {
        serde_json::from_reader(
            get(&format!(
                "{BASE}/latest/download/cirrio.json?ts={}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_secs()
            ))?
            .take(4096),
        )?
    };
    let (v, sha) = verify(&m)?;
    if version(v) <= version(env!("CARGO_PKG_VERSION")) {
        return Ok(json!({"text":"Установлена последняя версия"}));
    }
    let file = format!("Cirrio-{v}.exe");
    let target = dir.join(&file);
    if install {
        if hash(&target)? != sha {
            return Err("Повреждён установщик".into());
        }
        // Keep the native messaging host alive until the installer has finished.
        if !Command::new(target).status()?.success() {
            return Err("Установка не завершена".into());
        }
    } else {
        fetch(&format!("{BASE}/download/v{v}/{file}"), &target, sha)?;
        fs::write(dir.join("ready.json"), serde_json::to_vec(&m)?)?;
    }
    Ok(json!({"text":format!("Готова версия {v}"),"ready":true}))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signatures() {
        let mut m = json!({"version":"0.1.0","digest":"9748b60a9e1a40260263bc3ecd2db18b5682bbf9ddd5616120d5192b8428be11","signature":"dE2BQBXleBF+RRDWqhnp0yWQyYAnGGg9opL1KclOO8lT1vMsFC+v5Zj9Dhv84sC6m86KvWvtYXR2DnUxbgPsBg=="});
        assert!(verify(&m).is_ok());
        m["version"] = json!("9.0.0");
        assert!(verify(&m).is_err());
    }
    #[test]
    fn order() {
        assert!(version("1.11.0") > version("1.2.0"));
        assert!(version("../9.0.0").is_none());
    }
}
