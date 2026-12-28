use super::super::{error_page, shortcut};
use super::*;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

pub(crate) fn permission_label(bits: u32, kind: &str) -> Option<&'static str> {
    let bits = bits as i32;
    if kind == "media" {
        let mic = MediaAccessPermissionTypes::DEVICE_AUDIO_CAPTURE.get_raw();
        let cam = MediaAccessPermissionTypes::DEVICE_VIDEO_CAPTURE.get_raw();
        return match bits {
            b if b == mic => Some("микрофон"),
            b if b == cam => Some("камеру"),
            b if b == mic | cam => Some("камеру и микрофон"),
            _ => None,
        };
    }
    match bits {
        b if b == PermissionRequestTypes::GEOLOCATION.get_raw() => Some("геолокацию"),
        b if b == PermissionRequestTypes::NOTIFICATIONS.get_raw() => Some("уведомления"),
        b if b == PermissionRequestTypes::CAMERA_STREAM.get_raw() => Some("камеру"),
        b if b == PermissionRequestTypes::MIC_STREAM.get_raw() => Some("микрофон"),
        _ => None,
    }
}
pub(super) fn valid_permission(key: &str, allowed: bool) -> bool {
    let mut fields = key.split('|');
    let (Some(site), Some(kind), Some(mask), None) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    else {
        return false;
    };
    let Some(url) = cirrio::web(site) else {
        return false;
    };
    if url.scheme() != "https" || url.origin().ascii_serialization() != site {
        return false;
    }
    let kind = match kind.strip_prefix("v2-") {
        Some(k) => k,
        None if !allowed => kind,
        _ => return false,
    };
    matches!(kind, "site" | "media")
        && mask
            .parse::<u32>()
            .is_ok_and(|bits| bits.to_string() == mask && permission_label(bits, kind).is_some())
}
fn remembered(value: Option<bool>, once: bool) -> Option<bool> {
    value.filter(|granted| !granted || !once)
}

// A camera/microphone denial also covers the other CEF callback and a
// combined request, even if an older combined grant still exists.
fn capture_mask(kind: &str, bits: u32) -> u32 {
    if kind == "media" {
        return bits;
    }
    if bits == PermissionRequestTypes::CAMERA_STREAM.get_raw() as u32 {
        MediaAccessPermissionTypes::DEVICE_VIDEO_CAPTURE.get_raw() as u32
    } else if bits == PermissionRequestTypes::MIC_STREAM.get_raw() as u32 {
        MediaAccessPermissionTypes::DEVICE_AUDIO_CAPTURE.get_raw() as u32
    } else {
        0
    }
}
fn denied(values: &BTreeMap<String, bool>, origin: &str, kind: &str, bits: u32) -> bool {
    let request = capture_mask(kind, bits);
    let start = format!("{origin}|");
    values
        .range(start.clone()..)
        .take_while(|(k, _)| k.starts_with(&start))
        .any(|(key, &allow)| {
            if allow {
                return false;
            }
            let Some((tag, mask)) = key[start.len()..].split_once('|') else {
                return false;
            };
            let tag = tag.strip_prefix("v2-").unwrap_or(tag);
            mask.parse::<u32>()
                .is_ok_and(|v| (kind == tag && v == bits) || (request & capture_mask(tag, v)) != 0)
        })
}
fn ask_permission(
    ctx: &Context,
    browser: Option<&Browser>,
    origin: Option<&CefString>,
    bits: u32,
    kind: &str,
) -> bool {
    let Some(label) = permission_label(bits, kind) else {
        return false;
    };
    if ctx.queue.current.get() != Some(ctx.id) || unsafe { GetForegroundWindow() } != ctx.window {
        return false;
    }
    let Some(top) = browser
        .and_then(|b| b.main_frame())
        .and_then(|f| cirrio::web(&string(f.url())))
    else {
        return false;
    };
    let Some(origin) = origin.map(ToString::to_string) else {
        return false;
    };
    let Ok(url) = Url::parse(&origin) else {
        return false;
    };
    if url.scheme() != "https"
        || url.origin() != top.origin()
        || super::super::protection::blocked(&top)
    {
        return false;
    }
    let origin = url.origin().ascii_serialization();
    let key = format!("{origin}|v2-{kind}|{bits}");
    if denied(&ctx.queue.permissions.borrow(), &origin, kind, bits) {
        return false;
    }
    let once = ctx.queue.ask_each_time.get();
    if let Some(value) = remembered(ctx.queue.permissions.borrow().get(&key).copied(), once) {
        return value;
    }
    let private = super::super::private_window();
    let scope = if private {
        "до закрытия приватного окна"
    } else {
        "в профиле Cirrio"
    };
    let question = if once {
        format!("Сайт {origin} запрашивает разрешение на {label}.\n\nРазрешить только этот запрос? Решение не будет сохранено.")
    } else {
        format!(
        "Сайт {origin} запрашивает разрешение на {label}.\n\nРазрешить для этого источника? Решение сохраняется {scope}."
    )
    };
    let answer = unsafe {
        MessageBoxW(
            ctx.window,
            wide(&question).as_ptr(),
            wide("Разрешение Cirrio").as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        ) == IDYES
    };
    // The modal dialog can pump navigation events and tab changes.
    if ctx.queue.current.get() != Some(ctx.id)
        || unsafe { GetForegroundWindow() } != ctx.window
        || browser
            .and_then(|b| b.main_frame())
            .and_then(|f| cirrio::web(&string(f.url())))
            .as_ref()
            != Some(&top)
        || super::super::protection::blocked(&top)
    {
        return false;
    }
    if once || ctx.queue.ask_each_time.get() {
        return answer;
    }
    ctx.queue
        .permissions
        .borrow_mut()
        .insert(key.clone(), answer);
    if ctx.queue.store_permissions().is_err() && answer {
        ctx.queue.permissions.borrow_mut().remove(&key);
        return false;
    }
    answer
}

