#![cfg(windows)]

use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

const MAGIC: &[u8] = b"CIRRIO_NATIVE_PAYLOAD_V1\0";

fn main() {
    let code = match run() {
        Ok(code) => code,
        Err(error) => {
            let _ = writeln!(io::stderr(), "Cirrio installer: {error}");
            1
        }
    };
    std::process::exit(code);
}

fn run() -> io::Result<i32> {
    let executable = env::current_exe()?;
    if executable
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case("RemovePreview.exe"))
    {
        uninstall(executable.parent().unwrap_or(Path::new(".")))?;
        return Ok(0);
    }

    let target = install_directory()?;
    if target.exists() && fs::read_dir(&target)?.next().is_some() {
        return Ok(2);
    }
    fs::create_dir_all(&target)?;

    let mut bytes = Vec::new();
    File::open(&executable)?.read_to_end(&mut bytes)?;
    let marker = bytes
        .windows(MAGIC.len())
        .rposition(|window| window == MAGIC)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "payload marker missing"))?;
    let mut cursor = marker + MAGIC.len();
    let count = read_u32(&bytes, &mut cursor)?;
    if count > 64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid payload count",
        ));
    }
    for _ in 0..count {
        let name_len = read_u32(&bytes, &mut cursor)? as usize;
        let name_end = cursor
            .checked_add(name_len)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid filename"))?;
        if name_len == 0 || name_end > bytes.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid filename",
            ));
        }
        let name = std::str::from_utf8(&bytes[cursor..name_end])
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "filename is not UTF-8"))?;
        let path = Path::new(name);
        if path.components().count() != 1 || path.file_name().and_then(|v| v.to_str()) != Some(name)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unsafe payload path",
            ));
        }
        cursor = name_end;
        let length = read_u64(&bytes, &mut cursor)? as usize;
        let end = cursor
            .checked_add(length)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "payload is too large"))?;
        if end > bytes.len() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("truncated payload for {name}: {end} > {marker}"),
            ));
        }
        let destination = target.join(name);
        let mut output = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination)?;
        output.write_all(&bytes[cursor..end])?;
        output.flush()?;
        cursor = end;
    }
    if cursor != bytes.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "payload has trailing data",
        ));
    }
    fs::copy(&executable, target.join("RemovePreview.exe"))?;
    Ok(0)
}

fn install_directory() -> io::Result<PathBuf> {
    let arguments: Vec<String> = env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    for (index, text) in arguments.iter().enumerate() {
        if text.len() >= 3 && text[..3].eq_ignore_ascii_case("/d=") {
            // PowerShell's string ArgumentList can split an unquoted path at
            // spaces. Rejoin following non-switch fragments for NSIS parity.
            let mut value = text[3..].trim_matches('"').to_owned();
            for fragment in arguments.iter().skip(index + 1) {
                if fragment.starts_with('/') || fragment.starts_with('-') {
                    break;
                }
                value.push(' ');
                value.push_str(fragment.trim_matches('"'));
            }
            if value.is_empty() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "empty /D"));
            }
            return Ok(PathBuf::from(value));
        }
    }
    Ok(env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Programs")
        .join("CirrioNativePreview"))
}

fn read_u32(bytes: &[u8], cursor: &mut usize) -> io::Result<u32> {
    let end = cursor.saturating_add(4);
    if end > bytes.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "truncated integer",
        ));
    }
    let value = u32::from_le_bytes(bytes[*cursor..end].try_into().unwrap());
    *cursor = end;
    Ok(value)
}

fn read_u64(bytes: &[u8], cursor: &mut usize) -> io::Result<u64> {
    let end = cursor.saturating_add(8);
    if end > bytes.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "truncated integer",
        ));
    }
    let value = u64::from_le_bytes(bytes[*cursor..end].try_into().unwrap());
    *cursor = end;
    Ok(value)
}

fn uninstall(directory: &Path) -> io::Result<()> {
    // Windows may briefly keep Chromium DLLs open. A tiny helper retries the
    // payload removal while this process holds only RemovePreview.exe. The
    // completion marker lets the caller delete that final file without a race.
    let token = format!("cirrio-native-remove-{}", std::process::id());
    let script = env::temp_dir().join(format!("{token}.cmd"));
    let done = env::temp_dir().join(format!("{token}.done"));
    let target = directory.to_string_lossy().replace('"', "\"\"");
    let done_path = done.to_string_lossy().replace('"', "\"\"");
    let body = format!(
        "@echo off\r\nfor /L %%N in (1,1,80) do (\r\n  for /f \"delims=\" %%F in ('dir /b /a-d \"{target}\" 2^>nul') do if /I not \"%%F\"==\"RemovePreview.exe\" del /f /q \"{target}\\%%F\" >nul 2>&1\r\n  dir /b /a-d \"{target}\" 2^>nul | findstr /v /i /x \"RemovePreview.exe\" >nul\r\n  if errorlevel 1 (echo done>\"{done_path}\" & exit /b)\r\n  ping -n 2 127.0.0.1 >nul\r\n)\r\n",
    );
    fs::write(&script, body.as_bytes())?;
    Command::new("cmd.exe")
        .args(["/d", "/c", script.to_string_lossy().as_ref()])
        .spawn()?;
    for _ in 0..100 {
        if done.exists() {
            let _ = fs::remove_file(&done);
            let _ = fs::remove_file(&script);
            return Ok(());
        }
        thread::sleep(Duration::from_millis(100));
    }
    let _ = fs::remove_file(&script);
    Err(io::Error::new(
        io::ErrorKind::TimedOut,
        "could not remove payload",
    ))
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Windows-only installer");
}
