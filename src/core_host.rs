#![cfg(windows)]

use crate::core::{BrowserController, EngineError, EngineHost, TabId};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{
        BeginPaint, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect, RoundRect,
        SetBkMode, SetTextColor, DT_CENTER, DT_SINGLELINE, DT_VCENTER, PAINTSTRUCT, TRANSPARENT,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{DRAWITEMSTRUCT, ODT_BUTTON},
        HiDpi::SetProcessDpiAwarenessContext,
        Input::KeyboardAndMouse::ReleaseCapture,
        WindowsAndMessaging::*,
    },
};

const ID_BACK: usize = 101;
const ID_FORWARD: usize = 102;
const ID_RELOAD: usize = 103;
const ID_NEW_TAB: usize = 104;
const ID_GO: usize = 105;
const ID_CLOSE_TAB: usize = 106;
const ID_MINIMIZE: usize = 107;
const ID_MAXIMIZE: usize = 108;
const ID_CLOSE_WINDOW: usize = 109;
const ID_ADDRESS: usize = 110;
const ID_TAB_BASE: usize = 200;
const ID_BRAND: usize = 112;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn local_app_data() -> Result<PathBuf, String> {
    Ok(PathBuf::from(
        env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not available")?,
    ))
}

fn free_port() -> Result<u16, String> {
    Ok(TcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| e.to_string())?
        .local_addr()
        .map_err(|e| e.to_string())?
        .port())
}

struct Devtools {
    endpoint: String,
    next_id: u64,
}

fn websocket_command(endpoint: &str, payload: &str) -> Result<Vec<u8>, String> {
    let url = endpoint
        .strip_prefix("ws://")
        .ok_or("Only local ws:// DevTools endpoints are supported")?;
    let (authority, path) = url.split_once('/').ok_or("Malformed DevTools endpoint")?;
    let mut stream = TcpStream::connect(authority).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(Duration::from_secs(8)))
        .map_err(|e| e.to_string())?;
    let mut key_bytes = [0u8; 16];
    SystemRandom::new()
        .fill(&mut key_bytes)
        .map_err(|_| "Unable to create WebSocket key")?;
    let key = STANDARD.encode(key_bytes);
    write!(stream, "GET /{path} HTTP/1.1\r\nHost: {authority}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n")
        .map_err(|e| e.to_string())?;
    let mut headers = Vec::new();
    loop {
        let mut byte = [0u8; 1];
        stream.read_exact(&mut byte).map_err(|e| e.to_string())?;
        headers.push(byte[0]);
        if headers.ends_with(b"\r\n\r\n") {
            break;
        }
        if headers.len() > 8192 {
            return Err("WebSocket handshake is too large".into());
        }
    }
    if !headers.starts_with(b"HTTP/1.1 101") {
        return Err("DevTools rejected WebSocket handshake".into());
    }
    let bytes = payload.as_bytes();
    let mut frame = Vec::with_capacity(bytes.len() + 16);
    frame.push(0x81);
    if bytes.len() < 126 {
        frame.push(0x80 | bytes.len() as u8);
    } else if bytes.len() <= u16::MAX as usize {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    }
    let mask = [0x43, 0x69, 0x72, 0x72];
    frame.extend_from_slice(&mask);
    frame.extend(
        bytes
            .iter()
            .enumerate()
            .map(|(i, value)| value ^ mask[i % 4]),
    );
    stream.write_all(&frame).map_err(|e| e.to_string())?;
    loop {
        let mut header = [0u8; 2];
        stream.read_exact(&mut header).map_err(|e| e.to_string())?;
        let opcode = header[0] & 0x0f;
        let masked = header[1] & 0x80 != 0;
        let mut length = (header[1] & 0x7f) as u64;
        if length == 126 {
            let mut value = [0u8; 2];
            stream.read_exact(&mut value).map_err(|e| e.to_string())?;
            length = u16::from_be_bytes(value) as u64;
        } else if length == 127 {
            let mut value = [0u8; 8];
            stream.read_exact(&mut value).map_err(|e| e.to_string())?;
            length = u64::from_be_bytes(value);
        }
        if length > 16 * 1024 * 1024 {
            return Err("DevTools frame is too large".into());
        }
        let mut mask = [0u8; 4];
        if masked {
            stream.read_exact(&mut mask).map_err(|e| e.to_string())?;
        }
        let mut data = vec![0u8; length as usize];
        stream.read_exact(&mut data).map_err(|e| e.to_string())?;
        if masked {
            for (index, value) in data.iter_mut().enumerate() {
                *value ^= mask[index % 4];
            }
        }
        match opcode {
            1 => return Ok(data),
            8 => return Err("DevTools closed WebSocket".into()),
            _ => {}
        }
    }
}

