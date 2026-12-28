use super::super::{local_app_data, start, wide};
use super::*;
mod private;

thread_local! {
    pub(super) static RELAUNCH: RefCell<Vec<Option<Url>>> = const { RefCell::new(Vec::new()) };
}

fn initial_url() -> Option<Url> {
    std::env::args_os()
        .nth(1)
        .and_then(|s| cirrio::web(s.to_str()?))
}

wrap_app! {
    struct CirrioApp;
    impl App {
        // Keep Chromium switches disabled. Forward only a validated HTTP(S)
        // argument so the process singleton can deliver a second launch.
        fn on_before_command_line_processing(
            &self,
            kind: Option<&CefString>,
            command: Option<&mut CommandLine>,
        ) {
            if kind.is_some_and(|s| !s.to_string().is_empty()) {
                return;
            }
            #[cfg(feature="vault-fixture")]
            if let Some(cmd) = command.as_deref() {
                if std::env::var("CIRRIO_TEST_LOCAL_MIC_ONCE").as_deref() != Ok("1")
                    || !initial_url().is_some_and(|url| url.path()=="/audio" && handlers::vault_fixture::handles(url.as_str())) {
                    cmd.append_switch(Some(&"use-fake-device-for-media-stream".into()));
                }
            }
            if let (Some(cmd), Some(url)) = (command, initial_url()) {
                cmd.append_argument(Some(&url.as_str().into()));
            }
        }
        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(MainProcess::new())
        }
        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(Renderer::new())
        }
    }
}
wrap_browser_process_handler! {
    struct MainProcess;
    impl BrowserProcessHandler {
        fn on_already_running_app_relaunch(
            &self,
            command: Option<&mut CommandLine>,
            _dir: Option<&CefString>,
        ) -> i32 {
            let mut args = CefStringList::new();
            if let Some(command) = command {
                command.arguments(Some(&mut args));
            }
            let url = args.into_iter().find_map(|s| cirrio::web(&s));
            RELAUNCH.with(|pending| pending.borrow_mut().push(url));
            1
        }
        fn on_context_initialized(&self) {
            if cookie_manager_get_global_manager(Some(&mut ProfileReady::new())).is_none() {
                fail("Не удалось открыть профиль Chromium");
                quit_message_loop();
            }
        }
    }
}
wrap_completion_callback! {
    struct ProfileReady;
    impl CompletionCallback {
        fn on_complete(&self) {
            let address = initial_url();
            if let Err(message) = start(address.as_ref().map(Url::as_str)) {
                fail(&message);
                quit_message_loop();
            }
        }
    }
}
wrap_render_process_handler! {
    struct Renderer;
    impl RenderProcessHandler {
        fn on_process_message_received(&self,_browser:Option<&mut Browser>,frame:Option<&mut Frame>,source:ProcessId,message:Option<&mut ProcessMessage>)->i32{
            let (Some(frame),Some(msg))=(frame,message) else{return 0};
            if source!=ProcessId::BROWSER || frame.is_main()==0 || string(msg.name())!="Cirrio.Fill"{return 0}
            let Some(args)=msg.argument_list() else{return 0};
            let actual=string(frame.url());
            if actual!=string(args.string(3)){return 0}
            let Some(url)=cirrio::web(&actual) else{return 0};
            if url.scheme()!="https" || url.origin().ascii_serialization()!=string(args.string(0)){return 0}
            let Some(context)=frame.v8_context() else{return 0};
            if context.enter()==0{return 0}
            let mut func=None;let mut error=None;
            let source=include_str!("../fill.js");
            if context.eval(Some(&source.into()),Some(&"cirrio://fill".into()),1,Some(&mut func),Some(&mut error))!=0 {
                if let Some(func)=func.filter(|v|v.is_function()!=0){
                    let values=[0,1,2].map(|i|v8_value_create_string(Some(&CefString::from(&args.string(i)))));
                    if values.iter().all(Option::is_some){func.execute_function(None,Some(&values));}
                }
            }
            context.exit();
            1
        }
        fn on_context_created(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            if frame.as_deref().and_then(document).is_none() {
                return;
            }
            let Some(global) = context.and_then(|c| c.global()) else {
                return;
            };
            let name = CefString::from("cirrioAction");
            if let Some(mut f) = v8_value_create_function(Some(&name), Some(&mut SendAction::new()))
            {
                global.set_value_bykey(Some(&name), Some(&mut f), V8Propertyattribute::default());
            }
        }
    }
}
wrap_v8_handler! {
    struct SendAction;
    impl V8Handler {
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            args: Option<&[Option<V8Value>]>,
            _result: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> i32 {
            let Some(frame) = v8_context_get_current_context().and_then(|c| c.frame()) else {
                return 0;
            };
            if document(&frame).is_none() {
                return 0;
            }
            let Some(arg) = args.and_then(|a| a.first()).and_then(Option::as_ref) else {
                return 0;
            };
            let action = string(arg.string_value());
            if action.len() > 131072 {
                return 0;
            }
            if let Some(mut msg) = process_message_create(Some(&"Cirrio.Action".into())) {
                if let Some(list) = msg.argument_list() {
                    list.set_string(0, Some(&action.as_str().into()));
                    frame.send_process_message(ProcessId::BROWSER, Some(&mut msg));
                }
            }
            1
        }
    }
}

