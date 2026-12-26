use super::super::{error_page, shortcut};
use super::*;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn permission_label(bits: u32) -> &'static str {
    let bits = bits as i32;
    if bits & PermissionRequestTypes::CAMERA_STREAM.get_raw() != 0 {
        "камеру"
    } else if bits & PermissionRequestTypes::MIC_STREAM.get_raw() != 0 {
        "микрофон"
    } else if bits & PermissionRequestTypes::GEOLOCATION.get_raw() != 0 {
        "геолокацию"
    } else if bits & PermissionRequestTypes::NOTIFICATIONS.get_raw() != 0 {
        "уведомления"
    } else {
        "доступ к устройству или данным"
    }
}

fn ask_permission(ctx: &Context, origin: Option<&CefString>, bits: u32, kind: &str) -> bool {
    let Some(origin) = origin.map(ToString::to_string) else {
        return false;
    };
    let Ok(url) = Url::parse(&origin) else {
        return false;
    };
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return false;
    }
    let origin = url.origin().ascii_serialization();
    let key = format!("{origin}|{kind}|{bits}");
    if let Some(value) = ctx.queue.permissions.borrow().get(&key).copied() {
        return value;
    }
    let question = format!(
        "Сайт {origin} запрашивает доступ к {}.\n\nРазрешить для этого источника? Решение сохраняется в профиле Cirrio.",
        permission_label(bits)
    );
    let answer = unsafe {
        MessageBoxW(
            ctx.window,
            wide(&question).as_ptr(),
            wide("Разрешение Cirrio").as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        ) == IDYES
    };
    ctx.queue.permissions.borrow_mut().insert(key, answer);
    if let Some(root) = ctx.queue.dir.parent() {
        let path = root.join("permissions.json");
        if let Ok(data) = serde_json::to_vec_pretty(&*ctx.queue.permissions.borrow()) {
            let _ = std::fs::write(path, data);
        }
    }
    answer
}

wrap_client! {
    pub struct TabClient { ctx: Context, }
    impl Client {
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
            if source != ProcessId::RENDERER || string(msg.name()) != "Cirrio.Action" {
                return 0;
            }
            if let Some(args) = msg.argument_list() {
                let action = string(args.string(0));
                if action.len() <= 96 {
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
            if gesture != 0 {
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
                if ask_permission(&self.ctx, origin, requested, "media") {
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
                let result = if ask_permission(&self.ctx, origin, requested, "site") {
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
wrap_request_handler! {
    struct Navigation { ctx: Context, }
    impl RequestHandler {
        fn on_before_browse(
            &self,
            _b: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _gesture: i32,
            _redirect: i32,
        ) -> i32 {
            if !frame.is_some_and(|f| f.is_main() != 0) {
                return 0;
            }
            let Some(request) = request else { return 1 };
            let url = string(request.url());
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
                    self.ctx.refresh.set(true);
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
        || name.chars().any(char::is_control)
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
        let path = queue.dir.join(if index == 0 {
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
            i32::from(self.ctx.queue.allow.get())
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
            if !q.allow.get() {
                return 0;
            }
            let Some(path) = destination(q, &name.to_string()) else {
                return 0;
            };
            q.names.borrow_mut().insert(item.id(), path.clone());
            q.files.borrow_mut().push((true,json!({"guid":guid(item.id()),"suggestedFilename":path.file_name().unwrap().to_string_lossy(),"url":string(item.url())})));
            cb.cont(Some(&path.to_string_lossy().as_ref().into()), 0);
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
            q.files.borrow_mut().push((false,json!({"guid":key,"receivedBytes":item.received_bytes().max(0),"totalBytes":item.total_bytes().max(0),"filePath":string(item.full_path()),"state":state})));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
