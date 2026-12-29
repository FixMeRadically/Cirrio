#![cfg(windows)]

mod chromium;
mod preferences;
mod profile;
mod protection;
mod vault;
fn private_window() -> bool {
    static PRIVATE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PRIVATE.get_or_init(|| {
        env::args_os()
            .nth(1)
            .is_some_and(|s| s == "--private-session")
    })
}
fn profile_root() -> Result<PathBuf, String> {
    let base = local_app_data()?.join("Cirrio");
    if private_window() {
        let id = env::var("CIRRIO_PRIVATE_OWNER")
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .ok_or("Нет владельца приватного окна")?;
        Ok(base.join(format!("Private-{id}")).join("Session"))
    } else {
        Ok(base.join("CoreProfile"))
    }
}
use chromium::ChromiumEngine;
use cirrio::core::{BrowserController, EngineError};
use profile::{Panel, Profile, Settings};
use serde_json::{json, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::{
        BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, EndPaint, FillRect,
        GetMonitorInfoW, InvalidateRect, MonitorFromWindow, RoundRect, SelectObject, MONITORINFO,
        MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, PS_SOLID,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODT_BUTTON, ODT_MENU},
        Input::KeyboardAndMouse::{EnableWindow, GetFocus, GetKeyState, ReleaseCapture, SetFocus},
        Shell::{DefSubclassProc, SetWindowSubclass},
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
const ID_CLOSE_AT: usize = 117;
const ID_REOPEN: usize = 118;
const ID_NEXT: usize = 119;
const ID_PREVIOUS: usize = 120;
const ID_LAST: usize = 121;
const ID_DUPLICATE: usize = 122;
const ID_LIST: usize = 123;
const ID_DUPLICATE_AT: usize = 124;
const ID_HOME: usize = 125;
const ID_BOOKMARK: usize = 126;
const ID_HISTORY: usize = 127;
const ID_SECURITY: usize = 128;
const ID_MENU: usize = 129;
const ID_FIND: usize = 130;
const ID_QUERY: usize = 131;
const ID_MATCH: usize = 132;
const ID_PREV_MATCH: usize = 133;
const ID_END_FIND: usize = 134;
const ID_ZOOM_IN: usize = 135;
const ID_ZOOM_OUT: usize = 136;
const ID_ZOOM_RESET: usize = 137;
const ID_PRINT: usize = 138;
const ID_MUTE: usize = 139;
const ID_STOP: usize = 140;
const ID_COLLECTION: usize = 141;
const ID_PIN: usize = 142;
const ID_MOVE: usize = 143;
const ID_PRIVATE: usize = 144;
const ID_SAVE_LOGIN: usize = 145;
const ID_FILL_LOGIN: usize = 146;
mod menu;
const ID_COPY_ADDRESS: usize = 151;
const ID_CLOSE_RIGHT: usize = 149;
const ID_CLOSE_OTHERS: usize = 150;
const ID_HARD_RELOAD: usize = 148;
const ID_CLEAR_SITE: usize = 147;
const PICK_FOLDER: u32 = WM_APP + 10;
const PICK_BOOKMARKS: u32 = WM_APP + 11;
const PICK_BACKUP: u32 = WM_APP + 12;
const PICK_RESTORE: u32 = WM_APP + 13;

unsafe fn pick_directory(owner: HWND, purpose: u32) -> windows::core::Result<PathBuf> {
    use windows::core::w;
    use windows::Win32::{Foundation::HWND as Window, System::Com::*, UI::Shell::*};
    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    let result = (|| {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()?
                | FOS_PICKFOLDERS
                | FOS_FORCEFILESYSTEM
                | FOS_DONTADDTORECENT
                | FOS_PATHMUSTEXIST,
        )?;
        dialog.SetTitle(match purpose {
            PICK_BACKUP => w!("Куда сохранить копию профиля Cirrio"),
            PICK_RESTORE => w!("Выбери папку Cirrio-profile-backup"),
            _ => w!("Папка загрузок Cirrio"),
        })?;
        dialog.Show(Some(Window(owner)))?;
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(PathBuf::from(text?))
    })();
    CoUninitialize();
    result
}

unsafe fn pick_file(owner: HWND) -> windows::core::Result<PathBuf> {
    use windows::core::w;
    use windows::Win32::{Foundation::HWND as Window, System::Com::*, UI::Shell::*};
    CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
    let result = (|| {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetOptions(
            dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_DONTADDTORECENT,
        )?;
        dialog.SetTitle(w!("Файл закладок Cirrio"))?;
        dialog.Show(Some(Window(owner)))?;
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(PathBuf::from(text?))
    })();
    CoUninitialize();
    result
}
const CLOSE_WIDTH: i32 = 30;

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
    closing: bool,
    startup: Option<Instant>,
    address: HWND,
    query: HWND,
    tab_buttons: Vec<HWND>,
    tab_count: usize,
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
        r#"<!doctype html><html lang="ru" class="{}"><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{}</title><style>
        {}
        *{{box-sizing:border-box}}
        body{{min-height:100vh;display:grid;place-items:center;padding:32px}}
        main{{width:min(760px,100%);border-radius:26px;padding:36px}}
        .brand{{display:flex;align-items:center;gap:12px;font-size:23px;font-weight:600}}
        .mark{{display:grid;place-items:center;background:var(--ink);color:var(--inverted);width:38px;height:38px;border-radius:14px}}
        h1{{font-size:30px;font-weight:600;letter-spacing:-.03em}}p{{color:var(--soft)}}
        .hint{{padding:16px;border-radius:18px;background:var(--button);overflow-wrap:anywhere;max-height:30vh;overflow:auto}}
        </style></head><body><div class="wall"><div class="fold"></div><div class="pearl"></div><div class="ribbon"></div></div><main class="glass"><div class="brand"><div class="mark">C</div><span>Cirrio</span></div>{}</main></body></html>"#,
        if dark_mode { "dark" } else { "" },
        title,
        include_str!("core_host/wall.css"),
        body
    );
    let encoded = url::form_urlencoded::byte_serialize(html.as_bytes())
        .collect::<String>()
        .replace('+', "%20");
    url::Url::parse(&format!("data:text/html;charset=utf-8,{encoded}")).unwrap()
}

