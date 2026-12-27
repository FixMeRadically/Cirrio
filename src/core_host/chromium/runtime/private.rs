//! Both the launcher and the worker keep a handle open on the same marker.
//! Recovery requires an exclusive handle. PID reuse alone never grants ownership.
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

const MARKER: &str = "cirrio-private-v1";
fn plain_dir(path: &Path) -> bool {
    fs::symlink_metadata(path)
        .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
}
fn identity(path: &Path) -> io::Result<String> {
    let name = path
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or(io::ErrorKind::InvalidInput)?;
    let id = name
        .strip_prefix("Private-")
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|id| *id != 0)
        .ok_or(io::ErrorKind::InvalidInput)?;
    if name != format!("Private-{id}") || !plain_dir(path) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(format!("Cirrio private session v1 {id}"))
}
pub(super) fn create(path: &Path) -> io::Result<File> {
    fs::create_dir(path)?;
    let text = identity(path)?;
    let mut lease = File::options()
        .create_new(true)
        .write(true)
        .share_mode(FILE_SHARE_READ)
        .open(path.join(MARKER))?;
    lease.write_all(text.as_bytes())?;
    lease.sync_all()?;
    Ok(lease)
}
fn open(path: &Path, exclusive: bool) -> io::Result<File> {
    let text = identity(path)?;
    let mut f = File::options()
        .read(true)
        .share_mode(if exclusive {
            0
        } else {
            FILE_SHARE_READ | FILE_SHARE_WRITE
        })
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path.join(MARKER))?;
    let m = f.metadata()?;
    if !m.is_file()
        || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || m.len() != text.len() as u64
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; text.len()];
    f.read_exact(&mut bytes)?;
    if bytes != text.as_bytes() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(f)
}
pub(super) fn worker(profile: &Path) -> io::Result<File> {
    let dir = profile.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let lease = open(dir, false)?;
    fs::create_dir(profile)?;
    Ok(lease)
}
pub(super) fn clean(path: &Path) -> io::Result<()> {
    let lease = open(path, true)?;
    let session = path.join("Session");
    if session.try_exists()? {
        if !plain_dir(&session) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        fs::remove_dir_all(&session)?;
    }
    drop(lease);
    fs::remove_file(path.join(MARKER))?;
    // Never recursively delete the parent or unexpected siblings.
    fs::remove_dir(path)
}
pub(super) fn sweep(base: &Path) {
    if !plain_dir(base) {
        return;
    }
    if let Ok(entries) = fs::read_dir(base) {
        for e in entries.flatten() {
            if e.file_name().to_string_lossy().starts_with("Private-") {
                let _ = clean(&e.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_reap_unlocked_marked_sessions() {
        let base = std::env::temp_dir().join(format!(
            "cirrio-recovery-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&base).unwrap();
        let dir = base.join("Private-101");
        let launcher = create(&dir).unwrap();
        sweep(&base);
        let session = dir.join("Session");
        let child = worker(&session).unwrap();
        let file = session.join("fixture");
        fs::write(&file, b"local-only").unwrap();
        drop(launcher);
        sweep(&base);
        assert!(file.exists());
        drop(child);
        for name in ["Private-102", "Private-0103", "CoreProfile"] {
            let other = base.join(name);
            fs::create_dir_all(other.join("Session")).unwrap();
            fs::write(other.join(MARKER), b"invalid").unwrap();
        }
        let extra = dir.join("unrelated");
        fs::write(&extra, b"preserve").unwrap();
        sweep(&base);
        assert!(!session.exists() && extra.exists());
        for name in ["Private-102", "Private-0103", "CoreProfile"] {
            assert!(base.join(name).join("Session").exists());
        }
        fs::remove_dir_all(base).unwrap();
    }
}
