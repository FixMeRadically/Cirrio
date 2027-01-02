use super::*;
pub(super) const ITEMS: &[(usize, &str)] = &[
    (ID_NEW_TAB, "Новая вкладка\tCtrl+T"),
    (ID_PRIVATE, "Приватное окно\tCtrl+Shift+N"),
    (0, ""),
    (ID_SAVE_LOGIN, "Сохранить логин и пароль…"),
    (ID_FILL_LOGIN, "Заполнить пароль…\tCtrl+Shift+L"),
    (ID_CLEAR_SITE, "Удалить данные сайта…"),
    (0, ""),
    (ID_COPY_ADDRESS, "Скопировать адрес\tAlt+C"),
    (ID_BOOKMARK, "Закладка\tCtrl+D"),
    (ID_COLLECTION, "Все закладки\tCtrl+Shift+O"),
    (ID_DOWNLOADS, "Загрузки\tCtrl+J"),
    (ID_HISTORY, "История\tCtrl+H"),
    (0, ""),
    (ID_FIND, "Найти на странице\tCtrl+F"),
    (ID_HARD_RELOAD, "Обновить без кеша\tCtrl+Shift+R"),
    (ID_PRINT, "Печать\tCtrl+P"),
    (ID_ZOOM_IN, "Увеличить\tCtrl++"),
    (ID_ZOOM_OUT, "Уменьшить\tCtrl+−"),
    (ID_ZOOM_RESET, "Масштаб 100%\tCtrl+0"),
    (ID_MUTE, "Звук вкладки\tCtrl+M"),
    (0, ""),
    (ID_DUPLICATE, "Дублировать вкладку\tCtrl+Shift+K"),
    (ID_REOPEN, "Вернуть страницу\tCtrl+Shift+T"),
    (ID_CLOSE_TAB, "Закрыть вкладку\tCtrl+W"),
    (0, ""),
    (ID_SETTINGS, "Настройки и обновления"),
];

// All popups share a single native renderer. The owner-draw itemData is a
// bounded index, never a pointer to a title supplied by a website.
#[derive(Clone)]
pub(super) struct Row {
    pub command: usize,
    pub label: String,
    pub enabled: bool,
    pub checked: bool,
    pub nested: Vec<Row>,
}
impl Row {
    pub fn new(command: usize, label: impl Into<String>) -> Self {
        Self {
            command,
            label: label.into(),
            enabled: true,
            checked: false,
            nested: Vec::new(),
        }
    }
}
pub(super) fn clean_label(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200e}'|'\u{200f}')).take(180).collect()
}