fn new_tab_page(settings: &Settings) -> url::Url {
    Panel::Home.themed(settings.dark_mode).clone()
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
        cirrio::web(value).filter(protection::persistable)
    }
}
fn persist_url(url: &url::Url) -> url::Url {
    cirrio::web(url.as_str())
        .filter(protection::persistable)
        .unwrap_or_else(blank)
}
fn read_saved_tabs(path: &Path, settings: &Settings) -> (Vec<url::Url>, usize, usize) {
    let Ok(data) = fs::read(path) else {
        return (Vec::new(), 0, 0);
    };
    let Ok(value) = serde_json::from_slice::<Value>(&data) else {
        return (Vec::new(), 0, 0);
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
    let pins = (value["pinned"].as_u64().unwrap_or_default() as usize).min(tabs.len());
    (tabs, active, pins)
}

fn write_saved_tabs(state: &CoreState) {
    if private_window() || !state.profile.settings.restore {
        return;
    }
    let snapshot = state.controller.snapshot();
    let value = json!({
        "pinned":state.controller.pinned(),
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
const RESIZE_BORDER: i32 = 8;
unsafe fn select_address(h: HWND) {
    SetFocus(h);
    SendMessageW(h, 0xb1, 0, -1);
}
unsafe fn dark(hwnd: HWND) -> bool {
    !GetPropW(hwnd, wide("CirrioDark").as_ptr()).is_null()
}
fn blend(a: u32, b: u32, n: u32) -> u32 {
    let mix = |i: u32| (((a >> i) & 255) * (100 - n) + ((b >> i) & 255) * n) / 100;
    mix(0) | (mix(8) << 8) | (mix(16) << 16)
}
fn bar_color(night: bool, top: bool) -> u32 {
    match (night, top) {
        (true, true) => color(29, 29, 30),
        (true, false) => color(38, 38, 39),
        (false, true) => color(221, 227, 235),
        (false, false) => color(232, 237, 244),
    }
}
fn field_color(night: bool) -> u32 {
    if night {
        color(27, 27, 28)
    } else {
        color(252, 253, 255)
    }
}
unsafe fn draw_button(item: &DRAWITEMSTRUCT) {
    use windows_sys::Win32::Graphics::Gdi::*;
    let id = item.CtlID as usize;
    let h = item.hwndItem;
    let parent = GetParent(h);
    let night = dark(parent);
    let active = id >= ID_TAB_BASE && GetWindowLongPtrW(h, GWLP_USERDATA) & 1 != 0;
    let pressed = item.itemState & 1 != 0;
    let disabled = item.itemState & 4 != 0;
    let upper = id >= ID_TAB_BASE
        || matches!(
            id,
            ID_BRAND | ID_LIST | ID_MINIMIZE | ID_MAXIMIZE | ID_CLOSE_WINDOW | ID_NEW_TAB
        );
    let mut rect = item.rcItem;
    let (w, height) = (rect.right, rect.bottom);
    if w < 1 || height < 1 {
        return;
    }
    let dc = CreateCompatibleDC(item.hDC);
    let scale = if id >= ID_TAB_BASE || id == ID_BRAND {
        1
    } else {
        3
    };
    let bmp = CreateCompatibleBitmap(item.hDC, w * scale, height * scale);
    if bmp.is_null() || dc.is_null() {
        DeleteObject(bmp);
        DeleteDC(dc);
        return;
    }
    if scale > 1 {
        SetMapMode(dc, MM_ANISOTROPIC);
        SetWindowExtEx(dc, 1, 1, std::ptr::null_mut());
        SetViewportExtEx(dc, scale, scale, std::ptr::null_mut());
    }
    let oldbmp = SelectObject(dc, bmp);
    let inside = matches!(
        id,
        ID_SECURITY | ID_GO | ID_BOOKMARK | ID_MATCH | ID_PREV_MATCH | ID_END_FIND
    );
    let base = if inside {
        field_color(night)
    } else {
        bar_color(night, upper)
    };
    let ink = if night {
        color(242, 242, 240)
    } else {
        color(29, 36, 48)
    };
    let background = CreateSolidBrush(base);
    FillRect(dc, &rect, background);
    DeleteObject(background);
    let hover = GetPropW(h, wide("Hover").as_ptr()) as u32;
    let fill = if id == ID_GO {
        ink
    } else if active || id == ID_BRAND {
        if night {
            color(58, 58, 60)
        } else {
            color(253, 254, 255)
        }
    } else if upper {
        blend(
            base,
            if night { ink } else { color(255, 255, 255) },
            if night { 8 } else { 43 },
        )
    } else {
        base
    };
    let fill = blend(
        fill,
        if id == ID_GO {
            base
        } else if id == ID_CLOSE_WINDOW {
            color(220, 58, 77)
        } else {
            ink
        },
        if pressed {
            30
        } else if id == ID_CLOSE_WINDOW {
            hover * 9
        } else {
            hover * 2
        },
    );
    if upper || hover > 0 || pressed || id == ID_GO {
        let brush = CreateSolidBrush(fill);
        let edge = if upper && !night {
            color(249, 251, 255)
        } else if upper {
            blend(fill, ink, 10)
        } else {
            fill
        };
        let pen = CreatePen(PS_SOLID, 1, edge);
        let ob = SelectObject(dc, brush);
        let op = SelectObject(dc, pen);
        RoundRect(dc, 0, 0, w, height, height, height);
        SelectObject(dc, ob);
        SelectObject(dc, op);
        DeleteObject(brush);
        DeleteObject(pen);
    }
    let label = text(h);
    let glyph = match id {
        ID_BACK => "\u{e72b}",
        ID_FORWARD | ID_GO => "\u{e72a}",
        ID_RELOAD if label == "Остановить" => "\u{e711}",
        ID_RELOAD => "\u{e72c}",
        ID_HOME => "\u{e80f}",
        ID_BOOKMARK if label == "В закладках" => "\u{e735}",
        ID_BOOKMARK => "\u{e734}",
        ID_SECURITY if IsWindowVisible(GetDlgItem(parent, ID_QUERY as i32)) != 0 => "\u{e721}",
        ID_SECURITY if label == "HTTPS" => "\u{e72e}",
        ID_SECURITY if label == "HTTP" => "\u{e7ba}",
        ID_SECURITY => "\u{e774}",
        ID_NEW_TAB => "\u{e710}",
        ID_CLOSE_WINDOW | ID_END_FIND => "\u{e711}",
        ID_MAXIMIZE if IsZoomed(parent) != 0 => "\u{e923}",
        ID_MAXIMIZE => "\u{e922}",
        ID_MINIMIZE => "\u{e921}",
        ID_LIST | ID_MATCH => "\u{e70d}",
        ID_PREV_MATCH => "\u{e70e}",
        ID_DOWNLOADS => "\u{e896}",
        ID_SETTINGS => "\u{e713}",
        ID_MENU => "\u{e712}",
        ID_HISTORY => "\u{e81c}",
        _ => &label,
    };
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(
        dc,
        if disabled {
            blend(base, ink, 35)
        } else if id == ID_GO {
            field_color(night)
        } else if id == ID_SECURITY && label == "HTTP" {
            if night {
                color(255, 181, 99)
            } else {
                color(178, 60, 15)
            }
        } else {
            ink
        },
    );
    let old = SelectObject(dc, SendMessageW(h, WM_GETFONT, 0, 0) as _);
    if pressed {
        rect.top += 2;
        rect.bottom += 2;
    }
    let flags = DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX;
    if id == ID_BRAND && !private_window() {
        let icon = GetClassLongPtrW(parent, GCLP_HICON);
        if icon != 0 {
            DrawIconEx(
                dc,
                10,
                7,
                icon as _,
                24,
                24,
                0,
                std::ptr::null_mut(),
                DI_NORMAL,
            );
            rect.left += 28;
        }
    }
    if id >= ID_TAB_BASE {
        let mut close = rect;
        close.left = w - CLOSE_WIDTH;
        close.right -= 4;
        DrawTextW(dc, wide("×").as_ptr(), -1, &mut close, flags);
        if w > 120 {
            let sym = SelectObject(
                dc,
                SendMessageW(GetDlgItem(parent, ID_HOME as i32), WM_GETFONT, 0, 0) as _,
            );
            let mut symbol = rect;
            symbol.left = 9;
            symbol.right = 35;
            DrawTextW(
                dc,
                wide(if GetWindowLongPtrW(h, GWLP_USERDATA) & 2 != 0 {
                    "\u{e718}"
                } else if label == "Новая вкладка" {
                    "\u{e80a}"
                } else {
                    "\u{e774}"
                })
                .as_ptr(),
                -1,
                &mut symbol,
                flags,
            );
            SelectObject(dc, sym);
            rect.left = 36;
        } else {
            rect.left = 8
        }
        rect.right -= CLOSE_WIDTH;
    }
    DrawTextW(
        dc,
        wide(glyph).as_ptr(),
        -1,
        &mut rect,
        flags | DT_END_ELLIPSIS,
    );
    SelectObject(dc, old);
    if scale == 1 {
        BitBlt(item.hDC, 0, 0, w, height, dc, 0, 0, SRCCOPY);
    } else {
        SetMapMode(dc, MM_TEXT);
        let saved = SaveDC(item.hDC);
        SetStretchBltMode(item.hDC, HALFTONE);
        SetBrushOrgEx(item.hDC, 0, 0, std::ptr::null_mut());
        StretchBlt(
            item.hDC,
            0,
            0,
            w,
            height,
            dc,
            0,
            0,
            w * scale,
            height * scale,
            SRCCOPY,
        );
        RestoreDC(item.hDC, saved);
    }
    SelectObject(dc, oldbmp);
    DeleteObject(bmp);
    DeleteDC(dc);
}

unsafe fn paint_frame(hwnd: HWND) {
    let mut paint = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut paint);
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    let width = r.right;
    let night = dark(hwnd);
    for (top, bottom, col) in [
        (0, 52, bar_color(night, true)),
        (52, r.bottom, bar_color(night, false)),
    ] {
        r.top = top;
        r.bottom = bottom;
        let b = CreateSolidBrush(col);
        FillRect(dc, &r, b);
        DeleteObject(b);
    }
    let b = CreateSolidBrush(field_color(night));
    let p = CreatePen(
        PS_SOLID,
        1,
        if night {
            color(61, 70, 86)
        } else {
            color(255, 255, 255)
        },
    );
    let ob = SelectObject(dc, b);
    let op = SelectObject(dc, p);
    RoundRect(dc, 168, 57, width - 170, 101, 44, 44);
    SelectObject(dc, ob);
    SelectObject(dc, op);
    DeleteObject(b);
    DeleteObject(p);
    EndPaint(hwnd, &paint);
}

unsafe fn layout(hwnd: HWND, state: &mut CoreState) {
    let mut rect = RECT::default();
    GetClientRect(hwnd, &mut rect);
    let w = rect.right;
    let snapshot = state.controller.snapshot();
    let active = snapshot
        .tabs
        .iter()
        .position(|tab| tab.id == snapshot.active)
        .unwrap_or(0);
    let space = (w - 354).max(80);
    let count = snapshot.tabs.len().max(1).min((space / 80) as usize);
    let start = (active + 1).saturating_sub(count);
    let width = (space / count as i32).min(212);
    let finding = IsWindowVisible(state.query) != 0;
    for (id, x, y, size) in [
        (ID_BRAND, 10, 7, 92),
        (ID_MINIMIZE, w - 128, 7, 38),
        (ID_MAXIMIZE, w - 86, 7, 38),
        (ID_CLOSE_WINDOW, w - 44, 7, 38),
        (ID_BACK, 10, 62, 34),
        (ID_FORWARD, 50, 62, 34),
        (ID_RELOAD, 90, 62, 34),
        (ID_HOME, 130, 62, 34),
        (ID_NEW_TAB, 112 + width * count as i32, 7, 38),
        (ID_LIST, w - 183, 7, 38),
        (ID_SECURITY, 176, 62, 34),
        (ID_BOOKMARK, w - 246, 62, 34),
        (ID_GO, w - 210, 62, 34),
        (ID_HISTORY, w - 164, 62, 34),
        (ID_DOWNLOADS, w - 126, 62, 34),
        (ID_SETTINGS, w - 88, 62, 34),
        (ID_MENU, w - 50, 62, 34),
        (ID_PREV_MATCH, w - 278, 62, 34),
        (ID_MATCH, w - 244, 62, 34),
        (ID_END_FIND, w - 210, 62, 34),
    ] {
        let control = GetDlgItem(hwnd, id as i32);
        MoveWindow(control, x, y, size, if y == 7 { 38 } else { 34 }, 1);
        if matches!(
            id,
            ID_PREV_MATCH | ID_MATCH | ID_END_FIND | ID_GO | ID_BOOKMARK
        ) {
            let want = matches!(id, ID_PREV_MATCH | ID_MATCH | ID_END_FIND) == finding;
            ShowWindow(control, if want { SW_SHOWNA } else { SW_HIDE });
        }
    }
    MoveWindow(state.address, 216, 68, (w - 466).max(1), 23, 1);
    MoveWindow(state.query, 216, 68, (w - 500).max(1), 23, 1);
    for (i, &button) in state.tab_buttons.iter().enumerate() {
        if (start..start + count).contains(&i) && i < snapshot.tabs.len() {
            MoveWindow(
                button,
                112 + (i - start) as i32 * width,
                7,
                width - 6,
                38,
                1,
            );
            ShowWindow(button, SW_SHOWNA);
        } else {
            ShowWindow(button, SW_HIDE);
        }
    }
    state
        .controller
        .engine_mut()
        .resize(w, (rect.bottom - BAR_HEIGHT).max(1));
    InvalidateRect(hwnd, std::ptr::null(), 0);
}

unsafe fn sync_tabs(hwnd: HWND, state: &mut CoreState, force: bool) {
    let snapshot = state.controller.snapshot();
    let Some(active) = snapshot.tabs.iter().find(|t| t.id == snapshot.active) else {
        return;
    };
    set_text(
        GetDlgItem(hwnd, ID_RELOAD as i32),
        if active.loading {
            "Остановить"
        } else {
            "Обновить"
        },
    );
    set_text(
        GetDlgItem(hwnd, ID_BOOKMARK as i32),
        if state.profile.marked(&active.url) {
            "В закладках"
        } else {
            "Добавить в закладки"
        },
    );
    set_text(
        GetDlgItem(hwnd, ID_SECURITY as i32),
        match active.url.scheme() {
            "https" => "HTTPS",
            "http" => "HTTP",
            _ => "Страница Cirrio",
        },
    );
    if force || GetFocus() != state.address {
        set_text(state.address, &state_address(&state.controller));
    }
    for (id, enabled) in [(ID_BACK, active.can_back), (ID_FORWARD, active.can_forward)] {
        EnableWindow(GetDlgItem(hwnd, id as i32), enabled as i32);
    }
    if state.tab_buttons.is_empty() {
        for id in [
            ID_BACK,
            ID_FORWARD,
            ID_RELOAD,
            ID_NEW_TAB,
            ID_LIST,
            ID_GO,
            ID_MINIMIZE,
            ID_MAXIMIZE,
            ID_CLOSE_WINDOW,
            ID_ADDRESS,
            ID_BRAND,
            ID_QUERY,
            ID_MENU,
            ID_HOME,
            ID_SECURITY,
            ID_BOOKMARK,
            ID_HISTORY,
            ID_MATCH,
            ID_PREV_MATCH,
            ID_END_FIND,
            ID_SETTINGS,
            ID_DOWNLOADS,
        ] {
            let button = GetDlgItem(hwnd, id as i32);
            if !button.is_null() {
                let font = match id {
                    ID_BRAND => state.brand_font,
                    ID_ADDRESS | ID_QUERY => state.font,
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
        SetWindowSubclass(button, Some(button_proc), 1, 1);
        state.tab_buttons.push(button);
    }
    for (index, &button) in state.tab_buttons.iter().enumerate() {
        if let Some(tab) = snapshot.tabs.get(index) {
            let selected = (tab.id == snapshot.active) as isize
                | (if index < state.controller.pinned() {
                    2
                } else {
                    0
                });
            let changed = SetWindowLongPtrW(button, GWLP_USERDATA, selected) != selected;
            if changed || text(button) != tab.title {
                set_text(button, &tab.title);
                InvalidateRect(button, std::ptr::null(), 0);
            }
        } else {
            ShowWindow(button, SW_HIDE);
        }
    }
    if force || state.tab_count != snapshot.tabs.len() {
        state.tab_count = snapshot.tabs.len();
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
        WM_CTLCOLOREDIT => {
            use windows_sys::Win32::Graphics::Gdi::*;
            let dc = wparam as HDC;
            let bg = field_color(dark(hwnd));
            SetTextColor(
                dc,
                if dark(hwnd) {
                    color(244, 247, 251)
                } else {
                    color(29, 36, 48)
                },
            );
            SetBkColor(dc, bg);
            SetDCBrushColor(dc, bg);
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if let Some(id) = native_shortcut(wparam) {
                PostMessageW(hwnd, WM_COMMAND, id, 0);
                return 0;
            }
            return DefWindowProcW(hwnd, message, wparam, lparam);
        }
        WM_GETMINMAXINFO => {
            let m = &mut *(lparam as *mut MINMAXINFO);
            m.ptMinTrackSize.x = 570;
            m.ptMinTrackSize.y = 320;
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if !monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0 {
                m.ptMaxPosition.x = info.rcWork.left - info.rcMonitor.left;
                m.ptMaxPosition.y = info.rcWork.top - info.rcMonitor.top;
                m.ptMaxSize.x = info.rcWork.right - info.rcWork.left;
                m.ptMaxSize.y = info.rcWork.bottom - info.rcWork.top;
            }
            return 0;
        }
        WM_NCCALCSIZE => {
            // Cirrio paints its own title bar. Removing the default non-client
            // area also removes the white strip above the toolbar.
            return 0;
        }
        WM_NCHITTEST => {
            let x = (lparam as i16) as i32;
            let y = ((lparam >> 16) as i16) as i32;
            let mut r = RECT::default();
            GetWindowRect(hwnd, &mut r);
            if IsZoomed(hwnd) != 0 {
                return if y < r.top + 52 {
                    HTCAPTION as isize
                } else {
                    HTCLIENT as isize
                };
            }
            let left = x < r.left + RESIZE_BORDER;
            let right = x >= r.right - RESIZE_BORDER;
            let top = y < r.top + RESIZE_BORDER;
            let bottom = y >= r.bottom - RESIZE_BORDER;
            return if top && left {
                HTTOPLEFT as isize
            } else if top && right {
                HTTOPRIGHT as isize
            } else if bottom && left {
                HTBOTTOMLEFT as isize
            } else if bottom && right {
                HTBOTTOMRIGHT as isize
            } else if top {
                HTTOP as isize
            } else if bottom {
                HTBOTTOM as isize
            } else if left {
                HTLEFT as isize
            } else if right {
                HTRIGHT as isize
            } else if y < r.top + 52 {
                HTCAPTION as isize
            } else {
                HTCLIENT as isize
            };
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
        WM_MEASUREITEM if lparam != 0 => {
            let m = &mut *(lparam as *mut MEASUREITEMSTRUCT);
            if m.CtlType == ODT_MENU && menu::measure(m) {
                return 1;
            }
        }
        WM_DRAWITEM => {
            let item = &*(lparam as *const DRAWITEMSTRUCT);
            if item.CtlType == ODT_MENU && menu::draw(hwnd, item) {
                return 1;
            }
            if item.CtlType == ODT_BUTTON {
                draw_button(item);
                return 1;
            }
        }
        WM_DPICHANGED if lparam != 0 => {
            let rect = *(lparam as *const RECT);
            let width = rect.right.saturating_sub(rect.left);
            let height = rect.bottom.saturating_sub(rect.top);
            if width > 0 && height > 0 {
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    rect.left,
                    rect.top,
                    width,
                    height,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            return 0;
        }
        WM_SIZE => {
            if let Some(state) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CoreState).as_mut()
            {
                layout(hwnd, state);
            }
        }
        PICK_FOLDER => {
            // Show runs a modal message loop. Don't hold a CoreState reference across it.
            let result = pick_directory(hwnd, PICK_FOLDER);
            if let Some(state) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CoreState).as_mut()
            {
                match result {
                    Ok(dir) => state
                        .profile
                        .choose_folder(state.controller.engine_mut(), dir),
                    Err(e) if e.code().0 as u32 != 0x800704c7 => {
                        MessageBoxW(
                            hwnd,
                            wide(&format!("Не удалось открыть выбор папки. {e}")).as_ptr(),
                            wide("Cirrio").as_ptr(),
                            MB_ICONERROR,
                        );
                    }
                    _ => {}
                }
            }
            return 0;
        }
        PICK_BOOKMARKS => {
            if private_window() {
                return 0;
            }
            let result = pick_file(hwnd);
            if let Some(state) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CoreState).as_mut()
            {
                match result {
                    Ok(path) => state.profile.selected_path(
                        state.controller.engine_mut(),
                        PICK_BOOKMARKS,
                        &path,
                    ),
                    Err(e) if e.code().0 as u32 != 0x800704c7 => {
                        MessageBoxW(
                            hwnd,
                            wide(&format!("Не удалось открыть файл закладок. {e}")).as_ptr(),
                            wide("Cirrio").as_ptr(),
                            MB_ICONERROR,
                        );
                    }
                    _ => {}
                }
            }
            return 0;
        }
        PICK_BACKUP | PICK_RESTORE => {
            if private_window() {
                return 0;
            }
            let result = pick_directory(hwnd, message);
            if message==PICK_RESTORE && result.is_ok() && MessageBoxW(hwnd,
                wide("Добавить закладки, историю и список загрузок из копии и заменить оформление и макет главной страницы? Пароли, разрешения и настройки защиты останутся прежними. Используй только свою копию.").as_ptr(),
                wide("Восстановление профиля Cirrio").as_ptr(), MB_YESNO|MB_DEFBUTTON2|MB_ICONQUESTION)!=IDYES { return 0; }
            if let Some(state) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CoreState).as_mut()
            {
                match result {
                    Ok(dir) => {
                        state
                            .profile
                            .selected_path(state.controller.engine_mut(), message, &dir)
                    }
                    Err(e) if e.code().0 as u32 != 0x800704c7 => {
                        MessageBoxW(
                            hwnd,
                            wide(&format!("Не удалось выбрать папку. {e}")).as_ptr(),
                            wide("Cirrio").as_ptr(),
                            MB_ICONERROR,
                        );
                    }
                    _ => {}
                }
            }
            return 0;
        }
        WM_COMMAND if wparam == ID_PRIVATE => {
            if env::current_exe()
                .and_then(|exe| std::process::Command::new(exe).arg("--private").spawn())
                .is_err()
            {
                MessageBoxW(
                    hwnd,
                    wide("Не удалось создать приватное окно").as_ptr(),
                    wide("Cirrio").as_ptr(),
                    MB_ICONERROR,
                );
            }
            return 0;
        }
        WM_COMMAND if matches!(wparam, ID_SAVE_LOGIN | ID_FILL_LOGIN | ID_CLEAR_SITE) => {
            if let Err(e) = vault::command(hwnd, wparam) {
                MessageBoxW(
                    hwnd,
                    wide(e).as_ptr(),
                    wide("Cirrio").as_ptr(),
                    MB_ICONWARNING,
                );
            }
            return 0;
        }
        WM_COMMAND if wparam == ID_MENU => {
            let rows = menu::ITEMS
                .iter()
                .map(|&(id, label)| menu::Row::new(id, label))
                .collect::<Vec<_>>();
            let mut r = RECT::default();
            GetWindowRect(GetDlgItem(hwnd, ID_MENU as i32), &mut r);
            let chosen = menu::show(hwnd, r.right, r.bottom, true, &rows);
            if chosen > 0 {
                PostMessageW(hwnd, WM_COMMAND, chosen, 0);
            }
            return 0;
        }
        WM_COMMAND if wparam == ID_SECURITY => {
            site_menu(hwnd);
            return 0;
        }
        WM_COMMAND if wparam == ID_LIST => {
            tab_menu(GetDlgItem(hwnd, ID_LIST as i32), -1);
            return 0;
        }
        WM_COMMAND => {
            let id = wparam & 0xffff;
            if id == ID_QUERY && wparam >> 16 == 0x300 {
                if let Some(state) =
                    (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const CoreState).as_ref()
                {
                    state.controller.engine_ref().find(
                        state.controller.active(),
                        &text(state.query),
                        false,
                        false,
                    );
                }
                return 0;
            }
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
                if state.closing {
                    return 0;
                }
                let active = state.controller.active();
                if IsWindowVisible(state.query) != 0
                    && !matches!(id, ID_FIND | ID_MATCH | ID_PREV_MATCH | ID_END_FIND)
                {
                    state.controller.engine_mut().find(active, "", false, false);
                    ShowWindow(state.query, SW_HIDE);
                    ShowWindow(state.address, SW_SHOWNA);
                    layout(hwnd, state);
                }
                let result = match id {
                    ID_PIN => state.controller.toggle_pin(lparam as usize),
                    ID_MOVE => state
                        .controller
                        .move_tab((lparam as usize) >> 16, lparam as usize & 65535),
                    ID_FIND => {
                        ShowWindow(state.address, SW_HIDE);
                        ShowWindow(state.query, SW_SHOWNA);
                        layout(hwnd, state);
                        select_address(state.query);
                        return 0;
                    }
                    ID_MATCH | ID_PREV_MATCH => {
                        state.controller.engine_mut().find(
                            active,
                            &text(state.query),
                            true,
                            id == ID_PREV_MATCH,
                        );
                        SetFocus(state.query);
                        return 0;
                    }
                    ID_END_FIND => {
                        state.controller.engine_mut().find(active, "", false, false);
                        ShowWindow(state.query, SW_HIDE);
                        ShowWindow(state.address, SW_SHOWNA);
                        layout(hwnd, state);
                        state.controller.select_tab(active)
                    }
                    ID_COPY_ADDRESS => {
                        if let Some(url) = state.controller.active_view().map(|tab| tab.url.clone())
                        {
                            menu::copy_url(hwnd, &url);
                        }
                        return 0;
                    }
                    ID_BOOKMARK => {
                        if let Some(t) = state.controller.active_view() {
                            if cirrio::web(t.url.as_str()).is_some() {
                                if let Err(e) = state.profile.bookmark(&t.url, &t.title) {
                                    MessageBoxW(
                                        hwnd,
                                        wide(e).as_ptr(),
                                        wide("Закладки").as_ptr(),
                                        MB_ICONERROR,
                                    );
                                }
                            } else {
                                PostMessageW(hwnd, WM_COMMAND, ID_COLLECTION, 0);
                            }
                        }
                        Ok(())
                    }
                    ID_COLLECTION => state.controller.navigate(
                        active,
                        Panel::Bookmarks
                            .themed(state.profile.settings.dark_mode)
                            .clone(),
                    ),
                    ID_HISTORY => state.controller.navigate(
                        active,
                        Panel::History
                            .themed(state.profile.settings.dark_mode)
                            .clone(),
                    ),
                    ID_ZOOM_IN | ID_ZOOM_OUT | ID_ZOOM_RESET | ID_PRINT | ID_HARD_RELOAD
                    | ID_MUTE | ID_STOP => state.controller.engine_mut().tools(active, id),
                    ID_FOCUS => {
                        select_address(state.address);
                        return 0;
                    }
                    116 => {
                        set_text(state.address, &state_address(&state.controller));
                        SetFocus(hwnd);
                        return 0;
                    }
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
                    ID_RELOAD if state.controller.active_view().is_some_and(|t| t.loading) => {
                        state.controller.engine_mut().tools(active, ID_STOP)
                    }
                    ID_RELOAD => state.controller.reload(active),
                    ID_NEW_TAB => state
                        .controller
                        .new_tab(new_tab_page(&state.profile.settings))
                        .map(|_| ()),
                    ID_CLOSE_TAB => state.controller.close_tab(active).map(|_| ()),
                    ID_CLOSE_RIGHT | ID_CLOSE_OTHERS => state
                        .controller
                        .close_group(lparam as usize, id == ID_CLOSE_RIGHT),
                    ID_CLOSE_AT => state
                        .controller
                        .snapshot()
                        .tabs
                        .get(lparam as usize)
                        .ok_or(EngineError::Unavailable)
                        .and_then(|tab| state.controller.close_tab(tab.id))
                        .map(|_| ()),
                    ID_REOPEN => state.controller.reopen(),
                    ID_NEXT | ID_PREVIOUS => state.controller.cycle(id == ID_PREVIOUS),
                    ID_LAST => state
                        .controller
                        .snapshot()
                        .tabs
                        .last()
                        .ok_or(EngineError::Unavailable)
                        .and_then(|tab| state.controller.select_tab(tab.id)),
                    ID_DUPLICATE_AT => state
                        .controller
                        .snapshot()
                        .tabs
                        .get(lparam as usize)
                        .ok_or(EngineError::Unavailable)
                        .and_then(|tab| state.controller.new_tab(tab.url.clone()))
                        .map(|_| ()),
                    ID_DUPLICATE => state
                        .controller
                        .active_view()
                        .map(|tab| tab.url.clone())
                        .ok_or(EngineError::Unavailable)
                        .and_then(|url| state.controller.new_tab(url))
                        .map(|_| ()),
                    ID_BRAND | ID_HOME => state
                        .controller
                        .navigate(active, new_tab_page(&state.profile.settings)),
                    ID_SETTINGS => state.controller.navigate(
                        active,
                        Panel::Settings
                            .themed(state.profile.settings.dark_mode)
                            .clone(),
                    ),
                    ID_DOWNLOADS => state.controller.navigate(
                        active,
                        Panel::Downloads
                            .themed(state.profile.settings.dark_mode)
                            .clone(),
                    ),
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
                    let background = matches!(id, ID_CLOSE_AT | ID_CLOSE_RIGHT | ID_CLOSE_OTHERS)
                        && active == state.controller.active();
                    sync_tabs(hwnd, state, !background);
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
                    state.controller.engine_mut().finish_closing_tabs();
                    if state.closing {
                        // Closing the native window during GPU initialization can
                        // destroy its surface while the first compositor work is
                        // in flight. Keep pumping CEF, never block the UI thread.
                        if let Some(start) = state.startup {
                            if start.elapsed() < Duration::from_millis(1200) {
                                return 0;
                            }
                            state.startup = None;
                            state.controller.shutdown();
                        }
                        if state.controller.engine_mut().closed() {
                            DestroyWindow(hwnd);
                        }
                        return 0;
                    }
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
                    if dark(hwnd) != state.profile.settings.dark_mode {
                        SetPropW(
                            hwnd,
                            wide("CirrioDark").as_ptr(),
                            state.profile.settings.dark_mode as usize as _,
                        );
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                        for id in (101..=134).chain(200..200 + state.tab_count as i32) {
                            let child = GetDlgItem(hwnd, id);
                            if !child.is_null() {
                                InvalidateRect(child, std::ptr::null(), 0);
                            }
                        }
                    }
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
                    if state.controller.active_view().is_none() {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                }
            }
        }
        WM_CLOSE => {
            if let Some(state) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CoreState).as_mut()
            {
                if !state.closing {
                    state.closing = true;
                    write_saved_tabs(state);
                    state.controller.engine_ref().begin_close();
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
        }
        WM_DESTROY => {
            let ptr = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) as *mut CoreState;
            if !ptr.is_null() {
                let state = Box::from_raw(ptr);
                DeleteObject(state.font);
                DeleteObject(state.symbol_font);
                DeleteObject(state.brand_font);
            }
            cef::quit_message_loop();
        }
        _ => return DefWindowProcW(hwnd, message, wparam, lparam),
    }
    0
}

pub(super) fn shortcut(key: usize, ctrl: bool, shift: bool, alt: bool) -> Option<usize> {
    if alt {
        return match (ctrl, key) {
            (false, 0x25) => Some(ID_BACK),
            (false, 0x27) => Some(ID_FORWARD),
            (false, 0x43) => Some(ID_COPY_ADDRESS),
            (false, 0x44) => Some(ID_FOCUS),
            (false, 0x24) => Some(ID_BRAND),
            _ => None,
        };
    }
    Some(match (ctrl, key) {
        (true, 0x4f) if shift => ID_COLLECTION,
        (true, 0x4e) if shift => ID_PRIVATE,
        (true, 0x4c) if shift => ID_FILL_LOGIN,
        (true, 0x44) => ID_BOOKMARK,
        (true, 0x46) | (false, 0x72) => ID_FIND,
        (true, 0x48) => ID_HISTORY,
        (true, 0x50) => ID_PRINT,
        (true, 0x4d) => ID_MUTE,
        (true, 0xbb | 0x6b) => ID_ZOOM_IN,
        (true, 0xbd | 0x6d) => ID_ZOOM_OUT,
        (true, 0x30 | 0x60) => ID_ZOOM_RESET,
        (true, 0x54) if shift => ID_REOPEN,
        (true, 0x09) if shift => ID_PREVIOUS,
        (true, 0x09 | 0x22) => ID_NEXT,
        (true, 0x21) => ID_PREVIOUS,
        (true, 0x31..=0x38) if !shift => ID_TAB_BASE + key - 0x31,
        (true, 0x39) if !shift => ID_LAST,
        (true, 0x4b) if shift => ID_DUPLICATE,
        (false, 0x75) => ID_FOCUS,
        (true, 0x4c) => ID_FOCUS,
        (true, 0x54) => ID_NEW_TAB,
        (true, 0x57) if shift => ID_CLOSE_WINDOW,
        (true, 0x57 | 0x73) => ID_CLOSE_TAB,
        (true, 0x52) if shift => ID_HARD_RELOAD,
        (true, 0x74) => ID_HARD_RELOAD,
        (true, 0x52) | (false, 0x74) => ID_RELOAD,
        (true, 0x4a) => ID_DOWNLOADS,
        (true, 0xbc) => ID_SETTINGS,
        _ => return None,
    })
}
const ID_FOCUS: usize = 115;
unsafe fn native_shortcut(w: WPARAM) -> Option<usize> {
    shortcut(
        w,
        GetKeyState(0x11) < 0,
        GetKeyState(0x10) < 0,
        GetKeyState(0x12) < 0,
    )
}

unsafe fn site_menu(hwnd: HWND) {
    let state = || {
        (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const CoreState)
            .as_ref()
            .filter(|s| !s.closing)
    };
    let Some(s) = state() else { return };
    let id = s.controller.active();
    let Some((origin, frame)) = s.controller.engine_ref().current_site(id) else {
        let mut r = RECT::default();
        GetWindowRect(GetDlgItem(hwnd, ID_SECURITY as i32), &mut r);
        if menu::show(
            hwnd,
            r.left,
            r.bottom,
            false,
            &[menu::Row::new(ID_SETTINGS, "Настройки Cirrio")],
        ) == ID_SETTINGS
        {
            PostMessageW(hwnd, WM_COMMAND, ID_SETTINGS, 0);
        }
        return;
    };
    let original = cef::CefString::from(&cef::ImplFrame::url(&frame)).to_string();
    let mut name = menu::Row::new(0, origin.clone());
    name.enabled = false;
    let https = origin.starts_with("https://");
    let mut transport = menu::Row::new(
        0,
        if https {
            "Соединение по HTTPS"
        } else {
            "HTTP без шифрования"
        },
    );
    transport.enabled = false;
    let mut rows = vec![
        name,
        transport,
        menu::Row::new(ID_COPY_ADDRESS, "Скопировать адрес"),
        menu::Row::new(
            ID_BOOKMARK,
            if s.controller
                .active_view()
                .is_some_and(|t| s.profile.marked(&t.url))
            {
                "Удалить из закладок"
            } else {
                "Добавить в закладки"
            },
        ),
    ];
    if https && !private_window() {
        rows.push(menu::Row::new(ID_FILL_LOGIN, "Заполнить логин и пароль…"));
    }
    rows.push(menu::Row::new(ID_CLEAR_SITE, "Удалить данные этого сайта…"));
    rows.push(menu::Row::new(ID_SETTINGS, "Настройки и разрешения"));
    let mut r = RECT::default();
    GetWindowRect(GetDlgItem(hwnd, ID_SECURITY as i32), &mut r);
    let choice = menu::show(hwnd, r.left, r.bottom, false, &rows);
    if choice == 0 {
        return;
    }
    let Some((now, current)) = state().and_then(|s| s.controller.engine_ref().current_site(id))
    else {
        return;
    };
    if now == origin && original == cef::CefString::from(&cef::ImplFrame::url(&current)).to_string()
    {
        SendMessageW(hwnd, WM_COMMAND, choice, 0);
    }
}

unsafe fn tab_menu(button: HWND, point: LPARAM) {
    let parent = GetParent(button);
    let target = (GetDlgCtrlID(button) as usize).checked_sub(ID_TAB_BASE);
    let snapshot = || {
        (GetWindowLongPtrW(parent, GWLP_USERDATA) as *const CoreState)
            .as_ref()
            .filter(|s| !s.closing)
            .map(|s| s.controller.snapshot())
    };
    let Some(before) = snapshot() else { return };
    let mut rows = Vec::new();
    if target.is_some() {
        for (id, label) in [
            (ID_NEW_TAB, "Новая вкладка\tCtrl+T"),
            (ID_DUPLICATE_AT, "Дублировать вкладку"),
            (
                ID_PIN,
                if GetWindowLongPtrW(button, GWLP_USERDATA) & 2 != 0 {
                    "Открепить вкладку"
                } else {
                    "Закрепить вкладку"
                },
            ),
            (ID_REOPEN, "Вернуть вкладку\tCtrl+Shift+T"),
            (ID_CLOSE_RIGHT, "Закрыть вкладки справа"),
            (ID_CLOSE_OTHERS, "Закрыть остальные незакреплённые"),
            (ID_CLOSE_AT, "Закрыть вкладку"),
        ] {
            rows.push(menu::Row::new(id, label));
        }
    } else {
        for (i, tab) in before.tabs.iter().enumerate() {
            let label = menu::clean_label(&tab.title);
            let mut row = menu::Row::new(
                ID_TAB_BASE + i,
                if label.trim().is_empty() {
                    "Вкладка"
                } else {
                    &label
                },
            );
            row.checked = tab.id == before.active;
            rows.push(row);
        }
    }
    let mut r = RECT::default();
    GetWindowRect(button, &mut r);
    let (x, y) = if point == -1 {
        (r.left, r.bottom)
    } else {
        (point as i16 as i32, (point >> 16) as i16 as i32)
    };
    let choice = menu::show(parent, x, y, false, &rows);
    if choice == 0 {
        return;
    }
    // The menu pumps messages. Resolve the original tab again after it closes.
    let Some(index) = target.or_else(|| choice.checked_sub(ID_TAB_BASE)) else {
        return;
    };
    let Some(tab) = before.tabs.get(index) else {
        return;
    };
    if let Some(i) = snapshot().and_then(|s| s.tabs.iter().position(|t| t.id == tab.id)) {
        let command = if target.is_some() {
            choice
        } else {
            ID_TAB_BASE + i
        };
        SendMessageW(parent, WM_COMMAND, command, i as isize);
    }
}

unsafe extern "system" fn button_proc(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    tab: usize,
) -> LRESULT {
    if msg == WM_MOUSEMOVE && GetPropW(h, wide("Hover").as_ptr()).is_null() {
        SetTimer(h, 92, 16, None);
    }
    if msg == WM_TIMER && w == 92 {
        let mut p = windows_sys::Win32::Foundation::POINT::default();
        let mut r = RECT::default();
        GetCursorPos(&mut p);
        GetWindowRect(h, &mut r);
        let inside = p.x >= r.left
            && p.x < r.right
            && p.y >= r.top
            && p.y < r.bottom
            && IsWindowVisible(h) != 0;
        let key = wide("Hover");
        let n = GetPropW(h, key.as_ptr()) as usize;
        let next = if inside {
            (n + 2).min(10)
        } else {
            n.saturating_sub(2)
        };
        if next != n {
            SetPropW(h, key.as_ptr(), next as _);
            InvalidateRect(h, std::ptr::null(), 0);
        }
        if next == 0 {
            KillTimer(h, 92);
            RemovePropW(h, key.as_ptr());
        }
        return 0;
    }
    if tab != 0 && msg == WM_CONTEXTMENU {
        tab_menu(h, l);
        return 0;
    }
    if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
        if let Some(id) = native_shortcut(w) {
            PostMessageW(GetParent(h), WM_COMMAND, id, 0);
            return 0;
        }
    }
    if tab != 0
        && matches!(
            msg,
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MBUTTONDOWN | WM_LBUTTONUP | WM_MBUTTONUP
        )
    {
        let x = l as i16 as i32;
        let y = (l >> 16) as i16 as i32;
        let mut rect = RECT::default();
        GetClientRect(h, &mut rect);
        let close = x >= rect.right - CLOSE_WIDTH;
        let middle = matches!(msg, WM_MBUTTONDOWN | WM_MBUTTONUP);
        if matches!(msg, WM_LBUTTONUP | WM_MBUTTONUP) {
            let pressed = RemovePropW(h, wide("CirrioClose").as_ptr()) as usize;
            if pressed != 0 {
                ReleaseCapture();
                if pressed == 1 + middle as usize
                    && (middle || close)
                    && (0..rect.right).contains(&x)
                    && (0..rect.bottom).contains(&y)
                {
                    let index = GetDlgCtrlID(h) as usize - ID_TAB_BASE;
                    SendMessageW(GetParent(h), WM_COMMAND, ID_CLOSE_AT, index as isize);
                }
                return 0;
            }
            if !middle && !RemovePropW(h, wide("Drag").as_ptr()).is_null() {
                ReleaseCapture();
                let parent = GetParent(h);
                let from = GetDlgCtrlID(h) as usize - ID_TAB_BASE;
                let mut p = windows_sys::Win32::Foundation::POINT { x, y };
                windows_sys::Win32::Graphics::Gdi::ClientToScreen(h, &mut p);
                windows_sys::Win32::Graphics::Gdi::ScreenToClient(parent, &mut p);
                let dest = ChildWindowFromPointEx(parent, p, CWP_SKIPINVISIBLE | CWP_SKIPDISABLED);
                let to = GetDlgCtrlID(dest);
                if to >= ID_TAB_BASE as i32 && dest != h {
                    SendMessageW(
                        parent,
                        WM_COMMAND,
                        ID_MOVE,
                        ((from << 16) | (to as usize - ID_TAB_BASE)) as isize,
                    );
                } else if dest == h {
                    SendMessageW(parent, WM_COMMAND, ID_TAB_BASE + from, 0);
                }
                return 0;
            }
        } else if middle || close {
            SetPropW(h, wide("CirrioClose").as_ptr(), (1 + middle as usize) as _);
            windows_sys::Win32::UI::Input::KeyboardAndMouse::SetCapture(h);
            return 0;
        }
    }
    if tab != 0 && matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK) {
        SetPropW(h, wide("Drag").as_ptr(), 1usize as _);
        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetCapture(h);
        return 0;
    }
    if msg == WM_MOUSEMOVE
        && !GetPropW(h, wide("Drag").as_ptr()).is_null()
        && ((l as i16 as i32) < 0 || l as i16 > 60)
    {
        SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_SIZEWE));
    }
    if msg == WM_CAPTURECHANGED {
        RemovePropW(h, wide("Drag").as_ptr());
        RemovePropW(h, wide("CirrioClose").as_ptr());
    }
    DefSubclassProc(h, msg, w, l)
}
unsafe extern "system" fn edit_proc(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    if msg == WM_CONTEXTMENU {
        menu::edit(h, l, _data == 1);
        return 0;
    }
    if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
        let parent = GetParent(h);
        let id = match w {
            13 if _data == 1 => Some(if GetKeyState(0x10) < 0 {
                ID_PREV_MATCH
            } else {
                ID_MATCH
            }),
            27 if _data == 1 => Some(ID_END_FIND),
            13 => Some(ID_GO),
            27 => Some(116),
            _ => native_shortcut(w),
        };
        if let Some(id) = id {
            PostMessageW(parent, WM_COMMAND, id, 0);
            return 0;
        }
    }
    if msg == WM_CHAR && matches!(w, 13 | 27) {
        return 0;
    }
    if _data == 0 && msg == WM_CHAR && w >= 32 && GetKeyState(0x11) >= 0 {
        let result = DefSubclassProc(h, msg, w, l);
        let prefix = text(h);
        let len = prefix.encode_utf16().count();
        let selection = SendMessageW(h, 0xb0, 0, 0) as usize;
        if (2..=256).contains(&len) && selection == (len | (len << 16)) {
            let parent = GetParent(h);
            let suggestion = (GetWindowLongPtrW(parent, GWLP_USERDATA) as *const CoreState)
                .as_ref()
                .and_then(|s| s.profile.suggest(&prefix));
            if let Some(value) = suggestion {
                set_text(h, &value);
                SendMessageW(h, 0xb1, len, -1);
            }
        }
        return result;
    }
    DefSubclassProc(h, msg, w, l)
}