wrap_client! {
    pub struct TabClient { ctx: Context, }
    impl Client {
        fn context_menu_handler(&self)->Option<ContextMenuHandler>{Some(context_menu::PageMenu::new(self.ctx.clone()))}
        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(Display::new(self.ctx.clone()))
        }
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(Life::new(self.ctx.clone()))
        }
        fn load_handler(&self) -> Option<LoadHandler> {
            Some(Load::new(self.ctx.clone()))
        }
        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(Downloads::new(self.ctx.clone()))
        }
        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(Keys::new(self.ctx.clone()))
        }
        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(Permissions::new(self.ctx.clone()))
        }
        fn request_handler(&self) -> Option<RequestHandler> {
            Some(Navigation::new(self.ctx.clone()))
        }
        fn on_process_message_received(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            source: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> i32 {
            let (Some(panel), Some(msg)) = (frame.as_deref().and_then(document), message) else {
                return 0;
            };
            if self.ctx.queue.current.get() != Some(self.ctx.id) || source != ProcessId::RENDERER || string(msg.name()) != "Cirrio.Action" {
                return 0;
            }
            if let Some(args) = msg.argument_list() {
                let action = string(args.string(0));
                if action.len() <= 131072 && (action.len()<=512 || matches!(panel,Panel::Home|Panel::Bookmarks|Panel::History)) {
                    self.ctx
                        .queue
                        .actions
                        .borrow_mut()
                        .push((self.ctx.id, panel, action))
                }
            }
            1
        }
    }
}

wrap_display_handler! {
    struct Display { ctx: Context, }
    impl DisplayHandler {
        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            self.ctx
                .title
                .replace(title.map(ToString::to_string).unwrap_or_default());
            if let Some(b) = browser {
                self.ctx.update(b)
            }
        }
        fn on_address_change(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _url: Option<&CefString>,
        ) {
            if let (Some(b), Some(f)) = (browser, frame) {
                if f.is_main() != 0 {
                    self.ctx.update(b)
                }
            }
        }
    }
}

