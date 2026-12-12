//! Windows-only system tray icon for the native window.
//!
//! This module is compiled only on Windows **and** with the `native` feature
//! (see `lib.rs`). It deliberately uses `windows-sys` directly instead of a
//! tray crate, so no new dependency is added to non-Windows targets.
//!
//! The icon lives on a dedicated thread with its own message-only window.
//! Restore and exit are performed by that thread through Win32 calls, NOT by
//! posting events into egui's update loop: a window hidden with `SW_HIDE`
//! receives no repaints (egui#3655), so waiting for `NativeApp::ui` to run
//! would make "show window" from the tray a no-op.

use std::cell::RefCell;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, NOTIFYICONDATAW_0, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CS_DBLCLKS, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetMessageW, HICON, HWND_MESSAGE, MF_STRING, MSG, PostMessageW, PostQuitMessage,
    RegisterClassW, SW_HIDE, SW_RESTORE, SetForegroundWindow, ShowWindow, TPM_RIGHTBUTTON,
    TrackPopupMenuEx, TranslateMessage, UnregisterClassW, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU,
    WM_DESTROY, WM_LBUTTONDBLCLK, WM_NULL, WM_RBUTTONUP, WM_USER, WNDCLASSW,
};

use crate::i18n::{Lang, pick};

const WM_TRAY: u32 = WM_USER + 1;
const ID_SHOW: usize = 1;
const ID_EXIT: usize = 2;
const CLASS: &str = "LanTossTrayWindow";
/// 32x32/32bpp DIB from `assets/lantoss.ico`, extracted by `build.rs`.
const ICON_DIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/lantoss_tray.bin"));

struct TrayState {
    main_hwnd: isize,
    exit_requested: Arc<AtomicBool>,
    show_text: Vec<u16>,
    exit_text: Vec<u16>,
}

thread_local! {
    static STATE: RefCell<Option<TrayState>> = const { RefCell::new(None) };
    static ICON: RefCell<HICON> = const { RefCell::new(ptr::null_mut()) };
}

/// Owns the tray icon. Dropping it asks the tray thread to remove the icon and
/// stop its message loop; the HTTP server and discovery keep running until the
/// main window really closes.
pub struct TrayIcon {
    hwnd: isize,
    _thread: JoinHandle<()>,
}

impl TrayIcon {
    /// Returns `None` when the icon cannot be installed; the caller then keeps
    /// the usual "close = quit" behaviour.
    pub fn new(lang: Lang, main_hwnd: isize, exit_requested: Arc<AtomicBool>) -> Option<Self> {
        if main_hwnd == 0 {
            return None;
        }
        let show_text = wide(pick(lang, "显示窗口", "Show Window"));
        let exit_text = wide(pick(lang, "退出 LanToss", "Exit LanToss"));
        let (ready_tx, ready_rx) = mpsc::sync_channel(1);
        let thread = thread::spawn(move || {
            STATE.with(|slot| {
                *slot.borrow_mut() = Some(TrayState {
                    main_hwnd,
                    exit_requested,
                    show_text,
                    exit_text,
                });
            });
            let hwnd = unsafe { create_icon_window() };
            // Raw pointers are not `Send`; pass the handle as an integer.
            let _ = ready_tx.send(hwnd.map(|handle| handle as isize));
            let Some(hwnd) = hwnd else { return };
            unsafe {
                let mut msg = MSG::default();
                // GetMessageW returns -1 on error and 0 on WM_QUIT.
                while GetMessageW(&mut msg, ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                remove_icon(hwnd);
                let icon = ICON.with(|slot| *slot.borrow());
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
                DestroyWindow(hwnd);
                let class = wide(CLASS);
                UnregisterClassW(class.as_ptr(), GetModuleHandleW(ptr::null()));
            }
        });
        let hwnd = ready_rx.recv().ok().flatten()?;
        Some(Self {
            hwnd,
            _thread: thread,
        })
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        unsafe {
            PostMessageW(self.hwnd as HWND, WM_CLOSE, 0, 0);
        }
    }
}

/// Hide the main window after the close button was pressed.
pub fn hide_window(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        ShowWindow(hwnd as HWND, SW_HIDE);
    }
}