fn start(initial: Option<&str>) -> Result<(), String> {
    let profile = profile_root()?;
    let prefs = Profile::open(&profile).map_err(|e| e.to_string())?;
    protection::initialize();
    let settings = &prefs.settings;
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = wide("CirrioCoreWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hIcon: std::env::current_exe()
                .ok()
                .map(|exe| {
                    LoadImageW(
                        std::ptr::null_mut(),
                        wide(&exe.with_file_name("icon.ico").to_string_lossy()).as_ptr(),
                        IMAGE_ICON,
                        0,
                        0,
                        LR_LOADFROMFILE | LR_DEFAULTSIZE,
                    )
                })
                .unwrap_or_default(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW,
            class.as_ptr(),
            wide(if cfg!(feature = "vault-fixture") {
                "Cirrio · VaultFixture"
            } else if private_window() {
                "Cirrio · Приватное окно"
            } else {
                "Cirrio"
            })
            .as_ptr(),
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
            return Err("Не удалось создать окно Cirrio Core".into());
        }
        let adapter = ChromiumEngine::new(hwnd, &prefs)?;
        let tabs_path = profile.join("tabs.json");
        let (saved_tabs, saved_active, pins) = if settings.restore && !private_window() {
            read_saved_tabs(&tabs_path, settings)
        } else {
            (vec![], 0, 0)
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
                DestroyWindow(hwnd);
                return Err(format!("Core engine: {e:?}"));
            }
        };
        if !saved_tabs.is_empty() {
            for url in saved_tabs.into_iter().skip(1) {
                let _ = controller.new_tab(url);
            }
            for pos in 0..pins {
                let _ = controller.toggle_pin(pos);
            }
            if let Some(url) = external {
                let _ = controller.new_tab(url);
            } else if let Some(tab) = controller.snapshot().tabs.get(saved_active) {
                let _ = controller.select_tab(tab.id);
            }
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
        SetWindowSubclass(address, Some(edit_proc), 1, 0);
        let query = add_control(
            hwnd,
            "EDIT",
            "",
            ID_QUERY,
            WS_CHILD | ES_AUTOHSCROLL as u32,
            instance,
        );
        SetWindowSubclass(query, Some(edit_proc), 1, 1);
        SendMessageW(
            query,
            0x1501,
            1,
            wide("Найти на странице · Enter").as_ptr() as isize,
        );
        SendMessageW(
            address,
            0x1501,
            0,
            wide("Поиск или адрес сайта").as_ptr() as isize,
        );
        for (caption, id) in [
            ("Главная", ID_HOME),
            ("Закладки", ID_BOOKMARK),
            ("История", ID_HISTORY),
            ("Подключение", ID_SECURITY),
            ("Меню", ID_MENU),
            ("Предыдущее", ID_PREV_MATCH),
            ("Следующее", ID_MATCH),
            ("Закрыть поиск", ID_END_FIND),
            ("Назад", ID_BACK),
            ("Вперёд", ID_FORWARD),
            ("Обновить", ID_RELOAD),
            ("Новая вкладка", ID_NEW_TAB),
            ("Список вкладок", ID_LIST),
            ("Настройки", ID_SETTINGS),
            ("Загрузки", ID_DOWNLOADS),
            ("Перейти", ID_GO),
            (
                if private_window() {
                    "Приватно"
                } else {
                    "Cirrio"
                },
                ID_BRAND,
            ),
            ("−", ID_MINIMIZE),
            ("□", ID_MAXIMIZE),
            ("×", ID_CLOSE_WINDOW),
        ] {
            let control = add_control(
                hwnd,
                "BUTTON",
                caption,
                id,
                WS_CHILD | WS_VISIBLE | BS_OWNERDRAW as u32,
                instance,
            );
            SetWindowSubclass(control, Some(button_proc), 1, 0);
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
                if name == "Segoe Fluent Icons" { 4 } else { 5 },
                0,
                wide(name).as_ptr(),
            )
        };
        let mut state = Box::new(CoreState {
            font: font("Segoe UI", -16, 400),
            symbol_font: font("Segoe Fluent Icons", -20, 400),
            brand_font: font("Segoe UI", -18, 700),
            checkpoint: Some(Instant::now()),
            controller,
            closing: false,
            startup: Some(Instant::now()),
            address,
            query,
            tab_buttons: Vec::new(),
            tab_count: 0,
            tabs_path,
            profile: prefs,
        });
        SetPropW(
            hwnd,
            wide("CirrioDark").as_ptr(),
            state.profile.settings.dark_mode as usize as _,
        );
        sync_tabs(hwnd, &mut state, true);
        let focus = state_address(&state.controller).is_empty();
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(state) as isize);
        ShowWindow(hwnd, SW_SHOW);
        SetTimer(hwnd, 1, 50, None);
        if focus {
            select_address(address);
        }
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