impl Devtools {
    fn discover(port: u16) -> Result<String, String> {
        let address = format!("127.0.0.1:{port}");
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            if let Ok(mut stream) = TcpStream::connect(&address) {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let request = format!(
                    "GET /json/list HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n"
                );
                if stream.write_all(request.as_bytes()).is_ok() {
                    let mut bytes = Vec::new();
                    let mut buffer = [0u8; 4096];
                    let mut expected = None;
                    while let Ok(size) = stream.read(&mut buffer) {
                        if size == 0 {
                            break;
                        }
                        bytes.extend_from_slice(&buffer[..size]);
                        if expected.is_none() {
                            if let Some(header_end) =
                                bytes.windows(4).position(|w| w == b"\r\n\r\n")
                            {
                                let headers = String::from_utf8_lossy(&bytes[..header_end]);
                                expected = headers.lines().find_map(|line| {
                                    line.to_ascii_lowercase()
                                        .strip_prefix("content-length:")?
                                        .trim()
                                        .parse::<usize>()
                                        .ok()
                                });
                            }
                        }
                        if let (Some(header_end), Some(length)) =
                            (bytes.windows(4).position(|w| w == b"\r\n\r\n"), expected)
                        {
                            if bytes.len() >= header_end + 4 + length {
                                break;
                            }
                        }
                    }
                    if let Some(body) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
                        let body = &bytes[body + 4..];
                        if let Ok(items) = serde_json::from_slice::<Vec<Value>>(body) {
                            if let Some(url) = items
                                .iter()
                                .find_map(|item| item["webSocketDebuggerUrl"].as_str())
                            {
                                return Ok(url.to_string());
                            }
                        }
                    }
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        Err("Chromium DevTools endpoint did not become available".into())
    }

    fn command(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let payload = json!({"id": id, "method": method, "params": params}).to_string();
        let response: Value = serde_json::from_slice(&websocket_command(&self.endpoint, &payload)?)
            .map_err(|e| e.to_string())?;
        if let Some(error) = response.get("error") {
            return Err(error.to_string());
        }
        Ok(response["result"].clone())
    }
}

struct ChromiumEngine {
    devtools: Devtools,
}

impl EngineHost for ChromiumEngine {
    fn navigate(&mut self, _tab: TabId, url: &url::Url) -> Result<(), EngineError> {
        self.devtools
            .command("Page.navigate", json!({"url": url.as_str()}))
            .map(|_| ())
            .map_err(EngineError::NavigationFailed)
    }
    fn back(&mut self, _tab: TabId) -> Result<(), EngineError> {
        self.devtools
            .command("Runtime.evaluate", json!({"expression": "history.back()"}))
            .map(|_| ())
            .map_err(EngineError::NavigationFailed)
    }
    fn forward(&mut self, _tab: TabId) -> Result<(), EngineError> {
        self.devtools
            .command(
                "Runtime.evaluate",
                json!({"expression": "history.forward()"}),
            )
            .map(|_| ())
            .map_err(EngineError::NavigationFailed)
    }
    fn reload(&mut self, _tab: TabId) -> Result<(), EngineError> {
        self.devtools
            .command("Page.reload", json!({}))
            .map(|_| ())
            .map_err(EngineError::NavigationFailed)
    }
    fn close(&mut self, _tab: TabId) -> Result<(), EngineError> {
        Ok(())
    }
}

struct CoreState {
    controller: BrowserController<ChromiumEngine>,
    process: Child,
    content: HWND,
    address: HWND,
    tab_buttons: Vec<HWND>,
    tabs_path: PathBuf,
}

fn error_url(message: &str) -> url::Url {
    let escaped = message
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    let encoded = format!(
        "data:text/html,%3Cmeta%20charset=utf-8%3E%3Cbody%20style=font-family:system-ui;padding:48px%3E%3Ch1%3ECirrio%3C/h1%3E%3Cp%3E{escaped}%3C/p%3E%3C/body%3E"
    );
    url::Url::parse(&encoded).unwrap_or_else(|_| url::Url::parse("about:blank").unwrap())
}

fn read_saved_tabs(path: &Path) -> (Vec<url::Url>, usize) {
    let Ok(data) = fs::read(path) else {
        return (Vec::new(), 0);
    };
    let Ok(value) = serde_json::from_slice::<Value>(&data) else {
        return (Vec::new(), 0);
    };
    let tabs = value["tabs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tab| tab["url"].as_str())
        .filter_map(|value| url::Url::parse(value).ok())
        .filter(|value| matches!(value.scheme(), "http" | "https" | "about"))
        .collect::<Vec<_>>();
    let active = value["active"].as_u64().unwrap_or(0) as usize;
    let active = active.min(tabs.len().saturating_sub(1));
    (tabs, active)
}

fn write_saved_tabs(state: &CoreState) {
    let snapshot = state.controller.snapshot();
    let value = json!({
        "active": snapshot.tabs.iter().position(|tab| tab.id == snapshot.active).unwrap_or(0),
        "tabs": snapshot.tabs.iter().map(|tab| json!({
            "url": tab.url.as_str(),
            "title": tab.title,
        })).collect::<Vec<_>>(),
    });
    if let Ok(data) = serde_json::to_vec_pretty(&value) {
        let temporary = state.tabs_path.with_extension("json.part");
        if fs::write(&temporary, data).is_ok() {
            let _ = fs::rename(temporary, &state.tabs_path);
        }
    }
}

unsafe fn text(hwnd: HWND) -> String {
    let length = GetWindowTextLengthW(hwnd);
    let mut buffer = vec![0u16; length as usize + 1];
    let copied = GetWindowTextW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32);
    String::from_utf16_lossy(&buffer[..copied as usize])
}

unsafe fn set_text(hwnd: HWND, value: &str) {
    let value = wide(value);
    SetWindowTextW(hwnd, value.as_ptr());
}

fn color(red: u8, green: u8, blue: u8) -> u32 {
    red as u32 | ((green as u32) << 8) | ((blue as u32) << 16)
}

unsafe fn draw_button(item: &DRAWITEMSTRUCT) {
    let active = item.CtlID >= ID_TAB_BASE as u32 && text(item.hwndItem).starts_with('●');
    let fill = if active {
        color(215, 229, 248)
    } else {
        color(234, 239, 247)
    };
    let brush = CreateSolidBrush(fill);
    RoundRect(
        item.hDC,
        item.rcItem.left,
        item.rcItem.top,
        item.rcItem.right,
        item.rcItem.bottom,
        12,
        12,
    );
    FillRect(item.hDC, &item.rcItem, brush);
    DeleteObject(brush as _);
    SetBkMode(item.hDC, TRANSPARENT as i32);
    SetTextColor(item.hDC, color(27, 38, 59));
    let caption = wide(&text(item.hwndItem));
    let mut rect = item.rcItem;
    DrawTextW(
        item.hDC,
        caption.as_ptr(),
        -1,
        &mut rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
}

unsafe fn paint_frame(hwnd: HWND) {
    let mut paint = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut paint);
    let mut rect = RECT::default();
    GetClientRect(hwnd, &mut rect);
    let brush = CreateSolidBrush(color(244, 247, 252));
    FillRect(dc, &rect, brush);
    DeleteObject(brush as _);
    let title = RECT {
        left: 0,
        top: 0,
        right: rect.right,
        bottom: 40,
    };
    let title_brush = CreateSolidBrush(color(232, 238, 247));
    FillRect(dc, &title, title_brush);
    DeleteObject(title_brush as _);
    let divider = RECT {
        left: 0,
        top: 78,
        right: rect.right,
        bottom: 80,
    };
    let divider_brush = CreateSolidBrush(color(216, 224, 235));
    FillRect(dc, &divider, divider_brush);
    DeleteObject(divider_brush as _);
    EndPaint(hwnd, &paint);
}

unsafe fn layout(hwnd: HWND, state: &CoreState) {
    let mut rect = RECT::default();
    GetClientRect(hwnd, &mut rect);
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    let close_x = (width - 46).max(480);
    let max_x = close_x - 38;
    let min_x = max_x - 38;
    let go_x = (close_x - 98).max(390);
    let _ = MoveWindow(GetDlgItem(hwnd, ID_BRAND as i32), 12, 5, 120, 30, 1);
    let _ = MoveWindow(GetDlgItem(hwnd, ID_MINIMIZE as i32), min_x, 5, 34, 30, 1);
    let _ = MoveWindow(GetDlgItem(hwnd, ID_MAXIMIZE as i32), max_x, 5, 34, 30, 1);
    let _ = MoveWindow(
        GetDlgItem(hwnd, ID_CLOSE_WINDOW as i32),
        close_x,
        5,
        34,
        30,
        1,
    );
    let _ = MoveWindow(state.address, 140, 86, (go_x - 154).max(180), 34, 1);
    let _ = MoveWindow(GetDlgItem(hwnd, ID_BACK as i32), 12, 86, 34, 34, 1);
    let _ = MoveWindow(GetDlgItem(hwnd, ID_FORWARD as i32), 50, 86, 34, 34, 1);
    let _ = MoveWindow(GetDlgItem(hwnd, ID_RELOAD as i32), 88, 86, 34, 34, 1);
    let _ = MoveWindow(GetDlgItem(hwnd, ID_NEW_TAB as i32), 126, 86, 34, 34, 1);
    let _ = MoveWindow(GetDlgItem(hwnd, ID_GO as i32), go_x, 86, 88, 34, 1);
    let _ = MoveWindow(
        GetDlgItem(hwnd, ID_CLOSE_TAB as i32),
        close_x - 88,
        86,
        80,
        34,
        1,
    );
    let _ = SetWindowPos(
        state.content,
        std::ptr::null_mut(),
        0,
        130,
        width,
        (height - 84).max(1),
        SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_NOREDRAW,
    );
    let tab_width = ((width - 24) / state.tab_buttons.len().max(1) as i32).clamp(100, 180);
    for (index, button) in state.tab_buttons.iter().enumerate() {
        let _ = MoveWindow(
            *button,
            12 + index as i32 * tab_width,
            44,
            tab_width - 6,
            32,
            1,
        );
    }
}

unsafe fn sync_tabs(hwnd: HWND, state: &CoreState) {
    let snapshot = state.controller.snapshot();
    for (index, button) in state.tab_buttons.iter().enumerate() {
        if let Some(tab) = snapshot.tabs.get(index) {
            let caption = if tab.id == snapshot.active {
                format!("● {}", tab.title)
            } else {
                format!("{}", tab.title)
            };
            set_text(*button, &caption);
            ShowWindow(*button, SW_SHOW);
        } else {
            ShowWindow(*button, SW_HIDE);
        }
    }
    let _ = hwnd;
}

unsafe fn add_control(
    parent: HWND,
    class: &str,
    caption: &str,
    id: usize,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    style: u32,
    instance: *mut std::ffi::c_void,
) -> HWND {
    let class = wide(class);
    let caption = wide(caption);
    CreateWindowExW(
        0,
        class.as_ptr(),
        caption.as_ptr(),
        style,
        x,
        y,
        width,
        height,
        parent,
        id as *mut _,
        instance,
        std::ptr::null(),
    )
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_ERASEBKGND => return 1,
        WM_LBUTTONDOWN => {
            if ((lparam >> 16) & 0xffff) < 40 {
                ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as usize, 0);
            }
        }
        WM_PAINT => {
            paint_frame(hwnd);
        }
        WM_DRAWITEM => {
            let item = &*(lparam as *const DRAWITEMSTRUCT);
            if item.CtlType == ODT_BUTTON {
                draw_button(item);
                return 1;
            }
        }
        WM_SIZE => {
            if let Some(state) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CoreState).as_mut()
            {
                layout(hwnd, state);
            }
        }
        WM_COMMAND => {
            let id = (wparam & 0xffff) as usize;
            if id == ID_ADDRESS {
                return 0;
            }
            if let Some(state) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CoreState).as_mut()
            {
                let active = state.controller.active();
                let result = match id {
                    ID_GO => {
                        let input = text(state.address);
                        let candidate = if input.contains("://") {
                            input
                        } else {
                            format!("https://{input}")
                        };
                        match url::Url::parse(&candidate) {
                            Ok(url) => {
                                let result = state.controller.navigate(active, url);
                                result.map(|_| ())
                            }
                            Err(error) => state
                                .controller
                                .navigate(
                                    active,
                                    error_url(&format!("Некорректный адрес: {error}")),
                                )
                                .map(|_| ()),
                        }
                    }
                    ID_BACK => state.controller.back(active),
                    ID_FORWARD => state.controller.forward(active),
                    ID_RELOAD => state.controller.reload(active),
                    ID_NEW_TAB => state
                        .controller
                        .new_tab(url::Url::parse("https://cirrio.local/").unwrap())
                        .map(|_| ()),
                    ID_CLOSE_TAB => (|| {
                        let closed = state.controller.close_tab(active)?;
                        if closed {
                            let next = state.controller.active();
                            if let Some(tab) = state
                                .controller
                                .snapshot()
                                .tabs
                                .into_iter()
                                .find(|tab| tab.id == next)
                            {
                                state.controller.navigate(next, tab.url).map(|_| ())?;
                            }
                        }
                        Ok::<(), EngineError>(())
                    })(),
                    ID_MINIMIZE => {
                        ShowWindow(hwnd, SW_MINIMIZE);
                        Ok(())
                    }
                    ID_MAXIMIZE => {
                        ShowWindow(
                            hwnd,
                            if IsZoomed(hwnd) == 0 {
                                SW_MAXIMIZE
                            } else {
                                SW_RESTORE
                            },
                        );
                        Ok(())
                    }
                    ID_CLOSE_WINDOW => {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                        Ok(())
                    }
                    id if id >= ID_TAB_BASE => {
                        let index = id - ID_TAB_BASE;
                        let selected = state
                            .controller
                            .snapshot()
                            .tabs
                            .get(index)
                            .map(|tab| (tab.id, tab.url.clone()));
                        selected
                            .map(|(tab_id, url)| {
                                state.controller.select_tab(tab_id);
                                state.controller.navigate(tab_id, url).map(|_| ())
                            })
                            .unwrap_or_else(|| Ok(()))
                    }
                    _ => Ok(()),
                };
                if result.is_err() {
                    let _ = state.controller.navigate(
                        active,
                        error_url("Страница не ответила. Проверь соединение и повтори попытку."),
                    );
                }
                let current = state.controller.snapshot();
                if let Some(tab) = current.tabs.iter().find(|tab| tab.id == current.active) {
                    set_text(state.address, tab.url.as_str());
                }
                sync_tabs(hwnd, state);
            }
        }
        WM_TIMER => {
            if wparam == 1 {
                if let Some(state) =
                    (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CoreState).as_mut()
                {
                    if state.process.try_wait().ok().flatten().is_some() {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                }
            }
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
        }
        WM_DESTROY => {
            if let Some(state) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CoreState).as_mut()
            {
                write_saved_tabs(state);
                let _ = state.process.kill();
            }
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    }
    0
}

