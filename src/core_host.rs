#![cfg(windows)]

mod chromium;
mod profile;
use chromium::ChromiumEngine;
use cirrio::core::{BrowserController, EngineError};
use profile::{Panel, Profile, Settings};
use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Child,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{
        BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
        FillRect, InvalidateRect, RoundRect, SelectObject, SetBkMode, SetTextColor, DT_CENTER,
        DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, PAINTSTRUCT, PS_SOLID,
        TRANSPARENT,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{DRAWITEMSTRUCT, ODT_BUTTON},
        HiDpi::SetProcessDpiAwarenessContext,
        Input::KeyboardAndMouse::{EnableWindow, GetFocus, GetKeyState, ReleaseCapture, SetFocus},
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
const ID_SETTINGS: usize = 113;
const ID_DOWNLOADS: usize = 114;

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn local_app_data() -> Result<PathBuf, String> {
    Ok(PathBuf::from(
        env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not available")?,
    ))
}

struct CoreState {
    controller: BrowserController<ChromiumEngine>,
    process: Child,
    content: HWND,
    address: HWND,
    tab_buttons: Vec<HWND>,
    tabs_path: PathBuf,
    profile: Profile,
    font: *mut std::ffi::c_void,
    symbol_font: *mut std::ffi::c_void,
    brand_font: *mut std::ffi::c_void,
    checkpoint: Option<Instant>,
}

fn blank() -> url::Url {
    url::Url::parse("about:blank").unwrap()
}

fn html_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn cirrio_page(title: &str, body: &str, dark_mode: bool) -> url::Url {
    let html = format!(
        r#"<!doctype html><html lang="ru" class="{}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{}</title><style>
        :root{{color-scheme:light;--ink:#202b3b;--muted:#6d7888;--panel:rgba(255,255,255,.82);--line:#d8dfe8;--accent:#202b3b;--page:#e0e5ec;--field:#fff}}
        :root.dark{{color-scheme:dark;--ink:#edf2f8;--muted:#aab5c4;--panel:rgba(29,36,48,.9);--line:#3d4859;--accent:#f0f4f8;--page:#151b24;--field:#252e3b}}
        :root.dark body{{background:radial-gradient(circle at 75% 18%,#35445c,var(--page))}} :root.dark .card,:root.dark .hint{{background:var(--field)}} :root.dark main{{border-color:var(--line)}} :root.dark .mark{{background:#edf2f8;color:#202b3b}} :root.dark .pill{{background:#edf2f8;color:#202b3b}} :root.dark code{{background:#313b49}}
        *{{box-sizing:border-box}} body{{margin:0;min-height:100vh;font:16px "Segoe UI",system-ui,sans-serif;color:var(--ink);background:radial-gradient(circle at 75% 18%,#fff 0,#eef2f7 42%,var(--page) 100%);display:flex;align-items:center;justify-content:center;padding:32px}}
        main{{width:min(920px,100%);background:var(--panel);border:1px solid rgba(255,255,255,.9);border-radius:28px;padding:42px;box-shadow:0 24px 70px rgba(32,43,59,.16);backdrop-filter:blur(18px)}}
        .brand{{display:flex;align-items:center;gap:14px;color:var(--ink);font-size:28px;font-weight:700;letter-spacing:-.03em}} .mark{{width:48px;height:48px;border-radius:16px;background:#202b3b;color:white;display:grid;place-items:center;font-size:30px;font-weight:700}}
        h1{{font-size:34px;margin:28px 0 10px;letter-spacing:-.04em}} p{{color:var(--muted);line-height:1.55;margin:8px 0}} .hint{{margin-top:22px;padding:18px 20px;border:1px solid var(--line);border-radius:18px;background:rgba(255,255,255,.66)}}
        .grid{{display:grid;grid-template-columns:repeat(auto-fit,minmax(210px,1fr));gap:14px;margin-top:26px}} .card{{padding:20px;border:1px solid var(--line);border-radius:18px;background:rgba(255,255,255,.68)}} .card b{{display:block;margin-bottom:7px}} .pill{{display:inline-block;margin-top:20px;padding:12px 17px;border-radius:14px;background:var(--accent);color:white;text-decoration:none}}
        code{{font-family:ui-monospace,Consolas,monospace;background:#edf1f5;border-radius:8px;padding:3px 6px;word-break:break-word}} .card a{{margin-right:8px;margin-bottom:8px}} .status{{color:var(--muted);font-size:14px}}
        </style></head><body><main><div class="brand"><div class="mark">C</div><span>Cirrio</span></div>{}</main></body></html>"#,
        if dark_mode { "dark" } else { "" },
        title,
        body
    );
    let encoded = url::form_urlencoded::byte_serialize(html.as_bytes())
        .collect::<String>()
        .replace('+', "%20");
    url::Url::parse(&format!("data:text/html;charset=utf-8,{encoded}")).unwrap()
}

fn new_tab_page(settings: &Settings) -> url::Url {
    cirrio_page(
        "Новая вкладка",
        "<h1>Новая вкладка</h1><p>Введи адрес или запрос в строке сверху.</p><div class=grid><div class=card><b>Поиск</b><p>Ctrl + L переводит фокус в адресную строку.</p></div><div class=card><b>Загрузки</b><p>Нажми ↓ на панели, чтобы найти файл или отменить загрузку.</p></div><div class=card><b>Настройки</b><p>Нажми ⚙, чтобы выбрать поиск, тему и режим запуска.</p></div></div>",
        settings.dark_mode,
    )
}

fn error_page(input: &str, reason: &str, settings: &Settings) -> url::Url {
    cirrio_page(
        "Ошибка Cirrio",
        &format!(
            "<h1>Не удалось открыть страницу</h1><p>{}</p><div class=hint>Запрос <code>{}</code></div><p>Проверь адрес или введи поисковый запрос.</p>",
            html_escape(reason),
            html_escape(input)
        ),
        settings.dark_mode,
    )
}

fn restore_url(value: &str, settings: &Settings) -> Option<url::Url> {
    if value == "about:blank" {
        Some(new_tab_page(settings))
    } else {
        cirrio::web(value)
    }
}
fn persist_url(url: &url::Url) -> url::Url {
    cirrio::web(url.as_str()).unwrap_or_else(blank)
}
fn read_saved_tabs(path: &Path, settings: &Settings) -> (Vec<url::Url>, usize) {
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
        .filter_map(|url| restore_url(url, settings))
        .collect::<Vec<_>>();
    let active = value["active"].as_u64().unwrap_or(0) as usize;
    let active = active.min(tabs.len().saturating_sub(1));
    (tabs, active)
}

fn write_saved_tabs(state: &CoreState) {
    if !state.profile.settings.restore {
        return;
    }
    let snapshot = state.controller.snapshot();
    if snapshot.tabs.is_empty() {
        return;
    }
    let value = json!({
        "active": snapshot.tabs.iter().position(|tab| tab.id == snapshot.active).unwrap_or(0),
        "tabs": snapshot.tabs.iter().map(|tab| json!({
            "url": persist_url(&tab.url).as_str(),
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
    if text(hwnd) == value {
        return;
    }
    let value = wide(value);
    SetWindowTextW(hwnd, value.as_ptr());
}

fn color(red: u8, green: u8, blue: u8) -> u32 {
    red as u32 | ((green as u32) << 8) | ((blue as u32) << 16)
}

const BAR_HEIGHT: i32 = 106;
unsafe fn select_address(h: HWND) {
    SetFocus(h);
    SendMessageW(h, 0xb1, 0, -1);
}
unsafe fn draw_button(item: &DRAWITEMSTRUCT) {
    let dc = item.hDC;
    let id = item.CtlID as usize;
    let active = id >= ID_TAB_BASE && GetWindowLongPtrW(item.hwndItem, GWLP_USERDATA) == 1;
    let down = item.itemState & 1 != 0;
    let disabled = item.itemState & 4 != 0;
    let top = !matches!(id, ID_BACK | ID_FORWARD | ID_RELOAD | ID_GO);
    let base = if top {
        color(223, 228, 235)
    } else {
        color(239, 242, 246)
    };
    let background = CreateSolidBrush(base);
    FillRect(dc, &item.rcItem, background);
    DeleteObject(background);
    let fill = match id {
        ID_CLOSE_WINDOW if down => color(184, 52, 68),
        _ if down => color(199, 210, 224),
        ID_GO => color(32, 43, 59),
        _ if active => color(255, 255, 255),
        _ if top => color(237, 241, 246),
        _ => color(250, 252, 254),
    };
    let brush = CreateSolidBrush(fill);
    let pen = CreatePen(
        PS_SOLID,
        1,
        if id == ID_GO {
            fill
        } else {
            color(255, 255, 255)
        },
    );
    let old_brush = SelectObject(dc, brush);
    let old_pen = SelectObject(dc, pen);
    let mut rect = item.rcItem;
    RoundRect(dc, 0, 0, rect.right, rect.bottom, rect.bottom, rect.bottom);
    SelectObject(dc, old_brush);
    SelectObject(dc, old_pen);
    DeleteObject(brush);
    DeleteObject(pen);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(
        dc,
        if disabled {
            color(162, 171, 184)
        } else if id == ID_GO || (id == ID_CLOSE_WINDOW && down) {
            color(255, 255, 255)
        } else {
            color(32, 43, 59)
        },
    );
    let caption = wide(&text(item.hwndItem));
    if id >= ID_TAB_BASE {
        rect.left += 10;
        rect.right -= 10;
    }
    let font = SendMessageW(item.hwndItem, WM_GETFONT, 0, 0);
    let old = SelectObject(dc, font as _);
    DrawTextW(
        dc,
        caption.as_ptr(),
        -1,
        &mut rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
    SelectObject(dc, old);
}

unsafe fn paint_frame(hwnd: HWND) {
    let mut paint = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut paint);
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    let width = r.right;
    for (top, bottom, col) in [
        (0, 52, color(223, 228, 235)),
        (52, r.bottom, color(239, 242, 246)),
    ] {
        r.top = top;
        r.bottom = bottom;
        let b = CreateSolidBrush(col);
        FillRect(dc, &r, b);
        DeleteObject(b);
    }
    let b = CreateSolidBrush(color(255, 255, 255));
    let p = CreatePen(PS_SOLID, 1, color(216, 223, 232));
    let ob = SelectObject(dc, b);
    let op = SelectObject(dc, p);
    RoundRect(dc, 140, 59, width - 10, 99, 40, 40);
    SelectObject(dc, ob);
    SelectObject(dc, op);
    DeleteObject(b);
    DeleteObject(p);
    EndPaint(hwnd, &paint);
}

unsafe fn layout(hwnd: HWND, state: &CoreState) {
    let mut rect = RECT::default();
    GetClientRect(hwnd, &mut rect);
    let w = rect.right;
    let count = state.controller.snapshot().tabs.len().max(1) as i32;
    let width = ((w - 365) / count).clamp(1, 212);
    for (id, x, y, size) in [
        (ID_BRAND, 10, 9, 92),
        (ID_MINIMIZE, w - 128, 9, 34),
        (ID_MAXIMIZE, w - 86, 9, 34),
        (ID_CLOSE_WINDOW, w - 44, 9, 34),
        (ID_BACK, 10, 62, 34),
        (ID_FORWARD, 52, 62, 34),
        (ID_RELOAD, 94, 62, 34),
        (ID_NEW_TAB, 126, 62, 30),
        (ID_CLOSE_TAB, 160, 62, 30),
        (ID_SETTINGS, 194, 62, 30),
        (ID_DOWNLOADS, 228, 62, 30),
        (ID_GO, w - 47, 62, 34),
    ] {
        MoveWindow(GetDlgItem(hwnd, id as i32), x, y, size, 34, 1);
    }
    MoveWindow(state.address, 264, 68, (w - 322).max(1), 23, 1);
    for (i, &button) in state.tab_buttons.iter().take(count as usize).enumerate() {
        MoveWindow(button, 112 + i as i32 * width, 9, (width - 6).max(1), 34, 1);
    }
    SetWindowPos(
        state.content,
        std::ptr::null_mut(),
        0,
        BAR_HEIGHT,
        w,
        (rect.bottom - BAR_HEIGHT).max(1),
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
    InvalidateRect(hwnd, std::ptr::null(), 0);
}

unsafe fn sync_tabs(hwnd: HWND, state: &mut CoreState, force: bool) {
    let snapshot = state.controller.snapshot();
    let Some(active) = snapshot.tabs.iter().find(|t| t.id == snapshot.active) else {
        return;
    };
    if force || GetFocus() != state.address {
        set_text(state.address, &state_address(&state.controller));
    }
    for (id, enabled) in [
        (ID_BACK, active.can_back),
        (ID_FORWARD, active.can_forward),
        (ID_CLOSE_TAB, snapshot.tabs.len() > 1),
    ] {
        EnableWindow(GetDlgItem(hwnd, id as i32), enabled as i32);
    }
    if state.tab_buttons.is_empty() {
        for id in [
            ID_BACK,
            ID_FORWARD,
            ID_RELOAD,
            ID_NEW_TAB,
            ID_GO,
            ID_CLOSE_TAB,
            ID_MINIMIZE,
            ID_MAXIMIZE,
            ID_CLOSE_WINDOW,
            ID_ADDRESS,
            ID_BRAND,
            ID_SETTINGS,
            ID_DOWNLOADS,
        ] {
            let button = GetDlgItem(hwnd, id as i32);
            if !button.is_null() {
                let font = match id {
                    ID_BRAND => state.brand_font,
                    ID_ADDRESS => state.font,
                    _ => state.symbol_font,
                };
                SendMessageW(button, WM_SETFONT, font as usize, 0);
            }
        }
    }
    while state.tab_buttons.len() < snapshot.tabs.len() {
        let index = state.tab_buttons.len();
        let button = add_control(
            hwnd,
            "BUTTON",
            "",
            ID_TAB_BASE + index,
            WS_CHILD | BS_OWNERDRAW as u32,
            GetModuleHandleW(std::ptr::null()),
        );
        SendMessageW(button, WM_SETFONT, state.font as usize, 0);
        state.tab_buttons.push(button);
    }
    for (index, &button) in state.tab_buttons.iter().enumerate() {
        if let Some(tab) = snapshot.tabs.get(index) {
            let selected = (tab.id == snapshot.active) as isize;
            let changed = SetWindowLongPtrW(button, GWLP_USERDATA, selected) != selected;
            if changed || text(button) != tab.title {
                set_text(button, &tab.title);
                InvalidateRect(button, std::ptr::null(), 0);
            }
            if IsWindowVisible(button) == 0 {
                ShowWindow(button, SW_SHOWNA);
            }
        } else {
            ShowWindow(button, SW_HIDE);
        }
    }
    if force {
        layout(hwnd, state);
    }
}

unsafe fn add_control(
    parent: HWND,
    class: &str,
    caption: &str,
    id: usize,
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
        0,
        0,
        0,
        0,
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
        WM_GETMINMAXINFO => {
            let m = &mut *(lparam as *mut MINMAXINFO);
            m.ptMinTrackSize.x = 570;
            m.ptMinTrackSize.y = 320;
        }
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
            let id = wparam & 0xffff;
            if id == ID_ADDRESS || (wparam >> 16) != 0 {
                return 0;
            }
            match id {
                ID_MINIMIZE => {
                    ShowWindow(hwnd, SW_MINIMIZE);
                    return 0;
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
                    return 0;
                }
                ID_CLOSE_WINDOW => {
                    PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    return 0;
                }
                _ => {}
            }
            if let Some(state) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CoreState).as_mut()
            {
                let active = state.controller.active();
                let result = match id {
                    ID_GO => {
                        SetFocus(hwnd);
                        let input = text(state.address);
                        match cirrio::address(&input, state.profile.settings.search_engine)
                            .and_then(|s| cirrio::web(&s))
                        {
                            Some(url) => state.controller.navigate(active, url),
                            None => state.controller.navigate(
                                active,
                                error_page(
                                    &input,
                                    if input.trim().is_empty() {
                                        "Введи адрес или поисковый запрос"
                                    } else {
                                        "Адрес использует неподдерживаемую схему"
                                    },
                                    &state.profile.settings,
                                ),
                            ),
                        }
                    }
                    ID_BACK => state.controller.back(active),
                    ID_FORWARD => state.controller.forward(active),
                    ID_RELOAD => state.controller.reload(active),
                    ID_NEW_TAB => state
                        .controller
                        .new_tab(new_tab_page(&state.profile.settings))
                        .map(|_| ()),
                    ID_CLOSE_TAB => state.controller.close_tab(active).map(|_| ()),
                    ID_SETTINGS => state
                        .controller
                        .navigate(active, Panel::Settings.url().clone()),
                    ID_DOWNLOADS => state
                        .controller
                        .navigate(active, Panel::Downloads.url().clone()),
                    id if id >= ID_TAB_BASE => state
                        .controller
                        .snapshot()
                        .tabs
                        .get(id - ID_TAB_BASE)
                        .ok_or(EngineError::Unavailable)
                        .and_then(|tab| state.controller.select_tab(tab.id)),
                    _ => return 0,
                };
                if result.is_err() {
                    SetFocus(hwnd);
                }
                if result.is_ok() {
                    state.checkpoint.get_or_insert_with(Instant::now);
                }
                if id != ID_GO || result.is_err() {
                    sync_tabs(hwnd, state, true);
                }
                if id == ID_NEW_TAB {
                    select_address(state.address);
                }
            }
        }
        WM_TIMER => {
            if wparam == 1 {
                if let Some(state) =
                    (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CoreState).as_mut()
                {
                    let before = state.controller.active();
                    if state.controller.poll() {
                        let active = state.controller.active();
                        sync_tabs(hwnd, state, active != before);
                        state.checkpoint.get_or_insert_with(Instant::now);
                    }
                    let active = state.controller.active();
                    let panel = state
                        .controller
                        .active_view()
                        .and_then(|tab| Panel::identify(&tab.url));
                    let restore = state.profile.settings.restore;
                    state
                        .controller
                        .engine_mut()
                        .sync_profile(active, panel, &mut state.profile);
                    if !restore && state.profile.settings.restore {
                        state.checkpoint = Some(Instant::now())
                    }
                    if state
                        .checkpoint
                        .is_some_and(|t| t.elapsed() >= Duration::from_millis(650))
                    {
                        write_saved_tabs(state);
                        state.checkpoint = None;
                    }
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
                state.controller.shutdown();
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let start = Instant::now();
                while matches!(state.process.try_wait(), Ok(None))
                    && start.elapsed() < Duration::from_secs(2)
                {
                    thread::sleep(Duration::from_millis(25));
                }
                if matches!(state.process.try_wait(), Ok(None)) {
                    let _ = state.process.kill();
                }
                let _ = state.process.wait();
                DeleteObject(state.font);
                DeleteObject(state.symbol_font);
                DeleteObject(state.brand_font);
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
        let mut class = [0u16; 64];
        if current == search.pid && IsWindowVisible(hwnd) != 0 && {
            let count = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
            String::from_utf16_lossy(&class[..count as usize]) == "Chrome_WidgetWin_1"
        } {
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
    let prefs = Profile::open(&profile).map_err(|e| e.to_string())?;
    let settings = &prefs.settings;
    let (mut process, adapter) = ChromiumEngine::launch(&engine, &profile, &prefs)?;
    let start = Instant::now();
    let content = loop {
        if let Some(window) = find_content_window(process.id()) {
            break window;
        }
        if start.elapsed() > Duration::from_secs(8) {
            let _ = process.kill();
            let _ = process.wait();
            return Err("Не найдено окно Chromium".into());
        }
        thread::sleep(Duration::from_millis(40));
    };
    let tabs_path = profile.join("tabs.json");
    let (saved_tabs, saved_active) = if settings.restore {
        read_saved_tabs(&tabs_path, settings)
    } else {
        (vec![], 0)
    };
    let external = initial.and_then(cirrio::web);
    let home = saved_tabs
        .first()
        .cloned()
        .or_else(|| external.clone())
        .unwrap_or_else(|| new_tab_page(settings));
    let mut controller = match BrowserController::new(adapter, home) {
        Ok(c) => c,
        Err(e) => {
            let _ = process.kill();
            let _ = process.wait();
            return Err(format!("Core engine: {e:?}"));
        }
    };
    if !saved_tabs.is_empty() {
        for url in saved_tabs.into_iter().skip(1) {
            let _ = controller.new_tab(url);
        }
        if let Some(url) = external {
            let _ = controller.new_tab(url);
        } else if let Some(tab) = controller.snapshot().tabs.get(saved_active) {
            let _ = controller.select_tab(tab.id);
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
            34,
            34,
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
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            instance,
        );
        for (caption, id) in [
            ("←", ID_BACK),
            ("→", ID_FORWARD),
            ("↻", ID_RELOAD),
            ("+", ID_NEW_TAB),
            ("×", ID_CLOSE_TAB),
            ("⚙", ID_SETTINGS),
            ("↓", ID_DOWNLOADS),
            ("→", ID_GO),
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
                WS_CHILD | WS_VISIBLE | BS_OWNERDRAW as u32,
                instance,
            );
        }
        let font = |name: &str, height, weight| {
            CreateFontW(
                height,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                5,
                0,
                wide(name).as_ptr(),
            )
        };
        let mut state = Box::new(CoreState {
            font: font("Segoe UI", -16, 400),
            symbol_font: font("Segoe UI Symbol", -22, 400),
            brand_font: font("Segoe UI", -19, 700),
            checkpoint: Some(Instant::now()),
            controller,
            process,
            content,
            address,
            tab_buttons: Vec::new(),
            tabs_path,
            profile: prefs,
        });
        ShowWindow(content, SW_HIDE);
        SetWindowLongPtrW(
            content,
            GWL_STYLE,
            (WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS) as isize,
        );
        SetParent(content, hwnd);
        if GetParent(content) != hwnd {
            state.controller.shutdown();
            let _ = state.process.kill();
            let _ = state.process.wait();
            DestroyWindow(hwnd);
            return Err("Не удалось подключить окно Chromium".into());
        }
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
        sync_tabs(hwnd, &mut state, true);
        ShowWindow(hwnd, SW_SHOW);
        ShowWindow(content, SW_SHOW);
        SetTimer(hwnd, 1, 80, None);
        if state_address(&state.controller).is_empty() {
            select_address(address);
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            if message.message == WM_KEYDOWN {
                let ctrl = GetKeyState(0x11) < 0;
                match (ctrl, message.wParam) {
                    (true, 0x4c) => {
                        select_address(address);
                        continue;
                    }
                    (false, 0x1b) if message.hwnd == address => {
                        set_text(address, &state_address(&state.controller));
                        SetFocus(hwnd);
                        continue;
                    }
                    (false, 0x0d) if message.hwnd == address => {
                        SendMessageW(hwnd, WM_COMMAND, ID_GO, 0);
                        continue;
                    }
                    (true, 0x54) => {
                        SendMessageW(hwnd, WM_COMMAND, ID_NEW_TAB, 0);
                        continue;
                    }
                    (true, 0x57) => {
                        SendMessageW(hwnd, WM_COMMAND, ID_CLOSE_TAB, 0);
                        continue;
                    }
                    (true, 0x52) | (false, 0x74) => {
                        SendMessageW(hwnd, WM_COMMAND, ID_RELOAD, 0);
                        continue;
                    }
                    _ => {}
                }
            }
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
        .filter(|tab| tab.url.scheme() != "about" && tab.url.scheme() != "data")
        .map(|tab| tab.url.to_string())
        .unwrap_or_default()
}
