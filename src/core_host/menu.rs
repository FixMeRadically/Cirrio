use super::*;
pub(super) const ITEMS: &[(usize, &str)] = &[
    (ID_NEW_TAB, "Новая вкладка\tCtrl+T"),
    (ID_PRIVATE, "Приватное окно\tCtrl+Shift+N"),
    (ID_SAVE_LOGIN, "Сохранить логин и пароль…"),
    (ID_FILL_LOGIN, "Заполнить пароль…\tCtrl+Shift+L"),
    (ID_CLEAR_SITE, "Удалить данные сайта…"),
    (ID_BOOKMARK, "Закладка\tCtrl+D"),
    (ID_COLLECTION, "Все закладки\tCtrl+Shift+O"),
    (ID_DOWNLOADS, "Загрузки\tCtrl+J"),
    (ID_HISTORY, "История\tCtrl+H"),
    (ID_FIND, "Найти на странице\tCtrl+F"),
    (ID_HARD_RELOAD, "Обновить без кеша\tCtrl+Shift+R"),
    (ID_PRINT, "Печать\tCtrl+P"),
    (ID_ZOOM_IN, "Увеличить\tCtrl++"),
    (ID_ZOOM_OUT, "Уменьшить\tCtrl+−"),
    (ID_ZOOM_RESET, "Масштаб 100%\tCtrl+0"),
    (ID_MUTE, "Звук вкладки\tCtrl+M"),
    (ID_DUPLICATE, "Дублировать вкладку\tCtrl+Shift+K"),
    (ID_REOPEN, "Вернуть страницу\tCtrl+Shift+T"),
    (ID_CLOSE_TAB, "Закрыть вкладку\tCtrl+W"),
    (ID_SETTINGS, "Настройки и обновления"),
];

// Only use command IDs as owner-draw data, never pointers into transient labels.
pub(super) fn entry(id: usize) -> Option<&'static str> {
    ITEMS
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, label)| *label)
}
pub(super) unsafe fn draw(hwnd: HWND, item: &DRAWITEMSTRUCT) -> bool {
    use windows_sys::Win32::Graphics::Gdi::*;
    let Some(label) = entry(item.itemData) else {
        return false;
    };
    let (caption, key) = label.split_once('\t').unwrap_or((label, ""));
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
    if item.itemState & 1 != 0 {
        let b = CreateSolidBrush(blend(base, ink, 13));
        SelectObject(dc, b);
        SelectObject(dc, GetStockObject(NULL_PEN));
        RoundRect(dc, r.left + 5, r.top + 1, r.right - 5, r.bottom - 1, 16, 16);
        SelectObject(dc, GetStockObject(NULL_BRUSH));
        DeleteObject(b);
    }
    let control = GetDlgItem(hwnd, ID_ADDRESS as i32);
    let font = SendMessageW(control, WM_GETFONT, 0, 0);
    if font != 0 {
        SelectObject(dc, font as _);
    }
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, ink);
    r.left += 16;
    r.right -= 16;
    let flags = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;
    DrawTextW(dc, wide(caption).as_ptr(), -1, &mut r, flags | DT_LEFT);
    SetTextColor(dc, blend(base, ink, 68));
    DrawTextW(dc, wide(key).as_ptr(), -1, &mut r, flags | DT_RIGHT);
    RestoreDC(dc, saved);
    true
}
