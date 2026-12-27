use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use cef::{ImplBrowser, ImplBrowserHost, ImplFrame, ImplListValue, ImplProcessMessage, ProcessId};
use std::{
    collections::BTreeMap,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{Credentials::*, Cryptography::*},
};
use zeroize::{Zeroize, Zeroizing};
type Result<T> = std::result::Result<T, &'static str>;
const ERROR: &str = "Не удалось открыть хранилище паролей Windows";
fn transform(input: &[u8], origin: &str, protect: bool) -> Result<Vec<u8>> {
    if input.is_empty() || input.len() > 32768 {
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
fn entries(root: &Path) -> Result<BTreeMap<String, String>> {
    match profile::read_limited(&root.join("vault.json"), 64 * 1024 * 1024) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| ERROR),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(_) => Err(ERROR),
    }
}
// A modal prompt pumps the Windows message loop. Don't restore deleted
// credentials or release a value that was replaced while it was open.
fn refreshed(
    root: &Path,
    origin: &str,
    previous: Option<&String>,
) -> Result<BTreeMap<String, String>> {
    let current = entries(root)?;
    if current.get(origin) != previous {
        return Err("Запись изменилась. Повтори действие.");
    }
    Ok(current)
}
pub(super) fn origins(root: &Path) -> Vec<String> {
    entries(root).unwrap_or_default().into_keys().collect()
}
pub(super) fn forget_all(root: &Path) -> Result<()> {
    profile::save(&root.join("vault.json"), &json!({})).map_err(|_| ERROR)
}