fn fail(message: &str) -> i32 {
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(message).as_ptr(),
            wide("Cirrio Core").as_ptr(),
            MB_ICONERROR,
        );
    }
    1
}

// CEF can terminate the main process during shutdown, while files are still
// locked. Clean up after exit, or on a later launch if both processes die.
fn launch_private() -> std::io::Result<i32> {
    let id = std::process::id();
    let base = local_app_data()
        .map_err(std::io::Error::other)?
        .join("Cirrio");
    let path = base.join(format!("Private-{id}"));
    std::fs::create_dir_all(&base)?;
    private::sweep(&base);
    let lease = private::create(&path)?;
    let result = std::process::Command::new(std::env::current_exe()?)
        .arg("--private-session")
        .env("CIRRIO_PRIVATE_OWNER", id.to_string())
        .status();
    drop(lease);
    for _ in 0..50 {
        if private::clean(&path).is_ok() || !path.try_exists()? {
            return result.map(|s| s.code().unwrap_or(1));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Err(std::io::Error::other(
        "Не удалось удалить временный профиль",
    ))
}

// Entry point of CEF's sandboxed Windows bootstrap. It loads the sibling
// Cirrio.dll in both the browser process and each Chromium subprocess.
#[no_mangle]
extern "C" fn RunWinMain(
    instance: sys::HINSTANCE,
    _line: *const u8,
    _show: i32,
    sandbox: *mut u8,
) -> i32 {
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = MainArgs { instance };
    let mut app = CirrioApp::new();
    let result = execute_process(Some(&args), Some(&mut app), sandbox);
    if result >= 0 {
        return result;
    }
    if sandbox.is_null() {
        return fail("CEF не передал данные песочницы Windows");
    }
    if std::env::args_os().nth(1).is_some_and(|s| s == "--private") {
        return launch_private().unwrap_or_else(|e| fail(&e.to_string()));
    }
    let Ok(data) = local_app_data() else {
        return fail("Нет каталога LOCALAPPDATA");
    };
    let private = super::super::private_window();
    let Ok(profile) = super::super::profile_root() else {
        return fail("Нет каталога для профиля");
    };
    let _private_lease = if private {
        match private::worker(&profile) {
            Ok(lease) => Some(lease),
            Err(_) => return fail("Не удалось создать отдельный временный профиль"),
        }
    } else {
        private::sweep(&data.join("Cirrio"));
        None
    };
    let root = profile.join("CEF");
    if let Err(e) = std::fs::create_dir_all(&root) {
        return fail(&e.to_string());
    }
    let settings = Settings {
        root_cache_path: root.to_string_lossy().as_ref().into(),
        cache_path: if private {
            CefString::default()
        } else {
            root.join("Default").to_string_lossy().as_ref().into()
        },
        locale: "ru".into(),
        command_line_args_disabled: 1,
        log_severity: LogSeverity::DISABLE,
        ..Default::default()
    };
    if initialize(Some(&args), Some(&settings), Some(&mut app), sandbox) != 1 {
        return get_exit_code();
    }
    run_message_loop();
    drop(app);
    shutdown();

    0
}