unsafe fn restore_window(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        ShowWindow(hwnd as HWND, SW_RESTORE);
        SetForegroundWindow(hwnd as HWND);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAY => {
            // Callback messages arrive with the mouse message in LOWORD(lParam).
            match (lparam as u32) & 0xffff {
                WM_LBUTTONDBLCLK => STATE.with(|slot| {
                    if let Some(state) = slot.borrow().as_ref() {
                        unsafe { restore_window(state.main_hwnd) };
                    }
                }),
                WM_RBUTTONUP => unsafe { show_menu(hwnd) },
                _ => {}
            }
            0
        }
        WM_COMMAND => {
            match wparam & 0xffff {
                ID_SHOW => STATE.with(|slot| {
                    if let Some(state) = slot.borrow().as_ref() {
                        unsafe { restore_window(state.main_hwnd) };
                    }
                }),
                ID_EXIT => STATE.with(|slot| {
                    if let Some(state) = slot.borrow().as_ref() {
                        // Mark the exit before restoring: NativeApp::ui will
                        // see the flag and let the close through instead of
                        // hiding the window again.
                        state.exit_requested.store(true, Ordering::SeqCst);
                        unsafe {
                            restore_window(state.main_hwnd);
                            PostMessageW(state.main_hwnd as HWND, WM_CLOSE, 0, 0);
                        }
                    }
                }),
                _ => {}
            }
            0
        }
        // Version-4 icons may deliver the context-menu message instead of
        // WM_RBUTTONUP; both paths open the same menu.
        WM_CONTEXTMENU => {
            unsafe { show_menu(hwnd) };
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

unsafe fn show_menu(hwnd: HWND) {
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) } == 0 {
        return;
    }
    // Windows keeps popup menus open unless the owner window is foregrounded
    // first, and a trailing null message is needed to dismiss the menu.
    unsafe { SetForegroundWindow(hwnd) };
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }
    STATE.with(|slot| {
        if let Some(state) = slot.borrow().as_ref() {
            unsafe {
                AppendMenuW(menu, MF_STRING, ID_SHOW, state.show_text.as_ptr());
                AppendMenuW(menu, MF_STRING, ID_EXIT, state.exit_text.as_ptr());
            }
        }
    });
    unsafe {
        TrackPopupMenuEx(menu, TPM_RIGHTBUTTON, point.x, point.y, hwnd, ptr::null());
        DestroyMenu(menu);
        PostMessageW(hwnd, WM_NULL, 0, 0);
    }
}

unsafe fn create_icon_window() -> Option<HWND> {
    let class = wide(CLASS);
    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    let wc = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(wnd_proc),
        hInstance: instance,
        lpszClassName: class.as_ptr(),
        ..Default::default()
    };
    if unsafe { RegisterClassW(&wc) } == 0 {
        tracing::warn!("无法注册托盘窗口类");
        return None;
    }
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            ptr::null_mut(),
            instance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        tracing::warn!("无法创建托盘消息窗口");
        unsafe { UnregisterClassW(class.as_ptr(), instance) };
        return None;
    }

    // Version 3 means the DIB carries a 32bpp alpha channel; ask for a
    // 16x16 tray-sized copy instead of the default 32x32 resource size.
    let icon = unsafe {
        CreateIconFromResourceEx(
            ICON_DIB.as_ptr(),
            ICON_DIB.len() as u32,
            1,
            0x0003_0000,
            16,
            16,
            0,
        )
    };
    if icon.is_null() {
        tracing::warn!("无法从应用图标创建托盘图标");
        unsafe {
            DestroyWindow(hwnd);
            UnregisterClassW(class.as_ptr(), instance);
        }
        return None;
    }
    ICON.with(|slot| *slot.borrow_mut() = icon);

    let mut tip = [0u16; 128];
    for (slot, unit) in tip.iter_mut().zip(wide("LanToss").iter()) {
        *slot = *unit;
    }
    let data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: icon,
        szTip: tip,
        ..Default::default()
    };
    if unsafe { Shell_NotifyIconW(NIM_ADD, &data) } == 0 {
        tracing::warn!("无法添加托盘图标");
        unsafe {
            DestroyIcon(icon);
            ICON.with(|slot| *slot.borrow_mut() = ptr::null_mut());
            DestroyWindow(hwnd);
            UnregisterClassW(class.as_ptr(), instance);
        }
        return None;
    }
    let version = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: 0,
        Anonymous: NOTIFYICONDATAW_0 {
            uVersion: NOTIFYICON_VERSION_4,
        },
        ..Default::default()
    };
    unsafe { Shell_NotifyIconW(NIM_SETVERSION, &version) };
    Some(hwnd)
}

unsafe fn remove_icon(hwnd: HWND) {
    let data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        ..Default::default()
    };
    unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
}

fn wide(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}
