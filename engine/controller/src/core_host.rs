//! Adapter for the shared Core profile. Browser actions are executed in Views
//! after releasing the profile borrow (Windows dialogs may pump messages).
use crate::{preferences, profile as vault};
use std::path::PathBuf;
#[path = "../../../src/core_host/dialogs.rs"]
mod dialogs;
pub(crate) use dialogs::*;
#[path = "pages.rs"]
pub(crate) mod pages;
#[path = "../../../src/core_host/profile.rs"]
#[allow(dead_code)] // CEF-only data URL helpers are not used by WebUI.
mod profile;
#[path = "../../../src/core_host/protection.rs"]
pub(crate) mod protection;
pub(crate) fn private_window() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|v| v == "--private-session")
}
fn local_app_data() -> Result<PathBuf, ()> {
    // Even the shared threat cache is scoped to the Preview namespace.
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("CirrioNative/Preview"))
        .ok_or(())
}
pub(crate) fn root() -> Option<PathBuf> {
    local_app_data().ok()
}

pub(crate) mod chromium {
    use crate::preferences::Settings;
    pub(crate) fn permission_label(_: u32, kind: &str) -> Option<&'static str> {
        match kind {
            "geolocation" => Some("Геолокация"),
            _ => None,
        }
    }
    #[derive(Default)]
    pub(crate) struct ChromiumEngine {
        pub effect: Option<String>,
    }
    impl ChromiumEngine {
        pub fn configure(&mut self, s: &Settings) -> Result<(), ()> {
            if s.directory
                .as_ref()
                .is_some_and(|p| !crate::preferences::local_directory(p))
            {
                return Err(());
            }
            Ok(())
        }
        fn send(&mut self, effect: String) -> Result<(), ()> {
            if self.effect.is_some() {
                return Err(());
            }
            self.effect = Some(effect);
            Ok(())
        }
        pub fn clear_cache(&mut self) -> Result<(), ()> {
            self.send("cache".into())
        }
        pub fn clear_cookies(&mut self, _: Option<&str>) -> Result<(), ()> {
            self.send("cookies".into())
        }
        pub fn clear_permissions(&mut self) -> Result<(), ()> {
            self.send("revoke".into())
        }
        pub fn clear_permission(&mut self, _: &str) -> Result<(), ()> {
            self.clear_permissions()
        }
        pub fn control_download(&mut self, id: &str, cmd: &str) -> Result<(), ()> {
            self.send(format!("{cmd}:{id}"))
        }
        pub fn retry_download(&mut self, url: &str) -> Result<(), ()> {
            self.send(format!("retry:{url}"))
        }
    }
}

#[path = "popup.rs"]
mod popup;
