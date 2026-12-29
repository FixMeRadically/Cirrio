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
