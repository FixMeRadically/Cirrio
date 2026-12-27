use std::{
    collections::HashSet,
    io::Read,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock, RwLock,
    },
    time::Duration,
};
use url::Url;
const SOURCE:&str="https://raw.githubusercontent.com/hagezi/dns-blocklists/main/wildcard/tif.medium-onlydomains.txt";
const MAX: u64 = 12 * 1024 * 1024;
static FEED: OnceLock<RwLock<HashSet<Box<str>>>> = OnceLock::new();
static BUSY: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);
fn parse(text: &str) -> Option<HashSet<Box<str>>> {
    if text.len() > MAX as usize || !text.starts_with("# Title: HaGeZi") {
        return None;
    }
    let list: HashSet<Box<str>> = text
        .lines()
        .map(str::trim)
        .filter(|s| {
            s.len() <= 253
                && s.contains('.')
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')
        })
        .map(|s| s.to_ascii_lowercase().into_boxed_str())
        .collect();
    (list.len() >= 10000).then_some(list)
}
fn matches(host: &str, set: &HashSet<Box<str>>) -> bool {
    let mut name = host.trim_end_matches('.');
    loop {
        if set.contains(name) {
            return true;
        }
        if let Some((_, tail)) = name.split_once('.') {
            name = tail
        } else {
            return false;
        }
    }
}
pub fn persistable(url: &Url) -> bool {
    fn sensitive(k: &str) -> bool {
        let k = k.to_ascii_lowercase();
        matches!(
            k.as_str(),
            "password"
                | "passwd"
                | "pwd"
                | "code"
                | "key"
                | "api_key"
                | "apikey"
                | "authorization"
                | "session"
                | "sessionid"
                | "sig"
                | "signature"
                | "x-amz-signature"
                | "x-goog-signature"
                | "client_secret"
                | "auth"
                | "access_key"
                | "api-key"
                | "oauth_code"
                | "reset_code"
                | "otp"
                | "passcode"
                | "samlrequest"
                | "x-amz-credential"
                | "x-goog-credential"
                | "secret"
                | "samlresponse"
                | "assertion"
                | "oauth_verifier"
        ) || k.contains("token")
    }
    !url.query_pairs().any(|(k, _)| sensitive(&k))
        && !url.fragment().is_some_and(|s| {
            let query = s.split_once('?').map_or(s, |(_, query)| query);
            url::form_urlencoded::parse(s.as_bytes())
                .chain(url::form_urlencoded::parse(query.as_bytes()))
                .any(|(k, _)| sensitive(k.trim_start_matches('?')))
        })
}
pub fn blocked(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    FEED.get()
        .and_then(|f| f.read().ok())
        .is_some_and(|s| matches(host, &s))
}
fn location() -> Option<std::path::PathBuf> {
    Some(
        super::local_app_data()
            .ok()?
            .join("Cirrio/CoreProfile/threats.txt"),
    )
}
fn update(path: &Path) -> Option<HashSet<Box<str>>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(40)))
        .build()
        .into();
    let response = agent.get(SOURCE).call().ok()?;
    if response.status() != 200 {
        return None;
    }
    let mut text = String::new();
    response
        .into_body()
        .into_reader()
        .take(MAX + 1)
        .read_to_string(&mut text)
        .ok()?;
    let list = parse(&text)?;
    let temp = path.with_extension("part");
    std::fs::write(&temp, &text).ok()?;
    std::fs::rename(temp, path).ok()?;
    Some(list)
}
pub fn initialize() {
    let Some(path) = location() else { return };
    let meta = std::fs::metadata(&path).ok();
    let mut valid = false;
    if meta.as_ref().is_some_and(|m| m.len() <= MAX) {
        if let Some(list) = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| parse(&text))
        {
            valid = true;
            let _ = FEED.set(RwLock::new(list));
        }
    }
    if !valid
        || meta
            .and_then(|m| m.modified().ok()?.elapsed().ok())
            .is_none_or(|age| age.as_secs() > 28800)
    {
        refresh()
    }
}
pub fn refresh() {
    if super::private_window() || BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(|| {
        let list = location().and_then(|path| update(&path));
        FAILED.store(list.is_none(), Ordering::Release);
        if let Some(list) = list {
            if let Ok(mut old) = FEED.get_or_init(Default::default).write() {
                *old = list;
            }
        }
        BUSY.store(false, Ordering::Release);
    });
}
pub fn status() -> String {
    let n = FEED
        .get()
        .and_then(|f| f.read().ok())
        .map_or(0, |s| s.len());
    let state = if BUSY.load(Ordering::Acquire) {
        "Обновление…"
    } else if FAILED.load(Ordering::Acquire) {
        "Обновить список не удалось"
    } else if n == 0 {
        "Список недоступен"
    } else {
        "Проверка включена"
    };
    format!("{state} · доменов в базе {n}")
}
#[cfg(test)]
mod tests {
    #[test]
    fn exclude_secrets() {
        for value in [
            "https://example.org/?access_token=test",
            "https://example.org/#id_token=abc",
            "https://example.org/?CODE=123",
            "https://example.org/#/signin?otp=123",
            "https://example.org/?api-key=test",
            "https://example.org/#/signin?code=123",
            "https://example.org/?client%5Fsecret=example",
            "https://example.org/?X-Goog-Signature=example",
        ] {
            assert!(!super::persistable(&url::Url::parse(value).unwrap()))
        }
        assert!(super::persistable(
            &url::Url::parse("https://example.org/?s=test").unwrap()
        ));
    }
    #[test]
    fn domain_boundaries() {
        let set = std::collections::HashSet::from([Box::<str>::from("test.invalid")]);
        assert!(super::matches("x.test.invalid.", &set));
        assert!(!super::matches("nottest.invalid", &set));
        assert!(!super::matches("test.invalid.example.org", &set));
    }
}
