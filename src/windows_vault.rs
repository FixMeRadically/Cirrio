//! Shared Windows credential prompt and origin-bound DPAPI storage.
//! No browser API, networking, scripting or clipboard access is used here.
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::{LocalFree, HWND},
    Security::{Credentials::*, Cryptography::*},
};
use zeroize::{Zeroize, Zeroizing};
type Result<T> = std::result::Result<T, &'static str>;
const ERROR: &str = "Не удалось открыть хранилище паролей Windows";
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}
pub(crate) fn transform(input: &[u8], origin: &str, protect: bool) -> Result<Vec<u8>> {
    transform_bounded(input, origin, protect, 32768)
}

pub(crate) fn transform_bounded(
    input: &[u8],
    origin: &str,
    protect: bool,
    limit: usize,
) -> Result<Vec<u8>> {
    if input.is_empty() || input.len() > limit || input.len() > u32::MAX as usize {
        return Err(ERROR);
    }
    let blob = |bytes: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let binding = format!("Cirrio/v1/{origin}");
    let salt = blob(binding.as_bytes());
    let data = blob(input);
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if protect {
            CryptProtectData(
                &data,
                null(),
                &salt,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &data,
                null_mut(),
                &salt,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(ERROR);
        }
        let buf = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = buf.to_vec();
        buf.zeroize();
        LocalFree(out.pbData.cast());
        Ok(copy)
    }
}

// Only explicit exports picked by the user. Reject malformed or ambiguous
// records before committing anything. Do not copy CSV fields into diagnostics.
pub(crate) fn import_csv(
    raw: Vec<u8>,
    mut add: impl FnMut(String, Vec<u8>) -> Result<bool>,
) -> Result<usize> {
    const BAD: &str = "Некорректный CSV паролей";
    let raw = Zeroizing::new(raw);
    let mut chars = std::str::from_utf8(&raw)
        .map_err(|_| BAD)?
        .trim_start_matches('\u{feff}')
        .chars()
        .peekable();
    let mut next = || -> Result<Option<Zeroizing<Vec<String>>>> {
        if chars.peek().is_none() {
            return Ok(None);
        }
        let mut row = Zeroizing::new(Vec::new());
        loop {
            if row.len() >= 64 {
                return Err(BAD);
            }
            let mut field = Zeroizing::new(String::new());
            if chars.peek() == Some(&'"') {
                chars.next();
                loop {
                    match chars.next().ok_or(BAD)? {
                        '"' if chars.peek() == Some(&'"') => {
                            chars.next();
                            field.push('"');
                        }
                        '"' => break,
                        c => field.push(c),
                    }
                }
            } else {
                while !matches!(chars.peek(), None | Some(',' | '\r' | '\n')) {
                    let c = chars.next().ok_or(BAD)?;
                    if c == '"' {
                        return Err(BAD);
                    }
                    field.push(c);
                }
            }
            row.push(std::mem::take(&mut *field));
            match chars.next() {
                Some(',') => continue,
                Some('\r') => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                }
                Some('\n') | None => {}
                _ => return Err(BAD),
            }
            return Ok(Some(row));
        }
    };
    let header = next()?.ok_or(BAD)?;
    let find = |names: &[&str]| {
        let mut matches = header.iter().enumerate().filter(|(_, key)| {
            names
                .iter()
                .any(|name| key.trim().eq_ignore_ascii_case(name))
        });
        let index = matches.next().ok_or(BAD)?.0;
        if matches.next().is_some() {
            return Err(BAD);
        }
        Ok(index)
    };
    let url = find(&["url", "origin", "website"])?;
    let login = find(&["username", "user", "login"])?;
    let password = find(&["password", "pass"])?;
    let mut count = 0;
    for _ in 0..2000 {
        let Some(row) = next()? else { break };
        if row.len() != header.len() {
            continue;
        }
        let Some(site) = crate::web(&row[url]) else {
            continue;
        };
        if site.scheme() != "https"
            || !site.username().is_empty()
            || site.password().is_some()
            || !site.has_host()
        {
            continue;
        }
        let origin = site.origin().ascii_serialization();
        let user = row[login].as_str();
        let pass = row[password].as_str();
        if user.trim().is_empty() || pass.is_empty() || user.len() > 1024 || pass.len() > 16384 {
            continue;
        }
        let mut encoded = Zeroizing::new(Vec::with_capacity(6 * (user.len() + pass.len()) + 8));
        serde_json::to_writer(&mut *encoded, &[user, pass]).map_err(|_| BAD)?;
        if encoded.len() > 30000 {
            continue;
        }
        let cipher = transform(&encoded, &origin, true)?;
        // Fail before either host commits if a record cannot be reopened for this origin.
        let check = Zeroizing::new(transform(&cipher, &origin, false)?);
        if *check != *encoded {
            return Err(ERROR);
        }
        if add(origin, cipher)? {
            count += 1;
        }
    }
    if next()?.is_some() {
        return Err("В CSV больше 2000 записей. Раздели файл на части. Изменения не сохранены.");
    }
    if count == 0 {
        return Err("Новых записей HTTPS нет. Существующие пароли сохранены.");
    }
    Ok(count)
}

pub(crate) unsafe fn prompt(hwnd: HWND, origin: &str) -> Result<Option<Vec<u8>>> {
    let caption = wide("Cirrio · Сохранить пароль");
    let message = wide(&format!(
        "Только для {origin}\nВведи логин и пароль, которые хочешь сохранить на этом компьютере."
    ));
    let info = CREDUI_INFOW {
        cbSize: std::mem::size_of::<CREDUI_INFOW>() as u32,
        hwndParent: hwnd,
        pszMessageText: message.as_ptr(),
        pszCaptionText: caption.as_ptr(),
        hbmBanner: null_mut(),
    };
    let mut login = Zeroizing::new([0u16; 514]);
    let mut pass = Zeroizing::new([0u16; 257]);
    let mut save = 0;
    let code = CredUIPromptForCredentialsW(
        &info,
        wide(origin).as_ptr(),
        null(),
        0,
        login.as_mut_ptr(),
        login.len() as u32,
        pass.as_mut_ptr(),
        pass.len() as u32,
        &mut save,
        CREDUI_FLAGS_ALWAYS_SHOW_UI
            | CREDUI_FLAGS_GENERIC_CREDENTIALS
            | CREDUI_FLAGS_DO_NOT_PERSIST,
    );
    if code == 1223 {
        return Ok(None);
    }
    if code != 0 || login[0] == 0 || pass[0] == 0 {
        return Err("Не удалось сохранить логин и пароль");
    }
    let read = |buf: &[u16]| {
        String::from_utf16(&buf[..buf.iter().position(|v| *v == 0).unwrap_or(buf.len())])
            .map_err(|_| ERROR)
    };
    let username = Zeroizing::new(read(&login[..])?);
    let password = Zeroizing::new(read(&pass[..])?);
    // Avoid intermediate plaintext allocations when JSON escapes characters.
    let mut encoded = Zeroizing::new(Vec::with_capacity(
        6 * (username.len() + password.len()) + 8,
    ));
    serde_json::to_writer(&mut *encoded, &[username.as_str(), password.as_str()])
        .map_err(|_| ERROR)?;
    transform(&encoded, origin, true).map(Some)
}
