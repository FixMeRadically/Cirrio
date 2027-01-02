use url::Url;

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
        "DuckDuckGo Lite" => ("https://html.duckduckgo.com/html/", "q"),
        _ => ("https://duckduckgo.com/", "q"),
    };
    let mut u = Url::parse(url).ok()?;
    u.query_pairs_mut().append_pair(key, s);
    Some(u.into())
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