#[derive(Clone, Copy, Default)]
struct Style {
    compact: bool,
    accent: u8,
    shape: u8,
}
thread_local! {
    static LABELS: std::cell::RefCell<Vec<String>>=const{std::cell::RefCell::new(Vec::new())};
    static STYLE:std::cell::Cell<Style>=std::cell::Cell::new(Style::default());
    static FONTS:std::cell::Cell<[isize;2]>=const{std::cell::Cell::new([0;2])};
}
pub(super) fn configure(s: &Settings) {
    STYLE.set(Style {
        compact: s.compact_menu || s.visual["popup"] == "compact",
        accent: [
            "slate", "mint", "violet", "amber", "ocean", "rose", "cobalt", "moss", "clay", "plum",
        ]
        .iter()
        .position(|v| s.visual["accent"] == *v)
        .map_or(s.menu_accent, |i| i as u8),
        shape: [
            "soft", "plain", "capsule", "line", "edge", "bubble", "panel", "compact", "arc",
            "round",
        ]
        .iter()
        .position(|v| s.visual["popup"] == *v)
        .map_or(s.menu_shape, |i| i as u8),
    });
}
pub(super) fn measure(m: &mut MEASUREITEMSTRUCT) -> bool {
    if m.itemData == 0 || !LABELS.with_borrow(|a| m.itemData <= a.len()) {
        return false;
    }
    let style = STYLE.get();
    m.itemWidth = match (style.compact, style.shape) {
        (true, _) => 346,
        (_, 2 | 5 | 9) => 380,
        _ => 364,
    };
    m.itemHeight = if LABELS.with_borrow(|a| a[m.itemData - 1].is_empty()) {
        7
    } else if style.compact {
        27
    } else {
        match style.shape {
            1 | 3 => 30,
            2 | 5 | 9 => 38,
            _ => 34,
        }
    };
    true
}
unsafe fn populate(menu: HMENU, rows: &[Row]) {
    for r in rows {
        let mut flags = MF_OWNERDRAW;
        if r.checked {
            flags |= MF_CHECKED
        }
        if !r.enabled || r.label.is_empty() {
            flags |= MF_GRAYED
        }
        let command = if r.nested.is_empty() {
            r.command
        } else {
            let child = CreatePopupMenu();
            if child.is_null() {
                continue;
            }
            populate(child, &r.nested);
            flags |= MF_POPUP;
            child as usize
        };
        let idx = LABELS.with_borrow_mut(|labels| {
            labels.push(r.label.clone());
            labels.len()
        });
        if AppendMenuW(menu, flags, command, idx as *const u16) == 0 && flags & MF_POPUP != 0 {
            DestroyMenu(command as HMENU);
        }
    }
}
pub(super) unsafe fn show(hwnd: HWND, x: i32, y: i32, right: bool, rows: &[Row]) -> usize {
    use windows_sys::Win32::Graphics::Gdi::{CreateFontW, DeleteObject};
    let menu = CreatePopupMenu();
    if menu.is_null() || rows.is_empty() {
        if !menu.is_null() {
            DestroyMenu(menu);
        }
        return 0;
    }
    let start = LABELS.with_borrow(Vec::len);
    populate(menu, rows);
    // Both hosts draw the same popup. Views has no HWND for its individual
    // controls. Own the fonts for the lifetime of this modal menu only.
    let font = |face: &str, height, quality| {
        CreateFontW(
            height,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            quality,
            0,
            wide(face).as_ptr(),
        ) as isize
    };
    let previous = FONTS.replace([font("Segoe UI", -16, 5), font("Segoe Fluent Icons", -20, 4)]);
    let align = if right { TPM_RIGHTALIGN } else { TPM_LEFTALIGN };
    let cmd = TrackPopupMenu(
        menu,
        align | TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
        x,
        y,
        0,
        hwnd,
        std::ptr::null(),
    );
    DestroyMenu(menu);
    for handle in FONTS.replace(previous) {
        if handle != 0 {
            DeleteObject(handle as _);
        }
    }
    LABELS.with_borrow_mut(|labels| labels.truncate(start));
    if IsWindow(hwnd) == 0 {
        0
    } else {
        cmd.max(0) as usize
    }
}
pub(super) unsafe fn draw(hwnd: HWND, item: &DRAWITEMSTRUCT) -> bool {
    use windows_sys::Win32::Graphics::Gdi::*;
    let Some(label) = item
        .itemData
        .checked_sub(1)
        .and_then(|i| LABELS.with_borrow(|labels| labels.get(i).cloned()))
    else {
        return false;
    };
    let (caption, key) = label.split_once('\t').unwrap_or((&label, ""));
    let dc = item.hDC;
    let saved = SaveDC(dc);
    let mut r = item.rcItem;
    let night = dark(hwnd);
    let base = if night {
        color(32, 32, 33)
    } else {
        color(246, 247, 249)
    };
    let ink = if night {
        color(241, 241, 239)
    } else {
        color(32, 36, 44)
    };
    let brush = CreateSolidBrush(base);
    FillRect(dc, &r, brush);
    DeleteObject(brush);
    if label.is_empty() {
        let line = CreateSolidBrush(blend(base, ink, 16));
        r.left += 16;
        r.right -= 16;
        r.top += 3;
        r.bottom = r.top + 1;
        FillRect(dc, &r, line);
        DeleteObject(line);
        RestoreDC(dc, saved);
        return true;
    }
    let style = STYLE.get();
    let disabled = item.itemState & 6 != 0;
    let tint = match style.accent {
        1 => {
            if night {
                color(117, 239, 198)
            } else {
                color(0, 104, 75)
            }
        }
        2 => {
            if night {
                color(201, 176, 255)
            } else {
                color(97, 52, 162)
            }
        }
        3 => {
            if night {
                color(252, 193, 113)
            } else {
                color(155, 76, 0)
            }
        }
        4 => {
            if night {
                color(125, 221, 234)
            } else {
                color(0, 102, 120)
            }
        }
        5 => {
            if night {
                color(255, 170, 198)
            } else {
                color(166, 40, 87)
            }
        }
        6 => {
            if night {
                color(166, 192, 255)
            } else {
                color(35, 74, 176)
            }
        }
        7 => {
            if night {
                color(200, 235, 145)
            } else {
                color(72, 105, 30)
            }
        }
        8 => {
            if night {
                color(255, 179, 152)
            } else {
                color(159, 65, 38)
            }
        }
        9 => {
            if night {
                color(239, 183, 234)
            } else {
                color(128, 47, 120)
            }
        }
        _ => ink,
    };
    if item.itemState & 1 != 0 && !disabled {
        let b = CreateSolidBrush(blend(base, tint, if style.accent == 0 { 13 } else { 23 }));
        SelectObject(dc, b);
        SelectObject(dc, GetStockObject(NULL_PEN));
        let radius = match style.shape {
            1 => 4,
            2 => 36,
            3 => 1,
            4 => 7,
            5 => 30,
            6 => 13,
            7 => 10,
            8 => 26,
            9 => 21,
            _ => 16,
        };
        RoundRect(
            dc,
            r.left + 5,
            r.top + 1,
            r.right - 5,
            r.bottom - 1,
            radius,
            radius,
        );
        SelectObject(dc, GetStockObject(NULL_BRUSH));
        DeleteObject(b);
    }
    let [font, sym] = FONTS.get();
    if font != 0 {
        SelectObject(dc, font as _);
    }
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(
        dc,
        if disabled {
            blend(base, ink, if item.itemID == 0 { 83 } else { 54 })
        } else if item.itemState & 1 != 0 {
            tint
        } else {
            ink
        },
    );
    r.left += 36;
    r.right -= 16;
    let flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
    if item.itemState & 8 != 0 {
        let mut mark = r;
        mark.left -= 17;
        mark.right = r.left;
        DrawTextW(dc, wide("✓").as_ptr(), -1, &mut mark, flags | DT_CENTER);
    }
    if item.itemState & 8 == 0 && !disabled {
        let glyph = match item.itemID as usize {
            ID_NEW_TAB => "\u{e710}",
            ID_PRIVATE => "\u{e72e}",
            ID_SAVE_LOGIN => "\u{e74e}",
            ID_FILL_LOGIN => "\u{e8d7}",
            ID_COLLECTION => "\u{e728}",
            ID_MUTE => "\u{e767}",
            ID_ZOOM_RESET => "\u{e71e}",
            ID_PIN => "\u{e718}",
            ID_BOOKMARK => "\u{e734}",
            ID_HISTORY => "\u{e81c}",
            ID_SETTINGS => "\u{e713}",
            ID_DOWNLOADS => "\u{e896}",
            ID_COPY_ADDRESS => "\u{e8c8}",
            ID_FIND => "\u{e721}",
            ID_HARD_RELOAD => "\u{e72c}",
            ID_PRINT => "\u{e749}",
            ID_CLOSE_TAB | ID_CLOSE_AT => "\u{e711}",
            ID_ZOOM_IN => "\u{e8a3}",
            ID_ZOOM_OUT => "\u{e71f}",
            ID_REOPEN => "\u{e7a7}",
            ID_DUPLICATE | ID_DUPLICATE_AT => "\u{e8c8}",
            ID_CLEAR_SITE => "\u{e74d}",
            _ => "",
        };
        if !glyph.is_empty() && sym != 0 {
            let old = SelectObject(dc, sym as _);
            let mut mark = r;
            mark.left -= 27;
            mark.right = r.left - 6;
            let prev = SetTextColor(dc, blend(base, tint, 81));
            DrawTextW(dc, wide(glyph).as_ptr(), -1, &mut mark, flags | DT_CENTER);
            SetTextColor(dc, prev);
            SelectObject(dc, old);
        }
    }
    let mut left = r;
    if !key.is_empty() {
        left.right -= if key.chars().count() > 8 { 108 } else { 67 };
    }
    DrawTextW(
        dc,
        wide(caption).as_ptr(),
        -1,
        &mut left,
        flags | DT_LEFT | DT_END_ELLIPSIS,
    );
    SetTextColor(dc, blend(base, ink, if disabled { 38 } else { 68 }));
    DrawTextW(
        dc,
        wide(key).as_ptr(),
        -1,
        &mut r,
        flags | DT_RIGHT | DT_END_ELLIPSIS,
    );
    RestoreDC(dc, saved);
    true
}
// Only called from explicit user commands with validated web addresses.
pub(super) unsafe fn copy_url(owner: HWND, url: &url::Url) -> bool {
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::{DataExchange::*, Memory::*, Ole::CF_UNICODETEXT},
    };
    if cirrio::web(url.as_str()).is_none() {
        return false;
    }
    let bytes = wide(url.as_str());
    let mem = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(bytes.as_slice()));
    if mem.is_null() {
        return false;
    }
    let ptr = GlobalLock(mem);
    if ptr.is_null() {
        GlobalFree(mem);
        return false;
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast(), bytes.len());
    GlobalUnlock(mem);
    if OpenClipboard(owner) == 0 {
        GlobalFree(mem);
        return false;
    }
    let transferred =
        EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT as u32, mem).is_null();
    CloseClipboard();
    if !transferred {
        GlobalFree(mem);
    }
    transferred
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn titles_cannot_inject_shortcuts_or_text_direction() {
        assert_eq!(clean_label("A\tb\n\u{202e}exe\u{2069}"), "Abexe");
        assert_eq!(clean_label(&"ы".repeat(900)).chars().count(), 180);
    }
}
