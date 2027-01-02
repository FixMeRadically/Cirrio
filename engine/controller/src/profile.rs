//! Only explicit opt-in sites and DPAPI ciphertext survive a preview session.
//! The installed Core profile is deliberately outside this module's namespace.
use crate::{
    web,
    windows_vault::{prompt, transform},
    Message,
};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    path::Path,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use zeroize::Zeroizing;
type Sites = BTreeMap<String, (bool, Vec<u8>)>;
pub(crate) fn import_passwords(root: &Path, path: &Path) -> Result<usize, &'static str> {
    let error = "Хранилище паролей недоступно";
    let lock = File::options()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(root.join("profile.lock"))
        .map_err(|_| error)?;
    lock.try_lock().map_err(|_| error)?;
    let file = root.join("sites-v1.json");
    let mut sites = load(&file).ok_or(error)?;
    let raw = crate::preferences::read_limited(path, 8 * 1024 * 1024)
        .map_err(|_| "CSV паролей не удалось прочитать")?;
    let count = crate::windows_vault::import_csv(raw, |origin, cipher| {
        let entry = sites.entry(origin).or_default();
        if !entry.1.is_empty() {
            return Ok(false);
        }
        entry.1 = cipher;
        Ok(true)
    })?;
    store(&file, &sites).ok_or("Не удалось сохранить пароли")?;
    Ok(count)
}
pub(crate) fn origins(root: &Path) -> Vec<String> {
    load(&root.join("sites-v1.json"))
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, (_, data))| !data.is_empty())
        .map(|(key, _)| key)
        .collect()
}
pub(crate) fn forget(root: &Path, site: &str) -> Result<(), &'static str> {
    origin(site).ok_or("Неверный сайт")?;
    remove(root, Some(site))
}
pub(crate) fn forget_all(root: &Path) -> Result<(), &'static str> {
    remove(root, None)
}
fn remove(root: &Path, site: Option<&str>) -> Result<(), &'static str> {
    let error = "Хранилище недоступно";
    let lock = File::options()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(root.join("profile.lock"))
        .map_err(|_| error)?;
    lock.try_lock().map_err(|_| error)?;
    let path = root.join("sites-v1.json");
    let mut sites = load(&path).ok_or(error)?;
    sites.retain(|key, (marked, cipher)| {
        if site.is_none_or(|s| s == key) {
            cipher.clear()
        }
        *marked || !cipher.is_empty()
    });
    store(&path, &sites).ok_or(error)
}

fn origin(input: &str) -> Option<String> {
    let u = web(input)?;
    (u.scheme() == "https" && u.origin().ascii_serialization() == input).then(|| input.to_owned())
}
fn load(path: &Path) -> Option<Sites> {
    match crate::preferences::read_limited(path, 4_194_304) {
        Ok(bytes) => {
            let sites: Sites = serde_json::from_slice(&bytes).ok()?;
            sites
                .iter()
                .all(|(site, (_, cipher))| origin(site).is_some() && cipher.len() <= 32768)
                .then_some(sites)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Sites::new()),
        Err(_) => None,
    }
}
fn store(path: &Path, sites: &Sites) -> Option<()> {
    let bytes = serde_json::to_vec(sites).ok()?;
    if bytes.len() > 4_194_304 {
        return None;
    }
    crate::preferences::write_sealed(path, &bytes).ok()
}
fn apply(root: &Path, m: &mut Message) -> Option<()> {
    let site = std::str::from_utf8(m.text.get(..m.size as usize)?)
        .ok()?
        .to_owned();
    if m.op != 4 {
        origin(&site)?;
    }
    fs::create_dir_all(root).ok()?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("profile.lock"))
        .ok()?;
    lock.try_lock().ok()?;
    let path = root.join("sites-v1.json");
    let mut sites = load(&path)?;
    if m.op == 4 {
        let mut saved = sites.iter().filter(|(_, v)| v.0).map(|(k, _)| k);
        let next = saved
            .clone()
            .find(|k| **k > site)
            .or_else(|| saved.next())?;
        m.text
            .get_mut(..next.len())?
            .copy_from_slice(next.as_bytes());
        m.size = next.len() as u32;
        return Some(());
    }
    let record = sites.entry(site.clone()).or_default();
    match m.op {
        1 => record.0 = !record.0,
        2 if record.1.is_empty() => {
            let hwnd = m.id as *mut std::ffi::c_void;
            if hwnd.is_null() || unsafe { GetForegroundWindow() } != hwnd {
                return None;
            }
            let cipher = unsafe { prompt(hwnd, &site) }.ok()??;
            // Do not commit credentials if DPAPI cannot read back the record.
            let proof = Zeroizing::new(transform(&cipher, &site, false).ok()?);
            if proof.is_empty() {
                return None;
            }
            record.1 = cipher;
        }
        3 if !record.1.is_empty() => record.1.clear(),
        5 => {}
        _ => return None,
    }
    m.flags = u32::from(record.0) | (u32::from(!record.1.is_empty()) << 1);
    if m.op == 5 {
        return Some(());
    }
    if m.flags == 0 {
        sites.remove(&site);
    }
    store(&path, &sites)
}