pub(super) fn forget(root: &Path, origin: &str) -> Result<()> {
    let mut all = entries(root)?;
    all.remove(origin);
    profile::save(&root.join("vault.json"), &json!(all)).map_err(|_| ERROR)
}
unsafe fn prompt(hwnd: HWND, origin: &str) -> Result<Option<Vec<u8>>> {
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
// No CoreState borrow survives a modal dialog, which pumps Win32 messages.
pub(super) unsafe fn command(hwnd: HWND, id: usize) -> Result<()> {
    let state = || {
        (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const CoreState)
            .as_ref()
            .filter(|s| !s.closing)
            .ok_or("Окно закрыто")
    };
    if private_window() && id != ID_CLEAR_SITE {
        return Err("Пароли недоступны в приватном окне");
    }
    let tab = state()?.controller.active();
    let site = || {
        state()?
            .controller
            .engine_ref()
            .current_site(tab)
            .ok_or("Открой сайт и дождись загрузки")
    };
    let (origin, initial_url) = {
        let (origin, frame) = site()?;
        (origin, cef::CefString::from(&frame.url()).to_string())
    };
    let root = state()?.profile.root.clone();
    let confirm = |question: &str| {
        MessageBoxW(
            hwnd,
            wide(&format!("{origin}\n\n{question}")).as_ptr(),
            wide("Cirrio").as_ptr(),
            MB_ICONQUESTION | MB_YESNO | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        ) == IDYES
    };
    if id == ID_CLEAR_SITE {
        if confirm("Удалить cookie, локальное хранилище, базы и кеш приложения этого сайта? Возможен выход из аккаунта.")
        {
            state()?
                .controller
                .engine_ref()
                .clear_site(tab,&origin)
                .map_err(|_| "Не удалось очистить данные сайта")?
        }
        return Ok(());
    }
    if !origin.starts_with("https://") {
        return Err("Пароли доступны только на HTTPS-сайтах");
    }
    let all = entries(&root)?;
    if id == ID_SAVE_LOGIN {
        if all.contains_key(&origin) && !confirm("Заменить сохранённую пару логина и пароля?")
        {
            return Ok(());
        }
        if let Some(cipher) = prompt(hwnd, &origin)? {
            let (now, frame) = site()?;
            if now != origin || cef::CefString::from(&frame.url()).to_string() != initial_url {
                return Err("Адрес изменился");
            }
            let mut all = refreshed(&root, &origin, all.get(&origin))?;
            all.insert(origin, STANDARD.encode(cipher));
            profile::save(&root.join("vault.json"), &json!(all)).map_err(|_| ERROR)?;
            if let Some(s) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CoreState).as_mut() {
                s.profile.revision += 1;
            }
            MessageBoxW(
                hwnd,
                wide("Логин и пароль сохранены").as_ptr(),
                wide("Cirrio").as_ptr(),
                MB_OK,
            );
        }
        return Ok(());
    }
    let ciphertext = all
        .get(&origin)
        .ok_or("Для этого сайта ещё нет сохранённого пароля")?;
    if !confirm("Передать сохранённые логин и пароль форме входа на этой странице?")
    {
        return Ok(());
    }
    let (now, frame) = site()?;
    if origin != now || cef::CefString::from(&frame.url()).to_string() != initial_url {
        return Err("Адрес изменился");
    }
    if GetForegroundWindow() != hwnd {
        return Err("Вернись в окно Cirrio и повтори заполнение");
    }
    refreshed(&root, &origin, Some(ciphertext))?;
    // The Windows confirmation takes focus from the document. Restore it
    // before IPC, retaining the renderer's independent focus check.
    frame
        .browser()
        .and_then(|b| b.host())
        .ok_or(ERROR)?
        .set_focus(1);
    if ciphertext.len() > 43692 {
        return Err(ERROR);
    }
    let data = Zeroizing::new(transform(
        &STANDARD.decode(ciphertext).map_err(|_| ERROR)?,
        &origin,
        false,
    )?);
    // Do not embed credentials in executable source or put them on the clipboard.
    let pair = Zeroizing::new(serde_json::from_slice::<[String; 2]>(&data).map_err(|_| ERROR)?);
    drop(data);
    let mut msg = cef::process_message_create(Some(&"Cirrio.Fill".into())).ok_or(ERROR)?;
    let args = msg.argument_list().ok_or(ERROR)?;
    for (i, field) in [
        origin.as_str(),
        pair[0].as_str(),
        pair[1].as_str(),
        initial_url.as_str(),
    ]
    .into_iter()
    .enumerate()
    {
        if args.set_string(i, Some(&field.into())) == 0 {
            return Err(ERROR);
        }
    }
    drop(pair);
    frame.send_process_message(ProcessId::RENDERER, Some(&mut msg));
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn modal_edits_preserve_unrelated_changes_and_refuse_stale_entries() {
        use super::*;
        let dir = env::temp_dir().join(format!("cirrio-modal-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("vault.json");
        let site = "https://login.test";
        let old = "old".to_owned();
        profile::save(&path, &json!({site:"old","https://other.test":"new"})).unwrap();
        assert_eq!(refreshed(&dir, site, Some(&old)).unwrap().len(), 2);
        assert!(refreshed(&dir, site, None).is_err());
        profile::save(&path, &json!({site:"replacement"})).unwrap();
        assert!(refreshed(&dir, site, Some(&old)).is_err());
        forget_all(&dir).unwrap();
        assert!(refreshed(&dir, site, Some(&old)).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn two_saved_logins_survive_reopening_and_individual_removal() {
        use super::*;
        let root = env::temp_dir().join(format!(
            "cirrio-test-vault-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let file = root.join("vault.json");
        let cases = [
            (
                "https://login-a.test",
                ["a@cirrio.test", "Fixture-Only-a-42!"],
            ),
            (
                "https://login-b.test",
                ["b@cirrio.test", "Fixture-Only-b-42!"],
            ),
        ];
        for (site, pair) in cases {
            let mut records = entries(&root).unwrap();
            let cipher = transform(&serde_json::to_vec(&pair).unwrap(), site, true).unwrap();
            records.insert(site.to_string(), STANDARD.encode(cipher));
            profile::save(&file, &json!(records)).unwrap();
        }
        let disk = fs::read_to_string(&file).unwrap();
        for (site, pair) in cases {
            assert!(!disk.contains(pair[0]) && !disk.contains(pair[1]));
            let record = STANDARD.decode(&entries(&root).unwrap()[site]).unwrap();
            let plain = transform(&record, site, false).unwrap();
            assert!(serde_json::from_slice::<[String; 2]>(&plain).unwrap() == pair);
            assert!(transform(&record, &format!("{site}:8443"), false).is_err());
            let mut damaged = record;
            *damaged.last_mut().unwrap() ^= 1;
            assert!(transform(&damaged, site, false).is_err());
            forget(&root, site).unwrap();
            assert!(!origins(&root).iter().any(|key| key == site));
        }
        assert!(entries(&root).unwrap().is_empty());
        fs::remove_file(file).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn vault_is_origin_bound() {
        let plain = b"synthetic test pair";
        let cipher = super::transform(plain, "https://a.example", true).unwrap();
        assert_ne!(cipher, plain);
        assert_eq!(
            super::transform(&cipher, "https://a.example", false).unwrap(),
            plain
        );
        assert!(super::transform(&cipher, "https://b.example", false).is_err());
    }
}
