use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use cirrio::core::BrowserController;
use std::{env, fs, net::TcpListener, path::PathBuf};

struct Browser {
    core: BrowserController<ChromiumEngine>,
    profile: Profile,
    root: PathBuf,
    child: Child,
}

impl Drop for Browser {
    fn drop(&mut self) {
        self.core.shutdown();
        let start = Instant::now();
        while self.child.try_wait().ok().flatten().is_none() {
            if start.elapsed() > Duration::from_secs(4) {
                let _ = self.child.kill();
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = self.child.wait();
        if self.root.parent() == Some(env::temp_dir().as_path())
            && self
                .root
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("cirrio-panel-")
        {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

impl Browser {
    fn pump(&mut self) {
        self.core.poll();
        let tab = self.core.active();
        let panel = self
            .core
            .active_view()
            .and_then(|v| Panel::identify(&v.url));
        self.core
            .engine_mut()
            .sync_profile(tab, panel, &mut self.profile);
    }
    fn wait(&mut self, desc: &str, mut test: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        loop {
            self.pump();
            if test(self) {
                return;
            }
            if start.elapsed() > Duration::from_secs(10) {
                panic!(
                    "{desc}: {:?}, {:?}",
                    self.profile.view(Panel::Downloads),
                    self.eval("document.body.innerText")
                )
            }
            thread::sleep(Duration::from_millis(60));
        }
    }
    fn call(&mut self, method: &str, data: Value) -> Value {
        let id = self.core.active();
        let engine = self.core.engine_mut();
        let session = engine.page(id).unwrap().session.clone();
        engine.pipe.call(Some(&session), method, data).unwrap()
    }
    fn eval(&mut self, expression: &str) -> Value {
        self.call(
            "Runtime.evaluate",
            json!({"expression":expression,"returnByValue":true}),
        )["result"]["value"]
            .take()
    }
    fn click(&mut self, selector: &str) {
        let point=self.eval(&format!("(()=>{{const n=document.querySelector({});n.scrollIntoView({{block:'center'}});const r=n.getBoundingClientRect();return [r.x+r.width/2,r.y+r.height/2]}})()",json!(selector)));
        assert!(point[0].is_number(), "{selector}");
        for kind in ["mousePressed", "mouseReleased"] {
            self.call(
                "Input.dispatchMouseEvent",
                json!({"type":kind,"x":point[0],"y":point[1],"button":"left","clickCount":1}),
            );
        }
    }
    fn capture(&mut self, name: &str) {
        let png = self.call("Page.captureScreenshot", json!({"format":"png"}));
        fs::create_dir_all("dist").unwrap();
        fs::write(
            format!("dist/core-{name}.png"),
            STANDARD.decode(png["data"].as_str().unwrap()).unwrap(),
        )
        .unwrap()
    }
}

fn file_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for socket in listener.incoming().flatten() {
            thread::spawn(move || -> io::Result<()> {
                let mut reader = BufReader::new(socket);
                let mut line = String::new();
                reader.read_line(&mut line)?;
                let slow = line.starts_with("GET /slow");
                let name = if slow { "slow" } else { "sample" };
                while !line.trim().is_empty() {
                    line.clear();
                    reader.read_line(&mut line)?;
                }
                let mut socket = reader.into_inner();
                let count = if slow { 1024 } else { 1 };
                write!(socket,"HTTP/1.1 200 OK\r\nContent-Disposition: attachment; filename=\"{name}.txt\"\r\nContent-Type: text/plain\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",count*4096)?;
                for _ in 0..count {
                    socket.write_all(&[b'A'; 4096])?;
                    if slow {
                        thread::sleep(Duration::from_millis(25))
                    }
                }
                Ok(())
            });
        }
    });
    base
}

#[test]
#[ignore = "launches the Windows Chromium engine with an isolated profile"]
fn live_panels() {
    let root = env::temp_dir().join(format!(
        "cirrio-panel-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let profile = Profile::open(&root).unwrap();
    let exe = PathBuf::from(
        env::var_os("CIRRIO_TEST_ENGINE")
            .unwrap_or_else(|| "target/release/engine/chrome.exe".into()),
    )
    .canonicalize()
    .unwrap();
    let (child, engine) = ChromiumEngine::launch(&exe, &root, &profile).unwrap();
    let core = BrowserController::new(engine, Panel::Settings.url().clone()).unwrap();
    let mut b = Browser {
        child,
        core,
        profile,
        root,
    };
    b.wait("settings loaded", |b| {
        b.eval("document.querySelector('#path')?.textContent.includes('Downloads')") == true
    });
    b.capture("settings");
    b.click("[data-action=theme]");
    b.wait("dark theme", |b| {
        b.eval("document.documentElement.classList.contains('dark')") == true
    });
    b.click("[data-action=cookies]");
    b.wait("cookie controls", |b| !b.profile.settings.block_third_party);
    b.click("[data-action=restore]");
    b.wait("disable restore", |b| !b.profile.settings.restore);
    b.click("[data-action=allow]");
    b.wait("disable downloads", |b| !b.profile.settings.allow_downloads);
    b.eval("document.querySelector('select').focus()");
    for kind in ["keyDown", "keyUp"] {
        b.call(
            "Input.dispatchKeyEvent",
            json!({"type":kind,"key":"ArrowDown","code":"ArrowDown","windowsVirtualKeyCode":40}),
        );
    }
    b.wait("change search provider", |b| {
        b.profile.settings.search_engine == "Google"
    });
    let prefs = Profile::open(&b.root).unwrap();
    assert_eq!(prefs.settings, b.profile.settings);
    let server = file_server();
    let settings = b.core.active();
    let start_download = |b: &mut Browser, name: &str| {
        let id = b
            .core
            .new_tab(Url::parse(&format!("{server}/{name}?private=test")).unwrap())
            .unwrap();
        b.core.select_tab(settings).unwrap();
        id
    };
    let blocked = start_download(&mut b, "blocked");
    b.wait("blocked", |b| {
        b.profile.view(Panel::Downloads)["items"][0]["state"] == "canceled"
    });
    assert!(!b.profile.directory().join("sample.txt").exists());
    b.core.close_tab(blocked).unwrap();
    b.click("[data-action=allow]");
    b.wait("enable downloads", |b| b.profile.settings.allow_downloads);
    b.core
        .navigate(settings, Panel::Downloads.url().clone())
        .unwrap();
    b.wait("downloads loaded", |b| {
        b.eval("!!document.querySelector('#list button')") == true
    });
    start_download(&mut b, "normal");
    b.wait("saved file", |b| {
        b.eval("document.querySelector('#list').innerText.includes('Загружено')") == true
    });
    let file = b.profile.directory().join("sample.txt");
    assert_eq!(fs::read(&file).unwrap(), vec![b'A'; 4096]);
    start_download(&mut b, "slow");
    b.wait("progress", |b| {
        b.eval("document.querySelector('progress')?.value>0") == true
    });
    b.capture("downloads");
    b.click("#list button");
    b.wait("cancellation", |b| {
        b.profile.view(Panel::Downloads)["items"][0]["state"] == "canceled"
    });
    assert!(!b.profile.directory().join("slow.txt").exists());
    let history = Profile::open(&b.root).unwrap().view(Panel::Downloads);
    assert_eq!(history["items"][1]["state"], "completed");
    assert!(!history.to_string().contains("private=test"));
    b.eval("document.querySelector('#filter').value='missing'; document.querySelector('#filter').dispatchEvent(new Event('input'))");
    assert_eq!(b.eval("!!document.querySelector('#empty')"), true);
    b.eval("document.querySelector('#filter').value='sample'; document.querySelector('#filter').dispatchEvent(new Event('input'))");
    assert_eq!(b.eval("document.querySelectorAll('#list .row').length"), 2);
    b.click("#list button");
    b.wait("forget one file", |b| {
        b.eval("document.querySelectorAll('#list .row').length") == 1
    });
    b.click("[data-action=clear]");
    b.wait("clear history", |b| {
        b.profile.view(Panel::Downloads)["items"] == json!([])
            && b.eval("!!document.querySelector('#empty')") == true
    });
    assert!(file.exists());
    assert_eq!(
        Profile::open(&b.root).unwrap().view(Panel::Downloads)["items"],
        json!([])
    );
    b.core.back(settings).unwrap();
    b.wait("settings after back", |b| {
        b.eval(
            "document.title==='Настройки' && document.documentElement.classList.contains('dark')",
        ) == true
    });
    b.click("[data-action=reset]");
    b.wait("reset", |b| {
        b.profile.settings == Settings::from(&Value::Null)
    });
}
