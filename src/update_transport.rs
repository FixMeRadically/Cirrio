use aws_lc_rs::{digest, signature};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use std::{io::Read, time::Duration};
pub(super) const REPO: &str = "FixMeRadically/Cirrio";
pub(super) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(super) fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.');
    let mut v = [0; 3];
    for n in &mut v {
        let p = parts.next()?;
        *n = p.parse().ok()?;
        if n.to_string() != p {
            return None;
        }
    }
    parts.next().is_none().then_some(v)
}

pub(super) fn verify_signed_digest(tag: &str, m: &Value) -> Result<String> {
    let hash = m["digest"].as_str().ok_or("Нет SHA-256")?;
    if m["version"] != tag
        || version(tag).is_none()
        || hash.len() != 64
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("Версия или SHA-256 не совпадает с релизом".into());
    }
    verify_signature(&format!("{tag}:{hash}"), &m["signature"])?;
    Ok(hash.to_owned())
}

pub(super) fn verify_signature(payload: &str, signature: &Value) -> Result<()> {
    let der = STANDARD.decode(
        include_str!("../public.pem")
            .lines()
            .nth(1)
            .ok_or("Нет ключа")?,
    )?;
    let key = signature::UnparsedPublicKey::new(
        &signature::ED25519,
        der.get(12..).ok_or("Неверный ключ")?,
    );
    let sig = STANDARD.decode(signature.as_str().ok_or("Нет подписи")?)?;
    key.verify(payload.as_bytes(), &sig)
        .map_err(|_| "Неверная подпись Cirrio")?;
    Ok(())
}

pub(super) fn fetch(url: &str, seconds: u64) -> Result<impl Read> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(seconds)))
        .user_agent(concat!("CirrioUpdate/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let response = match agent.get(url).call() {
        Err(ureq::Error::Io(_)) => {
            std::thread::sleep(Duration::from_millis(800));
            agent.get(url).call()?
        }
        other => other?,
    };
    if response.status() != 200 {
        return Err("Сервер не вернул файл целиком".into());
    }
    Ok(response.into_body().into_reader())
}

pub(super) fn metadata(url: &str, limit: u64) -> Result<Value> {
    let mut buf = Vec::new();
    fetch(url, 30)?.take(limit + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > limit {
        return Err("Слишком большой ответ сервера".into());
    }
    Ok(serde_json::from_slice(&buf)?)
}

pub(super) fn verify_file(mut file: impl Read, expected: &str) -> Result<()> {
    if file_hash(&mut file)? != expected {
        return Err("Файл повреждён. Установка отменена".into());
    }
    Ok(())
}
pub(super) fn file_hash(mut file: impl Read) -> Result<String> {
    let mut ctx = digest::Context::new(&digest::SHA256);
    let mut bytes = [0u8; 65536];
    loop {
        let n = file.read(&mut bytes)?;
        if n == 0 {
            break;
        }
        ctx.update(&bytes[..n]);
    }
    let actual: String = ctx
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(actual)
}
