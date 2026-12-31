use crate::preferences::Settings;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODT_MENU},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::*,
    },
};
#[allow(dead_code)]
#[path = "../../../src/core_host/commands.rs"]
mod commands;
use commands::*;
#[path = "../../../src/core_host/menu.rs"]
mod menu;
fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}
fn color(red: u8, green: u8, blue: u8) -> u32 {
    red as u32 | ((green as u32) << 8) | ((blue as u32) << 16)
}
fn blend(a: u32, b: u32, n: u32) -> u32 {
    let mix = |i: u32| (((a >> i) & 255) * (100 - n) + ((b >> i) & 255) * n) / 100;
    mix(0) | (mix(8) << 8) | (mix(16) << 16)
}

thread_local! { static DARK:std::cell::Cell<bool>=const{std::cell::Cell::new(false)}; }
fn dark(_: HWND) -> bool {
    DARK.get()
}
unsafe extern "system" fn paint(
    h: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if w == 0 && l != 0 {
        match msg {
            WM_MEASUREITEM => {
                let m = &mut *(l as *mut MEASUREITEMSTRUCT);
                if m.CtlType == ODT_MENU && menu::measure(m) {
                    return 1;
                }
            }
            WM_DRAWITEM => {
                let item = &*(l as *const DRAWITEMSTRUCT);
                if item.CtlType == ODT_MENU && menu::draw(h, item) {
                    return 1;
                }
            }
            _ => {}
        }
    }
    DefSubclassProc(h, msg, w, l)
}
/// # Safety
/// Caller passes a live HWND owned by the UI thread and a unique Message.
/// Web pages cannot choose the owner, message type, or a command.
#[no_mangle]
pub unsafe extern "C" fn cirrio_popup_v1(input: *mut crate::Message) -> u32 {
    let Some(m) = input.as_ref() else { return 0 };
    let owner = m.id as HWND;
    if owner.is_null() || GetForegroundWindow() != owner {
        return 0;
    }
    let Some(data) = m.text.get(..m.size as usize) else {
        return 0;
    };
    if m.op == ID_COPY_ADDRESS as u32 {
        return std::str::from_utf8(data)
            .ok()
            .and_then(crate::web)
            .is_some_and(|url| menu::copy_url(owner, &url)) as u32;
    }
    let Some(mut s) = super::pages::popup_settings() else {
        return 0;
    };
    // This is a per-popup copy. The global style remains the fallback.
    let key = if m.op == 1 { "tabmenu" } else { "mainmenu" };
    if s.visual[key].is_string() {
        s.visual["popup"] = s.visual[key].clone();
    }
    menu::configure(&s);
    DARK.set(s.dark_mode);
    let Ok(info) = serde_json::from_slice::<serde_json::Value>(data) else {
        return 0;
    };
    let mut rows = Vec::new();
    if m.op == 0 {
        for &(id, label) in menu::ITEMS {
            if matches!(id, ID_PRINT | ID_FILL_LOGIN | ID_SAVE_LOGIN | ID_CLEAR_SITE) {
                continue;
            }
            if id == 0 && rows.last().is_some_and(|row: &menu::Row| row.command == 0) {
                continue;
            }
            let mut row = menu::Row::new(id, label);
            if id == ID_MUTE {
                row.checked = info["muted"] == true;
            }
            if id == ID_SETTINGS {
                row.label = "Настройки".into()
            }
            rows.push(row);
        }
        rows.push(menu::Row::new(ID_SECURITY, "Разрешения сайта"));
        rows.push(menu::Row::new(ID_MENU, "Пароли и сайты"));
    } else if m.op == 1 {
        let Some(tabs) = info["tabs"].as_array() else {
            return 0;
        };
        for (i, t) in tabs.iter().take(crate::LIMIT).enumerate() {
            let mut row = menu::Row::new(
                ID_TAB_BASE + i,
                menu::clean_label(t.as_str().unwrap_or_default()),
            );
            if let Some(folder) = info["groups"][i].as_u64().filter(|n| *n > 0) {
                row.label = format!("Папка {folder} · {}", row.label);
            }
            row.checked = info["active"] == i;
            rows.push(row);
        }
        rows.push(menu::Row::new(0, ""));
        if info["tab_folder"].as_u64().unwrap_or_default() != 0 {
            rows.push(menu::Row::new(181, "Вынести вкладку из папки"));
            rows.push(menu::Row::new(182, "Разгруппировать папку"));
        }
        if info["can_collect"] == true && info["pin"] != true {
            rows.push(menu::Row::new(180, "Собрать вкладки сайта в папку"));
        }
        rows.push(menu::Row::new(0, ""));
        rows.push(menu::Row::new(
            ID_PIN,
            if info["pin"] == true {
                "Открепить вкладку"
            } else {
                "Закрепить вкладку"
            },
        ));
        rows.push(menu::Row::new(ID_MOVE, "Переместить влево"));
        rows.push(menu::Row::new(ID_MOVE_RIGHT, "Переместить вправо"));
        rows.push(menu::Row::new(ID_DUPLICATE, "Дублировать вкладку"));
        rows.push(menu::Row::new(ID_CLOSE_RIGHT, "Закрыть вкладки справа"));
        rows.push(menu::Row::new(ID_CLOSE_OTHERS, "Закрыть остальные"));
    } else {
        return 0;
    }
    if SetWindowSubclass(owner, Some(paint), 0x43495252, 0) == 0 {
        return 0;
    }
    let x = info["x"].as_i64().unwrap_or_default() as i32;
    let y = info["y"].as_i64().unwrap_or_default() as i32;
    let result = menu::show(owner, x, y, true, &rows);
    RemoveWindowSubclass(owner, Some(paint), 0x43495252);
    result as u32
}
const ID_MOVE_RIGHT: usize = 152;
