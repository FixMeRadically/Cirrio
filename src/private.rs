use super::*;
use ring::rand::{SecureRandom, SystemRandom};
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn flags(port: u16) -> Vec<String> {
    vec![
        format!("--proxy-server=socks5://127.0.0.1:{port}"),
        "--proxy-bypass-list=<-loopback>".into(),
        "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1".into(),
        "--disable-extensions".into(),
        "--disable-quic".into(),
        "--incognito".into(),
        "--disable-background-networking".into(),
        "--disable-sync".into(),
        "--disable-component-update".into(),
        "--disable-domain-reliability".into(),
        "--disable-breakpad".into(),
        "--disable-background-mode".into(),
        "--force-webrtc-ip-handling-policy=disable_non_proxied_udp".into(),
    ]
}
fn config(bundle: &Path, mode: &str, custom: &str) -> Result<String> {
    let mut lines=format!("SocksPort auto\nSafeSocks 1\nClientOnly 1\nAvoidDiskWrites 1\nLog notice stdout\nDataDirectory state\n__OwningControllerProcess {}\n",std::process::id());
    if mode == "direct" {
        return Ok(lines);
    }
    if !matches!(mode, "obfs4" | "snowflake" | "custom") {
        return Err("Неизвестный транспорт".into());
    }
    let pt = bundle.join("tor/pluggable_transports");
    let bridges = if mode == "custom" {
        if !custom.starts_with("obfs4 ")
            || custom
                .chars()
                .any(|c| c.is_control() || c == '\\' || c == '"')
            || custom.len() > 1024
        {
            return Err("Проверь строку obfs4".into());
        }
        vec![custom.to_owned()]
    } else {
        let cfg: Value = serde_json::from_slice(&fs::read(pt.join("pt_config.json"))?)?;
        serde_json::from_value::<Vec<String>>(cfg["bridges"][mode].clone())?
    };
    let transport = if mode == "custom" { "obfs4" } else { mode };
    lines.push_str(&format!(
        "UseBridges 1\nClientTransportPlugin {transport} exec lyrebird.exe\n"
    ));
    for b in bridges {
        lines.push_str(&format!("Bridge {b}\n"))
    }
    Ok(lines)
}
fn launch(root: &Path, profile: &Path, port: u16, smoke: bool) -> Result<Running> {
    let mut c = browser(root, profile)?;
    c.args(flags(port));
    if smoke {
        c.args([
            "--headless=new",
            "--dump-dom",
            "https://check.torproject.org/api/ip",
        ])
        .stdout(Stdio::piped());
    } else {
        c.arg("https://check.torproject.org/");
    }
    Ok(Running(c.spawn()?))
}
fn connect(root: &Path, dir: &Path, mode: &str, custom: &str, smoke: bool) -> Result<()> {
    let bundle = root.join("bundle");
    let conf = config(&bundle, mode, custom)?;
    let work = dir.join(mode);
    fs::create_dir(&work)?;
    fs::write(work.join("torrc"), conf)?;
    if mode != "direct" {
        fs::copy(
            bundle.join("tor/pluggable_transports/lyrebird.exe"),
            work.join("lyrebird.exe"),
        )?;
    }
    let mut tor = Running(
        Command::new(bundle.join("tor/tor.exe"))
            .current_dir(&work)
            .args(["-f", "torrc"])
            .creation_flags(HIDDEN)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?,
    );
    let stdout = tor.0.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for row in BufReader::new(stdout).split(b'\n').map_while(|r| r.ok()) {
            let line = String::from_utf8_lossy(&row);
            if line.contains("Bootstrapped ") || line.contains("Socks listener listening on port ")
            {
                let _ = tx.send(line.into_owned());
            }
        }
    });
    let mut port = 0u16;
    let mut last = Instant::now();
    let start = last;
    while last.elapsed() < Duration::from_secs(85) && start.elapsed() < Duration::from_secs(300) {
        if cancelled(dir) {
            return Err("Отменено".into());
        }
        if tor.0.try_wait()?.is_some() {
            return Err("Клиент Tor завершился".into());
        }
        if let Ok(line) = rx.recv_timeout(Duration::from_millis(450)) {
            if let Some((_, p)) = line.split_once("Socks listener listening on port ") {
                port = p.split('.').next().unwrap_or("").parse()?;
            }
            if let Some((_, p)) = line.split_once("Bootstrapped ") {
                last = Instant::now();
                let progress: u8 = p.split('%').next().unwrap_or("").parse()?;
                reply(json!({"mode":mode,"progress":progress}))?;
                if progress == 100 && port != 0 {
                    let mut window = launch(root, &dir.join("Private"), port, smoke)?;
                    if smoke {
                        let mut s = String::new();
                        window
                            .0
                            .stdout
                            .take()
                            .unwrap()
                            .take(262144)
                            .read_to_string(&mut s)?;
                        if !s.contains("\"IsTor\":true") && !s.contains("\"IsTor\": true") {
                            return Err("Проверка IsTor не пройдена".into());
                        }
                    }
                    while window.0.try_wait()?.is_none() {
                        if tor.0.try_wait()?.is_some() {
                            return Err("Связь с Tor потеряна".into());
                        }
                        if cancelled(dir) {
                            return Err("Отменено".into());
                        }
                        std::thread::sleep(Duration::from_millis(500))
                    }
                    return Ok(());
                }
            }
        }
    }
    Err("Тайм-аут подключения. Попробуй другой мост.".into())
}
fn cancelled(dir: &Path) -> bool {
    dir.join("cancel").exists()
}
pub fn run(root: &Path, mode: &str, custom: &str, smoke: bool) -> Result<()> {
    let mut nonce = [0u8; 16];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| "Нет источника случайности")?;
    let dir = local()?.join(format!("Private-{:032x}", u128::from_le_bytes(nonce)));
    fs::create_dir_all(&dir)?;
    let _cleanup = Temporary(dir.clone());
    if !smoke {
        let signal = dir.join("cancel");
        std::thread::spawn(move || {
            if read_message().is_ok() {
                let _ = fs::write(signal, []);
            }
        });
    }
    let modes: &[&str] = if mode == "auto" {
        &["obfs4", "snowflake", "direct"]
    } else {
        &[mode]
    };
    let mut err = "Нет подключения".to_string();
    for m in modes {
        if cancelled(&dir) {
            break;
        }
        reply(json!({"mode":m,"progress":0}))?;
        match connect(root, &dir, m, custom, smoke) {
            Ok(()) => return reply(json!({"done":true})),
            Err(e) => {
                err = e.to_string();
                if !err.starts_with("Тайм-аут") {
                    break;
                }
            }
        }
    }
    Err(err.into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_fallback() {
        let args = flags(50000);
        assert_eq!(args[0], "--proxy-server=socks5://127.0.0.1:50000");
        assert!(args.iter().any(|s| s.contains("~NOTFOUND")));
        assert!(args.contains(&"--disable-extensions".into()));
    }
    #[test]
    fn no_injection() {
        assert!(config(Path::new("."), "custom", "obfs4 fake\nSocksPort 9999").is_err());
    }
}
