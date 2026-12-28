mod address;
pub use address::{address, search, web};

pub mod core;
#[cfg(windows)]
extern crate self as cirrio;
#[cfg(windows)]
mod core_host;
#[cfg(windows)]
mod windows_vault;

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