// Separate from the tab borrow: Windows credential UI runs a nested message loop.
/// # Safety
/// Caller owns a valid exclusive Message for the entire call. Only native UI
/// can supply its HWND. Contents returned to Chromium never include secrets.
#[no_mangle]
pub unsafe extern "C" fn cirrio_profile_v1(ptr: *mut Message) -> bool {
    if crate::core_host::private_window() {
        return false;
    }
    let Some(m) = ptr.as_mut() else {
        return false;
    };
    let Some(root) = std::env::var_os("LOCALAPPDATA") else {
        return false;
    };
    let root = Path::new(&root);
    root.is_absolute() && apply(&root.join("CirrioNative").join("Preview"), m).is_some()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn csv_preserves_existing_credentials_and_rejects_bad_rows() {
        let dir = std::env::temp_dir().join(format!("cirrio-csv-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("sites-v1.json");
        let csv = dir.join("export.csv");
        let site = "https://login.example";
        store(&file, &Sites::from([(site.to_owned(), (true, vec![]))])).unwrap();
        fs::write(&csv, "\u{feff}\"url\",username,password\r\nhttps://login.example/x,user,\"synthetic,\n\"\"quoted\"\"\"\r\nhttps://login.example,other,replacement\r\nhttp://other.example,u,p\r\nhttps://user:pass@bad.example,u,p").unwrap();
        assert_eq!(import_passwords(&dir, &csv), Ok(1));
        let sites = load(&file).unwrap();
        assert_eq!(sites.len(), 1);
        assert!(sites[site].0);
        let plain = transform(&sites[site].1, site, false).unwrap();
        assert_eq!(
            serde_json::from_slice::<[String; 2]>(&plain).unwrap(),
            ["user", "synthetic,\n\"quoted\""]
        );
        let saved = fs::read(&file).unwrap();
        assert!(!String::from_utf8_lossy(&saved).contains("synthetic"));
        assert!(import_passwords(&dir, &csv).is_err());
        fs::write(
            &csv,
            "url,username,password\nhttps://new.example,a,b\n\"broken",
        )
        .unwrap();
        assert!(import_passwords(&dir, &csv).is_err());
        assert_eq!(fs::read(&file).unwrap(), saved);
        let oversized = format!(
            "url,username,password\nhttps://new.example,a,b\n{}",
            "http://skip.example,a,b\n".repeat(2000)
        );
        fs::write(&csv, oversized).unwrap();
        assert!(import_passwords(&dir, &csv).unwrap_err().contains("2000"));
        assert_eq!(fs::read(&file).unwrap(), saved);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn encrypted_record_reopens_and_damaged_profile_is_preserved() {
        let dir =
            std::env::temp_dir().join(format!("cirrio-native-profile-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("sites-v1.json");
        let site = "https://login.example";
        let value = b"synthetic-only-password";
        let cipher = transform(value, site, true).unwrap();
        let sites = Sites::from([(site.to_owned(), (true, cipher))]);
        store(&file, &sites).unwrap();
        let reopened = load(&file).unwrap();
        let stored = &reopened[site].1;
        assert_eq!(transform(stored, site, false).unwrap(), value);
        assert!(transform(stored, "https://other.example", false).is_err());
        let raw = fs::read(&file).unwrap();
        assert!(!String::from_utf8_lossy(&raw).contains("synthetic-only-password"));
        assert!(!String::from_utf8_lossy(&raw).contains(site));
        assert!(origin("https://login.example/path").is_none());
        assert!(origin("http://login.example").is_none());
        fs::write(&file, b"{").unwrap();
        let mut m = Message {
            id: 0,
            op: 1,
            flags: 0,
            size: site.len() as u32,
            text: [0; 8192],
        };
        m.text[..site.len()].copy_from_slice(site.as_bytes());
        assert!(apply(&dir, &mut m).is_none());
        assert_eq!(fs::read(&file).unwrap(), b"{");
        fs::remove_file(file).unwrap();
        fs::remove_file(dir.join("profile.lock")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
