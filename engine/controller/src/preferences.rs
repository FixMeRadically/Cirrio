//! Preview stores its own JSON behind DPAPI. Portable exports retain Core's
//! explicit allowlist and format. The Chromium storage partition is separate.
pub(super) use crate::plain_preferences::*;
use crate::{plain_preferences as plain, windows_vault::transform_bounded};
use serde_json::Value;
use std::{
    fs,
    io::{self, Write},
    os::windows::fs::MetadataExt,
    path::Path,
};
use zeroize::Zeroizing;

const HEADER: &[u8] = b"CirrioPreview\0DPAPI\x01";
const MARKER: &str = "sealed-v1";
const MAX: usize = 64 * 1024 * 1024;
const EXTRA: usize = 64 * 1024;
const STORES: &[(&str, bool)] = &[
    ("favorites.json", false),
    ("history.json", false),
    ("downloads.json", false),
    ("tabs.json", true),
    ("settings.json", true),
    ("layout-v1.json", true),
    ("sites-v1.json", true),
];

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}
fn regular(path: &Path) -> io::Result<()> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_file() || m.file_attributes() & 0x400 != 0 {
        return Err(invalid());
    }
    Ok(())
}
fn scope(path: &Path) -> io::Result<String> {
    let name = path
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or_else(invalid)?;
    Ok(format!("NativeProfile/v1/{name}"))
}
fn protected_root(path: &Path) -> io::Result<&Path> {
    let parent = path.parent().ok_or_else(invalid)?;
    if parent.ends_with("restore.preparing") {
        parent.parent().ok_or_else(invalid)
    } else {
        Ok(parent)
    }
}
fn decode(path: &Path, data: &[u8], limit: u64) -> io::Result<Vec<u8>> {
    let blob = data.strip_prefix(HEADER).ok_or_else(invalid)?;
    let bytes =
        transform_bounded(blob, &scope(path)?, false, MAX + EXTRA).map_err(|_| invalid())?;
    if bytes.len() as u64 > limit {
        return Err(invalid());
    }
    Ok(bytes)
}
pub(super) fn read_limited(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    regular(path)?;
    let raw = plain::read_limited(path, limit.saturating_add(EXTRA as u64))?;
    if raw.starts_with(HEADER) {
        return decode(path, &raw, limit);
    }
    if raw.len() as u64 > limit
        || (STORES.iter().any(|(name, _)| path.ends_with(name))
            && protected_root(path)?.join(MARKER).try_exists()?)
    {
        return Err(invalid());
    }
    Ok(raw)
}
pub(super) fn write_sealed(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let blob = transform_bounded(bytes, &scope(path)?, true, MAX).map_err(|_| invalid())?;
    if blob.len() + HEADER.len() > bytes.len() + EXTRA {
        return Err(invalid());
    }
    let tmp = path.with_extension(format!("sealed.{}.part", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| {
        file.write_all(HEADER)?;
        file.write_all(&blob)?;
        file.sync_all()?;
        drop(file);
        // Verify the exact bytes that reached disk before replacing live data.
        let staged = plain::read_limited(&tmp, (bytes.len() + EXTRA) as u64)?;
        if staged.strip_prefix(HEADER) != Some(blob.as_slice()) {
            return Err(invalid());
        }
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}
pub(super) fn save(path: &Path, data: &Value) -> io::Result<()> {
    if !STORES.iter().any(|(name, _)| path.ends_with(name)) {
        return plain::save(path, data);
    }
    write_sealed(path, &Zeroizing::new(serde_json::to_vec(data)?))
}

// Called under the layout lock, after restore journal recovery. A stopped
// migration may contain both formats. Only commit the marker after readback.
pub(super) fn migrate(root: &Path) -> io::Result<()> {
    let marker = root.join(MARKER);
    let complete = marker.try_exists()?;
    if complete {
        regular(&marker)?;
        if decode(&marker, &plain::read_limited(&marker, EXTRA as u64)?, 2)? != b"v1" {
            return Err(invalid());
        }
    }
    for &(name, object) in STORES {
        let path = root.join(name);
        if !path.try_exists()? {
            continue;
        }
        regular(&path)?;
        let raw = Zeroizing::new(plain::read_limited(&path, (MAX + EXTRA) as u64)?);
        let sealed = raw.starts_with(HEADER);
        let clear = if sealed {
            Zeroizing::new(decode(&path, &raw, MAX as u64)?)
        } else if !complete && raw.len() <= MAX {
            raw
        } else {
            return Err(invalid());
        };
        let parsed: Value = serde_json::from_slice(&clear)?;
        if !(if object {
            parsed.is_object()
        } else {
            parsed.is_array()
        }) {
            return Err(invalid());
        }
        if !sealed {
            write_sealed(&path, &clear)?;
            if Zeroizing::new(read_limited(&path, MAX as u64)?) != clear {
                return Err(invalid());
            }
        }
    }
    if !complete {
        write_sealed(&marker, b"v1")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_migration_is_resumable_and_tampering_is_rejected() {
        let root = std::env::temp_dir().join(format!("cirrio-seal-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let history = root.join("history.json");
        let tabs = root.join("tabs.json");
        let data = br#"["private-marker"]"#;
        fs::write(&history, data).unwrap();
        fs::write(&tabs, b"{").unwrap();
        assert!(migrate(&root).is_err());
        assert!(!root.join(MARKER).exists());
        assert_eq!(fs::read(&tabs).unwrap(), b"{");
        fs::write(&tabs, b"{}").unwrap();
        migrate(&root).unwrap();
        migrate(&root).unwrap();
        assert_eq!(read_limited(&history, 64).unwrap(), data);
        assert!(read_limited(&history, 4).is_err());
        let mut cipher = fs::read(&history).unwrap();
        assert!(!String::from_utf8_lossy(&cipher).contains("private-marker"));
        fs::write(&tabs, &cipher).unwrap();
        assert!(read_limited(&tabs, 64).is_err());
        *cipher.last_mut().unwrap() ^= 1;
        fs::write(&history, &cipher).unwrap();
        assert!(migrate(&root).is_err());
        assert_eq!(fs::read(&history).unwrap(), cipher);
        fs::write(&history, data).unwrap();
        assert!(read_limited(&history, 64).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}
