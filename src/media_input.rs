//! System-wide play/pause on mouse button 5 (XButton2) and media keys, so they
//! control Shitify even when another window has focus.
//!
//! Observes only: no input is blocked, changed or recorded. The keyboard hook
//! looks at the virtual-key code of each event and ignores everything except
//! the three media keys below. While Shitify itself is focused nothing is done
//! here, so whatever already works inside the window keeps working unchanged.

use std::cell::RefCell;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};

use tao::event_loop::EventLoopProxy;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, SetWindowsHookExW, HC_ACTION, KBDLLHOOKSTRUCT,
    MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_SYSKEYDOWN, WM_XBUTTONDOWN,
    XBUTTON2,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MediaAction {
    PlayPause,
    Next,
    Previous,
}

impl MediaAction {
    pub fn js_name(self) -> &'static str {
        match self {
            MediaAction::PlayPause => "playpause",
            MediaAction::Next => "next",
            MediaAction::Previous => "previous",
        }
    }
}

/// One physical press can arrive twice (as the raw button and as a media key
/// generated from it); anything within this window of the last action is dropped.
const DEDUPE_MS: u64 = 400;

static APP_HWND: AtomicIsize = AtomicIsize::new(0);
static LAST_ACTION_MS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    // Hooks are called on the thread that installed them: the event-loop thread.
    static SINK: RefCell<Option<Box<dyn Fn(MediaAction)>>> = RefCell::new(None);
}

fn trigger(action: MediaAction) {
    unsafe {
        // Focused: the window gets the input itself; acting too would double it.
        if GetForegroundWindow() as isize == APP_HWND.load(Ordering::Relaxed) {
            return;
        }
        let now = GetTickCount64();
        let last = LAST_ACTION_MS.load(Ordering::Relaxed);
        if now.saturating_sub(last) < DEDUPE_MS {
            return;
        }
        LAST_ACTION_MS.store(now, Ordering::Relaxed);
    }
    SINK.with(|s| {
        if let Some(f) = s.borrow().as_ref() {
            f(action);
        }
    });
}

unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && wparam as u32 == WM_XBUTTONDOWN {
        let info = &*(lparam as *const MSLLHOOKSTRUCT);
        if (info.mouseData >> 16) as u16 == XBUTTON2 {
            trigger(MediaAction::PlayPause);
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && (wparam as u32 == WM_KEYDOWN || wparam as u32 == WM_SYSKEYDOWN) {
        let info = &*(lparam as *const KBDLLHOOKSTRUCT);
        let action = match info.vkCode as u16 {
            VK_MEDIA_PLAY_PAUSE => Some(MediaAction::PlayPause),
            VK_MEDIA_NEXT_TRACK => Some(MediaAction::Next),
            VK_MEDIA_PREV_TRACK => Some(MediaAction::Previous),
            _ => None,
        };
        if let Some(a) = action {
            trigger(a);
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

/// Installs both hooks for the lifetime of the process. Must be called on the
/// event-loop thread, which pumps the messages low-level hooks need.
pub fn install<T: 'static>(
    app_hwnd: isize,
    proxy: EventLoopProxy<T>,
    make_event: impl Fn(MediaAction) -> T + 'static,
) {
    APP_HWND.store(app_hwnd, Ordering::Relaxed);
    SINK.with(|s| {
        *s.borrow_mut() = Some(Box::new(move |a| {
            let _ = proxy.send_event(make_event(a));
        }));
    });
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), module, 0);
        SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), module, 0);
    }
}
