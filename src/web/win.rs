//! Windows: wry puts the web view in a child window of its own (class `WRY_WEBVIEW`) over
//! forge's. Clipping that child to the page's UI rectangles (a window region) leaves the rest
//! of forge's window to the world: clicks outside the region reach it. Untested on Windows.

use std::ffi::c_void;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, DeleteObject, SetWindowRgn, RGN_OR};
use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowExW;
use wry::raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub struct Host {
    /// wry's container window (null if it wasn't found: then the page takes every click).
    hwnd: HWND,
}

impl Host {
    /// wry's container, a child of forge's window.
    pub fn find(window: &impl HasWindowHandle) -> Self {
        let parent = match window.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Win32(h)) => h.hwnd.get() as *mut c_void,
            _ => std::ptr::null_mut(),
        };
        let class: Vec<u16> = "WRY_WEBVIEW".encode_utf16().chain([0]).collect();
        let hwnd = if parent.is_null() {
            std::ptr::null_mut()
        } else {
            unsafe { FindWindowExW(parent, std::ptr::null_mut(), class.as_ptr(), std::ptr::null()) }
        };
        if hwnd.is_null() {
            bevy::log::warn!("forge web: wry's window wasn't found; the page will take every click");
        }
        let host = Self { hwnd };
        host.set_hits(&[], 1.0);
        host
    }

    /// Clip the web view to `rects` (logical px; `scale` = physical per logical).
    pub fn set_hits(&self, rects: &[[f64; 4]], scale: f64) {
        if self.hwnd.is_null() {
            return;
        }
        unsafe {
            let all = CreateRectRgn(0, 0, 0, 0);
            for r in rects {
                let p = |v: f64| (v * scale).round() as i32;
                let one = CreateRectRgn(p(r[0]), p(r[1]), p(r[0] + r[2]), p(r[1] + r[3]));
                CombineRgn(all, all, one, RGN_OR);
                DeleteObject(one);
            }
            // The system owns `all` from here on.
            SetWindowRgn(self.hwnd, all, 1);
        }
    }
}