wrap_life_span_handler! {
    struct Life { ctx: Context, }
    impl LifeSpanHandler {
        fn on_after_created(&self, _browser: Option<&mut Browser>) {
            let count = &self.ctx.queue.open;
            count.set(count.get() + 1);
        }
        // Default CEF behavior closes the top-level window, shared by all tabs.
        fn do_close(&self, browser: Option<&mut Browser>) -> i32 {
            if let Some(host) = browser.and_then(|b| b.host()) {
                let child: HWND = host.window_handle().0.cast();
                if !child.is_null() && unsafe { GetParent(child) } == self.ctx.window {
                    self.ctx.queue.closing.borrow_mut().push(child);
                    return 1;
                }
            }
            0
        }
        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            #[cfg(feature="vault-fixture")]
            vault_fixture::detach();
            let count = &self.ctx.queue.open;
            count.set(count.get().saturating_sub(1));
            self.ctx
                .queue
                .views
                .borrow_mut()
                .push(EngineEvent::Closed(self.ctx.id));
        }
        fn on_before_popup(
            &self,
            _b: Option<&mut Browser>,
            _f: Option<&mut Frame>,
            _id: i32,
            url: Option<&CefString>,
            _name: Option<&CefString>,
            _disposition: WindowOpenDisposition,
            gesture: i32,
            _features: Option<&PopupFeatures>,
            _info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra: Option<&mut Option<DictionaryValue>>,
            _access: Option<&mut i32>,
        ) -> i32 {
            if gesture != 0 && self.ctx.queue.current.get()==Some(self.ctx.id) {
                if let Some(url) = url.and_then(|s| cirrio::web(&s.to_string())) {
                    self.ctx
                        .queue
                        .views
                        .borrow_mut()
                        .push(EngineEvent::Opened(url))
                }
            }
            1
        }
    }
}
wrap_permission_handler! {
    struct Permissions { ctx: Context, }
    impl PermissionHandler {
        fn on_request_media_access_permission(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            origin: Option<&CefString>,
            requested: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> i32 {
            if let Some(callback) = callback {
                if _frame.is_some_and(|f|f.is_main()!=0) && ask_permission(&self.ctx,_browser.as_deref(),origin,requested,"media") {
                    callback.cont(requested);
                } else {
                    callback.cancel();
                }
            }
            1
        }
        fn on_show_permission_prompt(
            &self,
            _browser: Option<&mut Browser>,
            _prompt_id: u64,
            origin: Option<&CefString>,
            requested: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> i32 {
            if let Some(callback) = callback {
                let result = if ask_permission(&self.ctx,_browser.as_deref(),origin,requested,"site") {
                    PermissionRequestResult::ACCEPT
                } else {
                    PermissionRequestResult::DENY
                };
                callback.cont(result);
            }
            1
        }
    }
}
#[cfg(feature = "vault-fixture")]
#[path = "../../../tests/fixtures/vault_fixture.rs"]
pub(super) mod vault_fixture;
// CEF invokes this filter on the IO thread. Never touch the UI queue here.
wrap_resource_request_handler! {
    struct DenyResource;
    impl ResourceRequestHandler {
        fn on_before_resource_load(&self,_b: Option<&mut Browser>,_f:Option<&mut Frame>,_r:Option<&mut Request>,_cb:Option<&mut Callback>)->ReturnValue {
            ReturnValue::CANCEL
        }
    }
}
wrap_request_handler! {
    struct Navigation { ctx: Context, }
    impl RequestHandler {
        fn resource_request_handler(&self,_b:Option<&mut Browser>,_f:Option<&mut Frame>,request:Option<&mut Request>,_nav:i32,_download:i32,_initiator:Option<&CefString>,_disable:Option<&mut i32>)->Option<ResourceRequestHandler>{
            let raw=string(request?.url());
            #[cfg(feature="vault-fixture")]
            if vault_fixture::handles(&raw) {return Some(vault_fixture::TestSite::new())}
            if !raw.starts_with("https://") && !raw.starts_with("http://"){return None}
            super::super::protection::blocked(&Url::parse(&raw).ok()?).then(DenyResource::new)
        }
        fn on_open_urlfrom_tab(&self,_b:Option<&mut Browser>,_f:Option<&mut Frame>,url:Option<&CefString>,_disposition:WindowOpenDisposition,gesture:i32)->i32{
            if gesture!=0 && self.ctx.queue.current.get()==Some(self.ctx.id) {
                if let Some(target)=url.and_then(|s|cirrio::web(&s.to_string())){
                    self.ctx.queue.views.borrow_mut().push(EngineEvent::Opened(target));
                }
            }
            1
        }
        fn on_before_browse(
            &self,
            _b: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _gesture: i32,
            _redirect: i32,
        ) -> i32 {
            let main=frame.is_some_and(|f| f.is_main()!=0);
            let Some(request) = request else { return 1 };
            let url = string(request.url());
            let web=cirrio::web(&url);
            if web.as_ref().is_some_and(super::super::protection::blocked){
                if main{self.ctx.queue.blocked.borrow_mut().push((self.ctx.id,url));}
                return 1
            }
            if self.ctx.queue.https_only.get() && web.as_ref().is_some_and(|u|!trusted_transport(u)){
                if main{self.ctx.queue.blocked.borrow_mut().push((self.ctx.id,url));}
                return 1
            }
            if !main{return 0}
            i32::from(!self.ctx.internal.accepts(&url))
        }
        fn on_render_process_terminated(
            &self,
            browser: Option<&mut Browser>,
            _status: TerminationStatus,
            _code: i32,
            _reason: Option<&CefString>,
        ) {
            let Some(b) = browser else { return };
            let now = std::time::Instant::now();
            let last = self.ctx.last_crash.replace(Some(now));
            if last.is_none_or(|t| now.duration_since(t).as_secs() >= 30) {
                b.reload();
            } else if let Some(frame) = b.main_frame() {
                let mut prefs = Preferences::from(&Json::Null);
                prefs.dark_mode = self.ctx.queue.dark.get();
                let page = error_page(
                    "Chromium",
                    "Страница повторно завершилась с ошибкой",
                    &prefs,
                );
                self.ctx.internal.remember(&page);
                frame.load_url(Some(&page.as_str().into()));
            }
        }
    }
}
wrap_load_handler! {
    struct Load { ctx: Context, }
    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            _loading: i32,
            _back: i32,
            _forward: i32,
        ) {
            if let Some(b) = browser {
                self.ctx.update(b)
            }
        }
        fn on_load_end(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _status: i32,
        ) {
            if let (Some(b), Some(f)) = (browser, frame) {
                if f.is_main() != 0 {
                    #[cfg(feature="vault-fixture")]
                    vault_fixture::attach(b, f);
                    self.ctx.refresh.set(true);
                    if (200..400).contains(&_status) && !super::super::private_window(){
                        self.ctx.queue.recent.borrow_mut().push((string(f.url()),self.ctx.title.borrow().clone()));
                    }
                    self.ctx.update(b)
                }
            }
        }
        fn on_load_error(
            &self,
            _b: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            code: Errorcode,
            reason: Option<&CefString>,
            url: Option<&CefString>,
        ) {
            if sys::cef_errorcode_t::from(code) == sys::cef_errorcode_t::ERR_ABORTED {
                return;
            }
            let (Some(f), Some(url)) = (frame, url) else {
                return;
            };
            let url = url.to_string();
            if f.is_main() == 0 || cirrio::web(&url).is_none() {
                return;
            }
            let mut prefs = Preferences::from(&Json::Null);
            prefs.dark_mode = self.ctx.queue.dark.get();
            let page = error_page(
                &url,
                &reason.map(ToString::to_string).unwrap_or_default(),
                &prefs,
            );
            self.ctx.internal.remember(&page);
            f.load_url(Some(&page.as_str().into()));
        }
    }
}
wrap_keyboard_handler! {
    struct Keys { ctx: Context, }
    impl KeyboardHandler {
        fn on_pre_key_event(
            &self,
            _b: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os: Option<&mut sys::MSG>,
            _flag: Option<&mut i32>,
        ) -> i32 {
            let Some(key) = event else { return 0 };
            if key.type_ != KeyEventType::RAWKEYDOWN {
                return 0;
            }
            if let Some(id) = shortcut(key.windows_key_code as usize, key.modifiers & 4 != 0, key.modifiers & 2 != 0, key.modifiers & 8 != 0) {
                unsafe {
                    PostMessageW(self.ctx.window, WM_COMMAND, id, 0);
                }
                return 1;
            }
            0
        }
    }
}

