use super::*;
use ring::rand::{SecureRandom, SystemRandom};
use std::ptr::null_mut as nil;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn title(h: HWND) -> String {
    let mut b = [0u16; 200];
    let n = GetWindowTextW(h, b.as_mut_ptr(), 200);
    String::from_utf16_lossy(&b[..n as usize])
}
unsafe fn class(h: HWND) -> String {
    let mut b = [0u16; 100];
    let n = GetClassNameW(h, b.as_mut_ptr(), 100);
    String::from_utf16_lossy(&b[..n as usize])
}
unsafe fn rect(h: HWND) -> RECT {
    let mut r = RECT::default();
    GetWindowRect(h, &mut r);
    r
}
struct Search {
    exe: PathBuf,
    key: String,
    pages: HWND,
    ui: HWND,
}
unsafe extern "system" fn find(h: HWND, data: LPARAM) -> i32 {
    let s = &mut *(data as *mut Search);
    if class(h) != "Chrome_WidgetWin_1" {
        return 1;
    }
    let t = title(h);
    let launch = t.contains(&format!("launch.html?key={}", s.key));
    if !t.starts_with(&s.key) && !launch {
        return 1;
    }
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if proc.is_null() {
        return 1;
    }
    let mut buf = vec![0u16; 32768];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut len);
    CloseHandle(proc);
    if ok != 0 && Path::new(&String::from_utf16_lossy(&buf[..len as usize])) == s.exe {
        if t.starts_with(&format!("{}web", s.key)) || launch {
            s.pages = h
        }
        if t[s.key.len()..].starts_with("ui") {
            s.ui = h
        }
    }
    1
}
unsafe extern "system" fn viewport(h: HWND, data: LPARAM) -> i32 {
    let area = &mut *(data as *mut RECT);
    if class(h) == "Chrome_RenderWidgetHostHWND" {
        let r = rect(h);
        if r.bottom - r.top > area.bottom - area.top {
            *area = r
        }
    }
    1
}
struct Surface {
    clip: HWND,
    view: HWND,
    top: i32,
    left: i32,
    bottom: i32,
    right: i32,
}
impl Surface {
    unsafe fn attach(parent: HWND, h: HWND, trace: bool) -> Result<Self> {
        let mut s = Self {
            clip: parent,
            view: h,
            top: 0,
            left: 0,
            right: 0,
            bottom: 0,
        };
        for _ in 0..15 {
            pump();
            std::thread::sleep(Duration::from_millis(40));
            let mut r = RECT::default();
            EnumChildWindows(h, Some(viewport), &mut r as *mut RECT as isize);
            let outer = rect(h);
            if trace {
                eprintln!(
                    "{} {} {}x{} at {},{} in {}x{}",
                    title(h),
                    GetDpiForWindow(h),
                    r.right - r.left,
                    r.bottom - r.top,
                    r.left - outer.left,
                    r.top - outer.top,
                    outer.right - outer.left,
                    outer.bottom - outer.top
                )
            }
            if r.bottom - r.top > 200 && r.right - r.left > 300 {
                s.top = (r.top - outer.top).max(0);
                s.left = (r.left - outer.left).max(0);
                s.right = (outer.right - r.right).max(0);
                s.bottom = (outer.bottom - r.bottom).max(0);
                if s.top > 0 {
                    break;
                }
            }
        }
        SetWindowLongPtrW(h, GWLP_HWNDPARENT, parent as isize);
        let disable = 1u32;
        windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(
            h,
            2,
            &disable as *const u32 as _,
            4,
        );
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        SetWindowLongW(
            h,
            GWL_EXSTYLE,
            ((ex & !WS_EX_APPWINDOW) | WS_EX_TOOLWINDOW) as i32,
        );
        Ok(s)
    }
    unsafe fn position(&self, x: i32, y: i32, w: i32, h: i32, raw: bool) {
        let (l, t, r, b) = if raw {
            (0, 0, 0, 0)
        } else {
            (self.left, self.top, self.right, self.bottom)
        };
        let mut pos = POINT { x, y };
        ClientToScreen(self.clip, &mut pos);
        SetWindowPos(
            self.view,
            nil(),
            pos.x - l,
            pos.y - t,
            w + l + r,
            h + t + b,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
        );
        let region = CreateRectRgn(l, t, l + w, t + h);
        if SetWindowRgn(self.view, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}
struct Frame {
    ui: Surface,
    pages: Surface,
    mode: String,
}
impl Frame {
    unsafe fn layout(&self, h: HWND) {
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        let d = GetDpiForWindow(h) as f32 / 96.;
        let px = |v: f32| (v * d).round() as i32;
        let w = r.right;
        let height = r.bottom;
        if IsIconic(h) != 0 || w <= 0 || height <= 0 {
            return;
        }
        self.ui.position(0, 0, w, height, false);
        let top = px(112.);
        let right = px(if self.mode == "side" { 374. } else { 9. });
        self.pages.position(
            px(9.),
            top,
            (w - px(9.) - right).max(1),
            (height - top - px(9.)).max(1),
            self.mode == "access",
        );
        if self.mode != "home" {
            let l = self.ui.left;
            let t = self.ui.top;
            let region = CreateRectRgn(l, t, l + w, t + height);
            let cut = CreateRectRgn(l + px(9.), t + top, l + w - right, t + height - px(9.));
            CombineRgn(region, region, cut, RGN_DIFF);
            DeleteObject(cut);
            SetWindowRgn(self.ui.view, region, 1);
        }
        if self.mode == "home" {
            SetWindowRgn(self.pages.view, CreateRectRgn(0, 0, 0, 0), 1);
        }
    }
}
unsafe fn raise_ui(ui: HWND) {
    if !ui.is_null() && IsWindow(ui) != 0 {
        SetWindowPos(
            ui,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}
unsafe fn rename_window(h: HWND) {
    if !h.is_null() && IsWindow(h) != 0 && title(h) != "Cirrio" {
        SetWindowTextW(h, wide("Cirrio").as_ptr());
    }
}
unsafe extern "system" fn wnd(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Frame;
    match msg {
        WM_GETMINMAXINFO => {
            let m = &mut *(l as *mut MINMAXINFO);
            m.ptMinTrackSize = POINT {
                x: 970 * GetDpiForWindow(h) as i32 / 96,
                y: 640 * GetDpiForWindow(h) as i32 / 96,
            };
            return 0;
        }
        WM_MOVE | WM_SIZE if !ptr.is_null() => {
            (*ptr).layout(h);
            return 0;
        }
        WM_NCCALCSIZE if w != 0 => {
            if IsZoomed(h) != 0 {
                let r = &mut *(l as *mut RECT);
                let mut m = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m) != 0 {
                    *r = m.rcWork
                }
            }
            return 0;
        }
        WM_CLOSE => {
            if !ptr.is_null() {
                PostMessageW((*ptr).pages.view, WM_CLOSE, 0, 0);
                PostMessageW((*ptr).ui.view, WM_CLOSE, 0, 0);
            }
            DestroyWindow(h);
            return 0;
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(h, msg, w, l)
}
unsafe fn pump() -> bool {
    let mut msg = MSG::default();
    while PeekMessageW(&mut msg, nil(), 0, 0, PM_REMOVE) != 0 {
        if msg.message == WM_QUIT {
            return false;
        }
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    true
}
unsafe fn run(mut search: Search, trace: bool) -> Result<()> {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let begin = Instant::now();
    while search.ui.is_null() || search.pages.is_null() {
        EnumWindows(Some(find), &mut search as *mut Search as isize);
        if begin.elapsed() > Duration::from_secs(22) {
            return Err(
                "Не удалось запустить интерфейс Cirrio. Закрой предыдущую версию и повтори запуск."
                    .into(),
            );
        }
        std::thread::sleep(Duration::from_millis(75));
    }
    let instance = GetModuleHandleW(nil());
    let name = wide("CirrioFrame");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wnd),
        hInstance: instance,
        lpszClassName: name.as_ptr(),
        hCursor: LoadCursorW(nil(), IDC_ARROW),
        hIcon: LoadIconW(instance, 1 as _),
        hbrBackground: (COLOR_WINDOW + 1) as _,
        ..Default::default()
    };
    RegisterClassW(&wc);
    let w = (GetSystemMetrics(SM_CXSCREEN) * 9 / 10).min(1800);
    let ht = (GetSystemMetrics(SM_CYSCREEN) * 9 / 10).min(1200);
    let parent = CreateWindowExW(
        WS_EX_APPWINDOW,
        name.as_ptr(),
        wide("Cirrio").as_ptr(),
        WS_POPUP | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_CLIPCHILDREN,
        if trace {
            -9500
        } else {
            (GetSystemMetrics(SM_CXSCREEN) - w) / 2
        },
        (GetSystemMetrics(SM_CYSCREEN) - ht) / 2,
        w,
        ht,
        nil(),
        nil(),
        instance,
        nil(),
    );
    if parent.is_null() {
        return Err("Не удалось создать окно".into());
    }
    let mut f = Box::new(Frame {
        ui: Surface::attach(parent, search.ui, trace)?,
        pages: Surface::attach(parent, search.pages, trace)?,
        mode: "home".into(),
    });
    SetWindowLongPtrW(f.ui.view, GWLP_HWNDPARENT, f.pages.view as isize);
    raise_ui(f.ui.view);
    SetWindowLongPtrW(parent, GWLP_USERDATA, (&mut *f as *mut Frame) as isize);
    f.layout(parent);
    ShowWindow(parent, if trace { SW_SHOWNOACTIVATE } else { SW_SHOW });
    f.layout(parent);
    let mut last = String::new();
    let prefix = format!("{}ui-", search.key);
    while pump() {
        if IsWindow(parent) == 0 {
            break;
        }
        if IsWindow(search.ui) == 0 || IsWindow(search.pages) == 0 {
            PostMessageW(parent, WM_CLOSE, 0, 0);
        }
        let t = title(search.ui);
        if t != last {
            if trace {
                eprintln!("ui={t} content={}", title(search.pages))
            }
            if let Some(data) = t.strip_prefix(&prefix) {
                let mut parts = data.split('-');
                let mode = parts.next().unwrap_or("");
                if f.mode != mode && matches!(mode, "side" | "home" | "web" | "access") {
                    f.mode = mode.to_owned();
                    f.layout(parent)
                }
                match parts.next().unwrap_or("") {
                    "min" => {
                        ShowWindow(parent, SW_MINIMIZE);
                    }
                    "max" => {
                        ShowWindow(
                            parent,
                            if IsZoomed(parent) != 0 {
                                SW_RESTORE
                            } else {
                                SW_MAXIMIZE
                            },
                        );
                    }
                    "drag" => {
                        ReleaseCapture();
                        PostMessageW(parent, WM_NCLBUTTONDOWN, HTCAPTION as _, 0);
                    }
                    "close" => {
                        PostMessageW(parent, WM_CLOSE, 0, 0);
                    }
                    _ => {}
                }
            }
            last = t;
        }
        // Chromium can change the owned-window z-order after navigation,
        // opening a dialog, or showing an internal page. Keep Cirrio's UI
        // layer above the engine without stealing keyboard focus.
        raise_ui(f.ui.view);
        if f.mode == "home" {
            ShowWindow(f.pages.view, SW_HIDE);
            SetWindowPos(
                f.pages.view,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_HIDEWINDOW,
            );
        } else {
            ShowWindow(f.pages.view, SW_SHOWNOACTIVATE);
            SetWindowPos(
                f.pages.view,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        rename_window(f.ui.view);
        rename_window(f.pages.view);
        if trace && begin.elapsed().as_millis() % 350 < 70 {
            for v in [&f.ui, &f.pages] {
                let r = rect(v.view);
                let a = rect(v.clip);
                let rg = CreateRectRgn(0, 0, 0, 0);
                let mut bb = RECT::default();
                let kind = GetWindowRgn(v.view, rg);
                GetRgnBox(rg, &mut bb);
                DeleteObject(rg);
                eprintln!(
                    "off {},{} view {:?} owner {:?} region {} [{},{},{},{}]",
                    r.left - a.left,
                    r.top - a.top,
                    v.view,
                    GetWindow(v.view, GW_OWNER),
                    kind,
                    bb.left,
                    bb.top,
                    bb.right,
                    bb.bottom
                );
            }
            raise_ui(f.ui.view);
        }
        if trace && begin.elapsed() > Duration::from_secs(10) {
            PostMessageW(parent, WM_CLOSE, 0, 0);
        }
        MsgWaitForMultipleObjects(0, nil(), 0, 70, QS_ALLINPUT);
    }
    Ok(())
}
pub fn start(root: &Path, profile: &Path, target: Option<&str>, test: bool) -> Result<()> {
    let mut nonce = [0u8; 12];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| "Нет случайных данных")?;
    let key = format!(
        "Cirrio{:024x}",
        u128::from_le_bytes({
            let mut b = [0u8; 16];
            b[..12].copy_from_slice(&nonce);
            b
        })
    );
    let mut launch = url::Url::parse(&format!("{ORIGIN}launch.html"))?;
    launch.query_pairs_mut().append_pair("key", &key);
    if let Some(s) = target {
        launch
            .query_pairs_mut()
            .append_pair("url", cirrio::web(s).ok_or("Только HTTP и HTTPS")?.as_str());
    }
    if test {
        launch.query_pairs_mut().append_pair("test", "1");
    }
    let mut cmd = normal(root, profile)?;
    if test {
        cmd.args([
            "--disable-direct-composition",
            "--disable-backgrounding-occluded-windows",
            "--disable-features=CalculateNativeWinOcclusion",
        ]);
    }
    cmd.args([
        "--app=".to_owned() + launch.as_str(),
        "--window-position=0,0".to_owned(),
        "--window-size=1280,820".to_owned(),
    ])
    .spawn()?;
    unsafe {
        run(
            Search {
                key,
                exe: root.join("engine/chrome.exe"),
                pages: nil(),
                ui: nil(),
            },
            test,
        )
    }
}
