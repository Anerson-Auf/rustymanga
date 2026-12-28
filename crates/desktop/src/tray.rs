use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::{
    Win32::{
        Foundation::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};
const CALLBACK: u32 = WM_APP + 137;
const ID: usize = 0x52554d;
const ENABLED: *const u16 = w!("RustyManga.HideOnClose");

pub struct Tray(isize);

fn copy(dest: &mut [u16], s: &str) {
    let limit = dest.len() - 1;
    for (d, u) in dest.iter_mut().take(limit).zip(s.encode_utf16()) {
        *d = u
    }
    if (0xd800..=0xdbff).contains(&dest[limit - 1]) {
        dest[limit - 1] = 0
    }
}
fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    }
}
fn register(hwnd: HWND) -> bool {
    let mut icon = data(hwnd);
    icon.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
    copy(&mut icon.szTip, "RustyManga");
    icon.uCallbackMessage = CALLBACK;
    unsafe {
        icon.hIcon = SendMessageW(hwnd, WM_GETICON, ICON_SMALL as usize, 0) as _;
        !icon.hIcon.is_null()
            && (Shell_NotifyIconW(NIM_MODIFY, &icon) != 0 || Shell_NotifyIconW(NIM_ADD, &icon) != 0)
    }
}
fn restore(hwnd: HWND) {
    unsafe {
        ShowWindow(
            hwnd,
            if IsIconic(hwnd) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            },
        );
        SetForegroundWindow(hwnd);
    }
}
fn menu(hwnd: HWND) {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            restore(hwnd);
            return;
        }
        AppendMenuW(
            menu,
            MF_STRING,
            1,
            tr!(w!("Open RustyManga"), w!("Открыть RustyManga")),
        );
        AppendMenuW(menu, MF_STRING, 2, tr!(w!("Exit"), w!("Выйти")));
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        SetForegroundWindow(hwnd);
        let id = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            hwnd,
            std::ptr::null(),
        );
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
        match id {
            1 => restore(hwnd),
            2 => {
                RemovePropW(hwnd, ENABLED);
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            _ => {}
        }
    }
}
unsafe extern "system" fn events(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    _: usize,
    restart: usize,
) -> LRESULT {
    unsafe {
        match msg {
            CALLBACK => {
                match lp as u32 {
                    WM_LBUTTONUP | NIN_BALLOONUSERCLICK => restore(hwnd),
                    WM_RBUTTONUP => menu(hwnd),
                    _ => {}
                }
                return 0;
            }
            WM_CLOSE if !GetPropW(hwnd, ENABLED).is_null() && register(hwnd) => {
                ShowWindow(hwnd, SW_HIDE);
                return 0;
            }
            WM_NCDESTROY => {
                Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
                RemovePropW(hwnd, ENABLED);
                RemoveWindowSubclass(hwnd, Some(events), ID);
            }
            m if restart != 0
                && m == restart as u32
                && !GetPropW(hwnd, ENABLED).is_null()
                && !register(hwnd) =>
            {
                restore(hwnd)
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }
}

impl Tray {
    pub fn new(window: &gpui_kit::Window) -> Option<Self> {
        let RawWindowHandle::Win32(win) = HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        let hwnd = win.hwnd.get();
        unsafe {
            let restart = RegisterWindowMessageW(w!("TaskbarCreated"));
            (SetWindowSubclass(hwnd as _, Some(events), ID, restart as usize) != 0)
                .then_some(Self(hwnd))
                .filter(|tray| tray.enable())
        }
    }
    fn enable(&self) -> bool {
        let hwnd = self.0 as HWND;
        unsafe {
            if !register(hwnd) {
                return false;
            }
            if SetPropW(hwnd, ENABLED, hwnd) == 0 {
                Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
                return false;
            }
            true
        }
    }
    #[cfg(debug_assertions)]
    pub fn probe(&self, cx: &mut crate::Cx) {
        assert!(!unsafe { GetPropW(self.0 as HWND, ENABLED) }.is_null());
        let id = self.0;
        cx.spawn(async move |_, cx| {
            use std::time::Duration;
            cx.background_executor().timer(Duration::from_secs(1)).await;
            unsafe {
                PostMessageW(id as HWND, WM_CLOSE, 0, 0);
            }
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            unsafe {
                assert_ne!(IsWindow(id as HWND), 0);
                assert_eq!(IsWindowVisible(id as HWND), 0);
                PostMessageW(id as HWND, CALLBACK, 1, WM_LBUTTONUP as isize);
            }
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            unsafe {
                assert_ne!(IsWindowVisible(id as HWND), 0);
                RemovePropW(id as HWND, ENABLED);
                eprintln!("tray: hidden, restored, exiting");
                PostMessageW(id as HWND, WM_CLOSE, 0, 0);
            }
        })
        .detach();
    }
    pub fn notify(&self, count: usize) {
        self.balloon(
            tr!("RustyManga · New chapters", "RustyManga · Новые главы"),
            &format_ui!(
                "New chapters available · {count}. See the New tab for details.",
                "Доступно новых глав: {count}. Подробности во вкладке «Новое»."
            ),
        );
    }
    pub fn matches(&self, name: &str, count: usize) {
        self.balloon(
            tr!(
                "RustyManga · Saved searches",
                "RustyManga · Сохранённые поиски"
            ),
            &format_ui!(
                "New matches · {count} — {name}",
                "Новых совпадений · {count} — {name}"
            ),
        );
    }
    fn balloon(&self, title: &str, text: &str) {
        let hwnd = self.0 as HWND;
        if !register(hwnd) {
            return;
        }
        let mut msg = data(hwnd);
        msg.uFlags = NIF_INFO;
        msg.dwInfoFlags = NIIF_INFO;
        copy(&mut msg.szInfoTitle, title);
        copy(&mut msg.szInfo, text);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &msg);
        }
    }
}
