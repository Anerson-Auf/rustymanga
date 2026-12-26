use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::WindowsAndMessaging::*,
    },
    core::PCWSTR,
};

pub fn install(window: &gpui_kit::Window) {
    if let Ok(handle) = HasWindowHandle::window_handle(window)
        && let RawWindowHandle::Win32(win) = handle.as_raw()
    {
        set(HWND(win.hwnd.get() as _));
    }
}

pub fn set(hwnd: HWND) {
    // Resource 1 in rustymanga.rc. LR_SHARED keeps handles valid for the
    // lifetime of our module, including when a WebView window closes.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return;
        };
        for (kind, size) in [(ICON_BIG, 64), (ICON_SMALL, 16)] {
            if let Ok(icon) = LoadImageW(
                Some(module.into()),
                PCWSTR(1 as _),
                IMAGE_ICON,
                size,
                size,
                LR_SHARED,
            ) {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(kind as usize)),
                    Some(LPARAM(icon.0 as isize)),
                );
                debug_assert_eq!(
                    SendMessageW(hwnd, WM_GETICON, Some(WPARAM(kind as usize)), None).0,
                    icon.0 as isize
                );
            }
        }
    }
}
