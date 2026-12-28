use std::{
    collections::HashSet,
    io::{Read, Write},
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        OnceLock, RwLock,
    },
    time::{Duration, Instant},
};
use url::Url;
const SOURCE:&str="https://raw.githubusercontent.com/hagezi/dns-blocklists/main/wildcard/tif.medium-onlydomains.txt";
const MAX: u64 = 12 * 1024 * 1024;
const INTERVAL: u64 = 8 * 3600;
const RETRY: u64 = 15 * 60;
#[derive(Default)]
struct Database {
    version: [u32; 4],
    domains: HashSet<Box<str>>,
}
static FEED: OnceLock<RwLock<Database>> = OnceLock::new();
static DEADLINE: AtomicU64 = AtomicU64::new(u64::MAX);
static BUSY: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);
fn parse(text: &str) -> Option<Database> {
    if text.len() > MAX as usize
        || !text.starts_with("# Title: HaGeZi's Threat Intelligence Feeds - medium")
    {
        return None;
    }
    let field = |key: &str| text.lines().take(24).find_map(|s| s.strip_prefix(key));
    let count = field("# Number of entries: ")?.parse::<usize>().ok()?;
    let raw = field("# Version: ")?;
    if !(10000..=500000).contains(&count) || raw.len() > 32 {
        return None;
    }
    let version: [u32; 4] = raw
        .split('.')
        .map(str::parse)
        .collect::<Result<Vec<_>, _>>()
        .ok()?
        .try_into()
        .ok()?;
    let mut domains = HashSet::with_capacity(count);
    for domain in text
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    {
        if domain.len() > 253
            || !domain.contains('.')
            || domains.len() >= count
            || !domain.split('.').all(|label| {
                (1..=63).contains(&label.len())
                    && !label.starts_with('-')
                    && !label.ends_with('-')
                    && label
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            })
            || !domains.insert(domain.to_ascii_lowercase().into_boxed_str())
        {
            return None;
        }
    }
    (domains.len() == count).then_some(Database { version, domains })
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
        .is_some_and(|s| matches(host, &s.domains))
}
fn location() -> Option<std::path::PathBuf> {
    Some(
        super::local_app_data()
            .ok()?
            .join("Cirrio/CoreProfile/threats.txt"),
    )
}
fn update(path: &Path) -> Option<Database> {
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
    if let Some(lock) = FEED.get() {
        let current = lock.read().ok()?;
        if !acceptable(&current, &list) {
            return None;
        }
    }
    replace(path, text.as_bytes()).ok()?;
    Some(list)
}
fn acceptable(old: &Database, next: &Database) -> bool {
    next.version > old.version || (next.version == old.version && next.domains == old.domains)
}
fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temp = path.with_extension(format!("{}.{}.part", std::process::id(), now()));
    let mut file = std::fs::File::create_new(&temp)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(temp);
    }
    result
}
fn now() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs()
}
fn delay(cache_age: Option<Duration>) -> u64 {
    INTERVAL.saturating_sub(cache_age.map_or(INTERVAL, |age| age.as_secs()))
}
pub fn poll() {
    if now() >= DEADLINE.load(Ordering::Acquire) {
        refresh()
    }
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
    if !super::private_window() {
        let age = meta
            .filter(|_| valid)
            .and_then(|m| m.modified().ok()?.elapsed().ok());
        DEADLINE.store(now() + delay(age), Ordering::Release);
        poll()
    }
}
pub fn refresh() {
    if super::private_window() || BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    DEADLINE.store(u64::MAX, Ordering::Release);
    if std::thread::Builder::new()
        .name("cirrio-domains".into())
        .spawn(|| {
            let list = location().and_then(|path| update(&path));
            let mut ok = false;
            if let Some(list) = list {
                if let Ok(mut old) = FEED.get_or_init(Default::default).write() {
                    let previous = std::mem::replace(&mut *old, list);
                    drop(old);
                    drop(previous);
                    ok = true;
                }
            }
            finish(ok)
        })
        .is_err()
    {
        finish(false);
    }
}
fn finish(ok: bool) {
    FAILED.store(!ok, Ordering::Release);
    DEADLINE.store(now() + if ok { INTERVAL } else { RETRY }, Ordering::Release);
    BUSY.store(false, Ordering::Release);
}
pub fn status() -> String {
    let n = FEED
        .get()
        .and_then(|f| f.read().ok())
        .map_or(0, |s| s.domains.len());
    let state = if BUSY.load(Ordering::Acquire) {
        "Обновление…"
    } else if FAILED.load(Ordering::Acquire) && n > 0 {
        "Работает сохранённая база. Повтор через 15 мин"
    } else if FAILED.load(Ordering::Acquire) {
        "База недоступна. Повтор через 15 мин"
    } else if n == 0 {
        "Список недоступен"
    } else {
        "Проверка включена"
    };
    format!("{state} · доменов в базе {n}")
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_schedule_and_feed_integrity() {
        assert_eq!(delay(None), 0);
        assert_eq!(delay(Some(Duration::ZERO)), INTERVAL);
        assert_eq!(delay(Some(Duration::from_secs(INTERVAL - 1))), 1);
        assert_eq!(delay(Some(Duration::from_secs(INTERVAL + 1))), 0);
        let mut text = String::from("# Title: HaGeZi's Threat Intelligence Feeds - medium version\n# Number of entries: 10000\n# Version: 2026.1228.0746.12\n");
        for n in 0..10000 {
            text.push_str(&format!("host{n}.invalid\n"));
        }
        let old = parse(&text).unwrap();
        assert!(parse(text.trim_end_matches("host9999.invalid\n")).is_none());
        assert!(parse(&text.replace("host5.invalid", "host6.invalid")).is_none());
        assert!(parse(&text.replace("host5.invalid", "host..invalid")).is_none());
        assert!(parse(&text.replace("host5.invalid", "<html>")).is_none());
        assert!(parse(&text.replace("host5.invalid", "com")).is_none());
        let mut next = parse(&text).unwrap();
        assert!(acceptable(&old, &next));
        next.domains.remove("host5.invalid");
        assert!(!acceptable(&old, &next));
        next.version[3] -= 1;
        assert!(!acceptable(&old, &next));
        next.version[3] += 2;
        assert!(acceptable(&old, &next));
    }

    #[test]
    fn locked_cache_survives_failed_replacement() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!(
            "cirrio-list-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("threats.txt");
        replace(&path, b"verified").unwrap();
        let lock = std::fs::File::options()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        assert!(replace(&path, b"next").is_err());
        drop(lock);
        assert_eq!(std::fs::read(&path).unwrap(), b"verified");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        replace(&path, b"next").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"next");
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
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
