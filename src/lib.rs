use url::Url;

pub mod core;
#[cfg(windows)]
extern crate self as cirrio;
#[cfg(windows)]
mod core_host;

pub fn web(s: &str) -> Option<Url> {
    if s.len() > 8192 || s.chars().any(|c| c.is_control() || c == '\\') {
        return None;
    }
    let u = Url::parse(s).ok()?;
    (matches!(u.scheme(), "http" | "https")
        && u.host().is_some()
        && u.username().is_empty()
        && u.password().is_none())
    .then_some(u)
}
pub fn address(input: &str, engine: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() || s.len() > 8192 {
        return None;
    }
    if let Some(u) = web(s) {
        return Some(u.into());
    }
    let authority = s.split(['/', '?', '#']).next()?;
    let host = authority.split(':').next()?;
    let local = matches!(host, "localhost" | "127.0.0.1") || authority.starts_with("[::1]");
    if !authority.contains('@')
        && !authority.chars().any(char::is_whitespace)
        && (host.contains('.') || local)
    {
        let scheme = if local { "http" } else { "https" };
        if let Some(u) = web(&format!("{scheme}://{s}")) {
            return Some(u.into());
        }
    }
    if let Some((scheme, _)) = s.split_once(':') {
        if scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
        {
            return None;
        }
    }
    search(s, engine)
}

pub fn search(s: &str, engine: &str) -> Option<String> {
    if s.trim().is_empty() || s.len() > 8192 {
        return None;
    }
    let (url, key) = match engine {
        "Google" => ("https://www.google.com/search", "q"),
        "Яндекс" => ("https://ya.ru/search/", "text"),
        _ => ("https://duckduckgo.com/", "q"),
    };
    let mut u = Url::parse(url).ok()?;
    u.query_pairs_mut().append_pair(key, s);
    Some(u.into())
}

#[no_mangle]
pub extern "C" fn fits_rect(x: i32, y: i32, w: i32, h: i32) -> bool {
    (1..=12).contains(&w)
        && (1..=10).contains(&h)
        && (0..=12 - w).contains(&x)
        && (0..=10 - h).contains(&y)
}
#[cfg(target_arch = "wasm32")]
mod wasm {
    use std::cell::RefCell;
    thread_local! {static BUF:RefCell<Vec<u8>>=const{RefCell::new(Vec::new())};}
    #[no_mangle]
    pub extern "C" fn buffer(size: usize) -> *mut u8 {
        BUF.with_borrow_mut(|b| {
            b.resize(size.min(65536), 0);
            b.as_mut_ptr()
        })
    }
    #[no_mangle]
    pub extern "C" fn resolve() -> usize {
        BUF.with_borrow_mut(|b| {
            let result = serde_json::from_slice::<[String; 2]>(b)
                .ok()
                .and_then(|a| super::address(&a[0], &a[1]))
                .unwrap_or_default();
            *b = result.into_bytes();
            b.len()
        })
    }
    #[no_mangle]
    pub extern "C" fn result() -> *const u8 {
        BUF.with_borrow(|b| b.as_ptr())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scheme() {
        for s in [
            "file:///C:/Windows",
            "data:text/html,test",
            "javascript:alert(1)",
            "https://me:password@site.com",
            "chrome://version",
            "ftp://site.com",
            "--disable-web-security",
        ] {
            assert!(web(s).is_none());
            if !s.starts_with("--") {
                assert!(address(s, "").is_none());
            }
        }
    }
    #[test]
    fn names() {
        assert_eq!(
            address("localhost:8080/a", "").unwrap(),
            "http://localhost:8080/a"
        );
        assert_eq!(
            address("пример.рф", "").unwrap(),
            "https://xn--e1afmkfd.xn--p1ai/"
        );
        assert!(address("a & b", "Google").unwrap().ends_with("?q=a+%26+b"));
    }
    #[test]
    fn bounds() {
        assert!(!fits_rect(10, 9, 3, 1));
        assert!(fits_rect(10, 9, 2, 1));
        assert!(!fits_rect(i32::MAX, 0, 1, 1))
    }
}
