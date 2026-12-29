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
    io::{Read, Write},
    path::Path,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use zeroize::Zeroizing;
type Sites = BTreeMap<String, (bool, Vec<u8>)>;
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
    match File::open(path) {
        Ok(f) => {
            let mut bytes = Vec::new();
            f.take(4_194_305).read_to_end(&mut bytes).ok()?;
            if bytes.len() > 4_194_304 {
                return None;
            }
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
    let tmp = path.with_extension(format!("{}.part", std::process::id()));
    let mut f = File::create_new(&tmp).ok()?;
    let result = f.write_all(&bytes).and_then(|_| f.sync_all());
    drop(f);
    if result.and_then(|_| fs::rename(&tmp, path)).is_err() {
        let _ = fs::remove_file(tmp);
        return None;
    }
    Some(())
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
        assert!(!fs::read_to_string(&file)
            .unwrap()
            .contains("synthetic-only-password"));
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