fn destination(queue: &Queue, name: &str) -> Option<PathBuf> {
    if name.is_empty()
        || name.contains(['/', '\\', ':'])
        || name.ends_with(['.', ' '])
        || name.chars().any(|c|c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'<'|'>'|'"'|'|'|'?'|'*'))
    {
        return None;
    }
    let device = name.split('.').next()?.trim_end().to_ascii_uppercase();
    if matches!(
        device.as_str(),
        "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
    ) || device
        .strip_prefix("COM")
        .or_else(|| device.strip_prefix("LPT"))
        .is_some_and(|s| {
            matches!(s, "¹" | "²" | "³") || (s.len() == 1 && s.as_bytes()[0].is_ascii_digit())
        })
    {
        return None;
    }
    let path = Path::new(name);
    let stem = path.file_stem()?.to_str()?;
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| format!(".{s}"))
        .unwrap_or_default();
    for index in 0..10000 {
        let path = queue.dir.borrow().join(if index == 0 {
            name.to_owned()
        } else {
            format!("{stem} ({index}){ext}")
        });
        if !path.try_exists().ok()? && !queue.names.borrow().values().any(|p| p == &path) {
            return Some(path);
        }
    }
    None
}
fn trusted_transport(url: &Url) -> bool {
    url.scheme() == "https"
        || (url.scheme() == "http"
            && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
}
fn download_source(raw: &str) -> Option<Url> {
    cirrio::web(raw.strip_prefix("blob:").unwrap_or(raw))
        .filter(|url| trusted_transport(url) && !super::super::protection::blocked(url))
}
fn risky_mime(value: &str) -> bool {
    matches!(
        value
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str(),
        "application/x-msdownload"
            | "application/x-msdos-program"
            | "application/vnd.microsoft.portable-executable"
            | "application/x-msi"
            | "application/x-sh"
            | "application/javascript"
            | "text/javascript"
            | "application/hta"
            | "image/svg+xml"
            | "application/zip"
            | "application/x-7z-compressed"
            | "application/x-rar-compressed"
            | "text/html"
            | "application/xhtml+xml"
    )
}
fn risky(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "exe"
            | "msi"
            | "msix"
            | "com"
            | "scr"
            | "bat"
            | "cmd"
            | "ps1"
            | "vbs"
            | "vbe"
            | "js"
            | "jse"
            | "hta"
            | "lnk"
            | "url"
            | "reg"
            | "dll"
            | "cpl"
            | "chm"
            | "iso"
            | "img"
            | "jar"
            | "wsf"
            | "appx"
            | "pif"
            | "scf"
            | "svg"
            | "htm"
            | "html"
            | "docm"
            | "xlsm"
            | "zip"
            | "7z"
            | "rar"
            | "xll"
            | "xlsb"
            | "xlam"
            | "pptm"
            | "sct"
            | "msp"
            | "msixbundle"
            | "appxbundle"
            | "appinstaller"
            | "psm1"
            | "psd1"
            | "ws"
            | "msc"
            | "wsh"
            | "vb"
            | "inf"
            | "ins"
            | "isp"
            | "hlp"
            | "gadget"
            | "cab"
            | "vhd"
            | "vhdx"
            | "website"
            | "search-ms"
            | "library-ms"
            | "xhtml"
            | "mht"
            | "mhtml"
            | "py"
            | "pyw"
            | "sh"
            | "tar"
            | "gz"
            | "xz"
            | "bz2"
            | "xsl"
            | "xslt"
            | "xht"
            | "wsb"
            | "rdp"
            | "diagcab"
            | "settingcontent-ms"
            | "ppam"
            | "ppsm"
            | "dotm"
            | "xltm"
            | "vxd"
            | "ocx"
            | "csh"
            | "bash"
            | "ps1xml"
            | "pssc"
            | "wsc"
            | "cer"
            | "crt"
            | "pfx"
            | "pem"
    )
}
fn available_space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    (unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } != 0)
        .then_some(available)
}
fn short_of_space(ask: bool, total: i64, available: Option<u64>) -> bool {
    !ask && total > 0 && available.is_some_and(|free| free < total as u64)
}
fn interruption(reason: DownloadInterruptReason) -> &'static str {
    use DownloadInterruptReason as R;
    match reason {
        R::FILE_NO_SPACE => "space",
        R::FILE_VIRUS_INFECTED
        | R::FILE_SECURITY_CHECK_FAILED
        | R::FILE_BLOCKED
        | R::FILE_HASH_MISMATCH
        | R::SERVER_CERT_PROBLEM => "blocked",
        R::FILE_ACCESS_DENIED | R::FILE_FAILED | R::FILE_NAME_TOO_LONG | R::FILE_TOO_LARGE => {
            "write"
        }
        R::NETWORK_FAILED
        | R::NETWORK_DISCONNECTED
        | R::NETWORK_SERVER_DOWN
        | R::NETWORK_TIMEOUT
        | R::SERVER_UNREACHABLE
        | R::SERVER_CONTENT_LENGTH_MISMATCH
        | R::SERVER_BAD_CONTENT
        | R::FILE_TOO_SHORT => "network",
        _ => "other",
    }
}
fn guid(id: u32) -> String {
    static SESSION: std::sync::OnceLock<u128> = std::sync::OnceLock::new();
    let session = SESSION.get_or_init(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    });
    format!("{session}-{id}")
}
wrap_download_handler! {
    struct Downloads { ctx: Context, }
    impl DownloadHandler {
        fn can_download(
            &self,
            _b: Option<&mut Browser>,
            _url: Option<&CefString>,
            _method: Option<&CefString>,
        ) -> i32 {
            i32::from(self.ctx.queue.allow.get() && self.ctx.queue.current.get()==Some(self.ctx.id))
        }
        fn on_before_download(
            &self,
            _b: Option<&mut Browser>,
            item: Option<&mut DownloadItem>,
            name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> i32 {
            let q = &self.ctx.queue;
            let (Some(item), Some(name), Some(cb)) = (item, name, callback) else {
                return 0;
            };
            if !q.allow.get() || q.current.get()!=Some(self.ctx.id) {
                return 0;
            }
            let Some(path) = destination(q, &name.to_string()) else {
                return 0;
            };
            let Some(url) = download_source(&string(item.url())) else {return 0};
            let original = string(item.original_url());
            if !original.is_empty() && download_source(&original).is_none() {return 0}
            if risky(&path) || risky_mime(&string(item.mime_type())) {
                let question=format!("Источник  {}\nФайл  {}\n\nФайл может содержать код. Скачивай его только из проверенного источника. Продолжить?",url.origin().ascii_serialization(),name);
                if unsafe{ MessageBoxW(self.ctx.window,wide(&question).as_ptr(),wide("Подтверди загрузку").as_ptr(),MB_YESNO|MB_DEFBUTTON2|MB_ICONWARNING|MB_SETFOREGROUND) }!=IDYES{return 0}
            }
            if !q.allow.get() || q.current.get()!=Some(self.ctx.id) || item.is_valid()==0 || download_source(&string(item.url())).as_ref()!=Some(&url) {return 0}
            q.files.borrow_mut().push((true,json!({"guid":guid(item.id()),"suggestedFilename":path.file_name().unwrap().to_string_lossy(),"url":string(item.url())})));
            if short_of_space(q.ask.get(),item.total_bytes(),path.parent().and_then(available_space)) {
                q.files.borrow_mut().push((false,json!({"guid":guid(item.id()),"state":"interrupted","reason":"space","totalBytes":item.total_bytes(),"receivedBytes":0})));
                return 0
            }
            q.names.borrow_mut().insert(item.id(), path.clone());
            cb.cont(Some(&path.to_string_lossy().as_ref().into()), i32::from(q.ask.get()));
            1
        }
        fn on_download_updated(
            &self,
            _b: Option<&mut Browser>,
            item: Option<&mut DownloadItem>,
            cb: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = item else { return };
            let q = &self.ctx.queue;
            if item.is_valid() == 0 || !q.names.borrow().contains_key(&item.id()) {
                return;
            }
            let key = guid(item.id());
            let state = if item.is_complete() != 0 {
                "completed"
            } else if item.is_canceled() != 0 {
                "canceled"
            } else if item.is_interrupted() != 0 {
                "interrupted"
            } else {
                "inProgress"
            };
            if state == "inProgress" {
                if let Some(cb) = cb {
                    q.callbacks.borrow_mut().insert(key.clone(), cb.clone());
                }
            } else {
                q.callbacks.borrow_mut().remove(&key);
                q.names.borrow_mut().remove(&item.id());
            }
            let reason=(state=="interrupted").then(||interruption(item.interrupt_reason()));
            q.files.borrow_mut().push((false,json!({"guid":key,"receivedBytes":item.received_bytes().max(0),"totalBytes":item.total_bytes().max(0),"filePath":string(item.full_path()),"paused":item.is_paused()!=0,"state":state,"reason":reason})));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_capacity_and_interruptions() {
        let free = available_space(&std::env::temp_dir()).unwrap();
        assert!(short_of_space(false, (free + 1) as i64, Some(free)));
        assert!(!short_of_space(true, 1024, Some(12)));
        assert!(!short_of_space(false, -1, Some(12)));
        assert_eq!(
            interruption(DownloadInterruptReason::FILE_NO_SPACE),
            "space"
        );
        assert_eq!(
            interruption(DownloadInterruptReason::NETWORK_DISCONNECTED),
            "network"
        );
        assert_eq!(
            interruption(DownloadInterruptReason::FILE_HASH_MISMATCH),
            "blocked"
        );
    }
    #[test]
    fn capture_denials_apply_across_callbacks_and_joint_requests() {
        let mic = MediaAccessPermissionTypes::DEVICE_AUDIO_CAPTURE.get_raw() as u32;
        let cam = MediaAccessPermissionTypes::DEVICE_VIDEO_CAPTURE.get_raw() as u32;
        let stream = PermissionRequestTypes::MIC_STREAM.get_raw() as u32;
        let site = "https://login.test";
        for key in [
            format!("{site}|v2-site|{stream}"),
            format!("{site}|media|{mic}"),
        ] {
            let map = BTreeMap::from([
                (key, false),
                (format!("{site}|v2-media|{}", cam | mic), true),
            ]);
            assert!(denied(&map, site, "media", mic | cam));
            assert!(denied(&map, site, "site", stream));
            assert!(!denied(&map, site, "media", cam));
            assert!(!denied(&map, "https://login.test:8443", "media", mic));
        }
    }

    #[test]
    fn permissions_and_risky_downloads() {
        let mic = MediaAccessPermissionTypes::DEVICE_AUDIO_CAPTURE.get_raw() as u32;
        let cam = MediaAccessPermissionTypes::DEVICE_VIDEO_CAPTURE.get_raw() as u32;
        assert_eq!(
            permission_label(mic | cam, "media"),
            Some("камеру и микрофон")
        );
        assert!(permission_label(
            MediaAccessPermissionTypes::DESKTOP_VIDEO_CAPTURE.get_raw() as u32,
            "media"
        )
        .is_none());
        assert!(permission_label(u32::MAX, "site").is_none());
        assert!(trusted_transport(
            &Url::parse("https://example.com").unwrap()
        ));
        assert!(!trusted_transport(
            &Url::parse("http://localhost.example.com").unwrap()
        ));
        assert!(trusted_transport(
            &Url::parse("http://127.0.0.1:8000").unwrap()
        ));
        assert!(risky(Path::new("article.pdf.EXE")));
        assert!(!risky(Path::new("readme.txt")));
        assert!(risky(Path::new("document.RDP")));
        assert!(risky_mime("APPLICATION/X-MSDOWNLOAD; foo=bar"));
        assert!(!risky_mime("text/plain; charset=utf-8"));
    }
    #[test]
    fn permission_store_rejects_noncanonical_grants() {
        let mic = MediaAccessPermissionTypes::DEVICE_AUDIO_CAPTURE.get_raw();
        assert!(valid_permission(
            &format!("https://a.test:8080|v2-media|{mic}"),
            true
        ));
        assert!(valid_permission(
            &format!("https://a.test|media|{mic}"),
            false
        ));
        for key in [
            "https://a.test|media|1",
            "https://a.test|v2-other|1",
            "https://a.test|v2-media|1|extra",
            "https://a.test/path|v2-media|1",
            "http://a.test|v2-media|1",
            "https://a.test|v2-media|4294967295",
        ] {
            assert!(!valid_permission(key, true));
        }
    }
    #[test]
    fn one_shot_permissions_do_not_replay_grants() {
        assert_eq!(remembered(Some(true), true), None);
        assert_eq!(remembered(Some(false), true), Some(false));
        assert_eq!(remembered(Some(true), false), Some(true));
        assert_eq!(remembered(None, false), None);
    }
    #[test]
    fn checks_download_sources() {
        for raw in [
            "http://example.org/a",
            "blob:http://example.org/id",
            "data:text/plain,x",
            "file:///C:/test",
        ] {
            assert!(download_source(raw).is_none());
        }
        assert!(download_source("blob:https://example.org/id").is_some());
        assert!(download_source("https://example.org/file").is_some());
    }
    #[test]
    fn rejects_invalid_and_reserved_names() {
        let queue = Queue::default();
        for name in [
            "..", "dir/file", "a:b", "aux.dat", "COM1.txt", "nul .txt", "foo.", "foo ",
        ] {
            assert!(destination(&queue, name).is_none());
        }
    }
}
