//! Messages of Windows. The icon next to the clock and the media keys only work while the thread that
//! created them attends its messages. The window does it, and this does it when there is no window.

use std::ptr;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging as win;
use windows_sys::core::w;

/// A thread that can be woken up while it waits for messages.
#[derive(Clone, Copy)]
pub struct Sleeper(u32);

impl Sleeper {
    /// The thread that calls.
    pub fn current() -> Self {
        // SAFETY: it only reads the number of this thread.
        Self(unsafe { GetCurrentThreadId() })
    }

    /// Makes its wait end.
    pub fn wake(self) {
        // SAFETY: the message carries no data. It fails if the thread isn't there, which is fine.
        unsafe { win::PostThreadMessageW(self.0, win::WM_NULL, 0, 0) };
    }
}

/// Waits for a message of this thread and attends it.
pub fn attend_next() {
    // SAFETY: the message is only used after Windows fills it in.
    unsafe {
        let mut message = std::mem::zeroed();
        if win::GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            win::TranslateMessage(&message);
            win::DispatchMessageW(&message);
        }
    }
}

/// Creates a window that is never shown, and that lasts as long as the app.
pub fn hidden_window() -> Option<isize> {
    let (class, title) = (w!("STATIC"), w!("FL.music"));
    let none = ptr::null_mut();
    // SAFETY: the class belongs to Windows and the texts last forever.
    let window = unsafe {
        win::CreateWindowExW(0, class, title, 0, 0, 0, 0, 0, none, none, none, ptr::null())
    };
    (!window.is_null()).then_some(window as isize)
}