fn find_content_window(pid: u32) -> Option<HWND> {
    struct Search {
        pid: u32,
        result: HWND,
    }
    unsafe extern "system" fn callback(hwnd: HWND, data: LPARAM) -> i32 {
        let search = &mut *(data as *mut Search);
        let mut current = 0;
        GetWindowThreadProcessId(hwnd, &mut current);
        if current == search.pid && IsWindowVisible(hwnd) != 0 {
            search.result = hwnd;
            return 0;
        }
        1
    }
    let mut search = Search {
        pid,
        result: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(callback), &mut search as *mut _ as isize);
    }
    (!search.result.is_null()).then_some(search.result)
}

pub fn start(root: &Path, initial: Option<&str>) -> Result<(), String> {
    unsafe {
        SetProcessDpiAwarenessContext(-4isize as _);
    }
    let engine = root.join("engine").join("chrome.exe");
    if !engine.exists() {
        return Err(format!("Не найден Chromium: {}", engine.display()));
    }
    let profile = local_app_data()?.join("Cirrio").join("CoreProfile");
    fs::create_dir_all(&profile).map_err(|e| e.to_string())?;
    let port = free_port()?;
    let mut process = Command::new(engine)
        .arg(format!("--user-data-dir={}", profile.display()))
        .args([
            "--app=about:blank",
            "--kiosk",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-extensions",
            "--disable-background-networking",
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
        ])
        .arg(format!("--remote-debugging-port={port}"))
        .args((env::var_os("CIRRIO_TEST_NO_SANDBOX").is_some()).then_some("--no-sandbox"))
        .spawn()
        .map_err(|e| e.to_string())?;
    let endpoint = Devtools::discover(port)?;
    let content = find_content_window(process.id()).ok_or("Не найдено окно Chromium")?;
    let tabs_path = profile.join("tabs.json");
    let (saved_tabs, saved_active) = read_saved_tabs(&tabs_path);
    let home = initial
        .filter(|value| !value.starts_with('-'))
        .and_then(|value| url::Url::parse(value).ok())
        .or_else(|| saved_tabs.first().cloned())
        .unwrap_or_else(|| url::Url::parse("about:blank").unwrap());
    let mut controller = BrowserController::new(
        ChromiumEngine {
            devtools: Devtools {
                endpoint,
                next_id: 1,
            },
        },
        home,
    )
    .map_err(|e| format!("Core engine: {e:?}"))?;
    if let Some(history) = env::var_os("CIRRIO_TEST_HISTORY") {
        for value in history.to_string_lossy().split('|') {
            if let Ok(url) = url::Url::parse(value) {
                let active = controller.active();
                if controller
                    .snapshot()
                    .tabs
                    .iter()
                    .find(|tab| tab.id == active)
                    .map(|tab| tab.url.as_str() != url.as_str())
                    .unwrap_or(false)
                {
                    controller
                        .navigate(active, url)
                        .map_err(|e| format!("Core history seed: {e:?}"))?;
                }
            }
        }
    }
    if initial.is_none() {
        for tab in saved_tabs.iter().skip(1) {
            let _ = controller.new_tab(tab.clone());
        }
        if let Some(tab) = controller.snapshot().tabs.get(saved_active) {
            let id = tab.id;
            let url = tab.url.clone();
            controller.select_tab(id);
            let _ = controller.navigate(id, url);
        }
    }

    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = wide("CirrioCoreWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            class.as_ptr(),
            wide("Cirrio").as_ptr(),
            WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1360,
            900,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            let _ = process.kill();
            return Err("Не удалось создать окно Cirrio Core".into());
        }
        let initial_address = state_address(&controller);
        let address = add_control(
            hwnd,
            "EDIT",
            &initial_address,
            ID_ADDRESS,
            140,
            42,
            900,
            34,
            WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL as u32,
            instance,
        );
        for (caption, id, x) in [
            ("‹", ID_BACK, 12),
            ("›", ID_FORWARD, 46),
            ("↻", ID_RELOAD, 80),
            ("+", ID_NEW_TAB, 124),
            ("Перейти", ID_GO, 1050),
            ("Закрыть", ID_CLOSE_TAB, 1145),
        ] {
            add_control(
                hwnd,
                "BUTTON",
                caption,
                id,
                x,
                42,
                if id == ID_GO { 90 } else { 28 },
                34,
                WS_CHILD | WS_VISIBLE | BS_OWNERDRAW as u32,
                instance,
            );
        }
        for (caption, id) in [
            ("Cirrio", ID_BRAND),
            ("−", ID_MINIMIZE),
            ("□", ID_MAXIMIZE),
            ("×", ID_CLOSE_WINDOW),
        ] {
            add_control(
                hwnd,
                "BUTTON",
                caption,
                id,
                0,
                0,
                34,
                30,
                WS_CHILD | WS_VISIBLE | BS_OWNERDRAW as u32,
                instance,
            );
        }
        let mut state = Box::new(CoreState {
            controller,
            process,
            content,
            address,
            tab_buttons: Vec::new(),
            tabs_path,
        });
        for index in 0..8 {
            state.tab_buttons.push(add_control(
                hwnd,
                "BUTTON",
                "Новая вкладка",
                ID_TAB_BASE + index,
                12 + index as i32 * 150,
                6,
                140,
                30,
                WS_CHILD | WS_VISIBLE | BS_OWNERDRAW as u32,
                instance,
            ));
        }
        ShowWindow(content, SW_HIDE);
        SetParent(content, hwnd);
        SetWindowLongPtrW(
            content,
            GWL_STYLE,
            (WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS) as isize,
        );
        SetWindowPos(
            content,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOZORDER
                | SWP_NOACTIVATE
                | SWP_FRAMECHANGED
                | SWP_NOREDRAW,
        );
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *state) as *mut _ as isize);
        ShowWindow(hwnd, SW_SHOW);
        layout(hwnd, &state);
        sync_tabs(hwnd, &state);
        ShowWindow(content, SW_SHOW);
        SetTimer(hwnd, 1, 500, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        drop(state);
    }
    Ok(())
}

fn state_address(controller: &BrowserController<ChromiumEngine>) -> String {
    controller
        .snapshot()
        .tabs
        .iter()
        .find(|tab| tab.id == controller.active())
        .map(|tab| tab.url.as_str().to_string())
        .unwrap_or_else(|| "about:blank".into())
}
