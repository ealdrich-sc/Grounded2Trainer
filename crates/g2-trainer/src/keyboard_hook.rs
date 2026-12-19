//! Global low-level keyboard hook (WH_KEYBOARD_LL). Never swallows keys: every event is passed on with
//! CallNextHookEx.
//!
//! The C# installs the hook on the WPF UI thread, whose dispatcher pumps messages. egui's thread is driven by
//! winit, so here the hook gets its own thread with a message loop (Windows calls the hook procedure on the
//! installing thread, from inside GetMessage). The handler runs on that thread and must return quickly.

use std::cell::RefCell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc;
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::Input::{RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_REMOVE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    KBDLLHOOKSTRUCT, LLKHF_EXTENDED, MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN,
    WM_SYSKEYUP,
};

use crate::hotkeys::KeyEvent;

const VK_SHIFT: i32 = 0x10;
const VK_CONTROL: i32 = 0x11;
const VK_MENU: i32 = 0x12;

type Handler = Box<dyn FnMut(KeyEvent) + Send>;

thread_local! {
    static HANDLER: RefCell<Option<Handler>> = const { RefCell::new(None) };
}

/// Installed hook; dropping it unhooks and ends the hook thread.
pub struct KeyboardHook {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl KeyboardHook {
    /// Installs the hook on a new thread. `handler` gets every key down / up (handler panics are caught so the
    /// hook keeps running). Errs with the Win32 error when the hook could not be installed.
    pub fn install(handler: Handler) -> Result<KeyboardHook, String> {
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<u32, String>>(1);
        let thread = std::thread::Builder::new()
            .name("G2 keyboard hook".into())
            .spawn(move || hook_thread(handler, ready_tx))
            .map_err(|e| format!("Could not install the keyboard hook: {e}"))?;
        match ready_rx.recv() {
            Ok(Ok(thread_id)) => Ok(KeyboardHook { thread_id, thread: Some(thread) }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => Err("Could not install the keyboard hook: the hook thread ended.".into()),
        }
    }
}

impl Drop for KeyboardHook {
    fn drop(&mut self) {
        // SAFETY: posting WM_QUIT to our own hook thread, which created its message queue before reporting ready.
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Undoes winit's raw keyboard input registration for this process (winit registers keyboards and mice for
/// raw input when the event loop is created, to report device events, which egui does not use). While a
/// process is registered for raw keyboard input, Windows does not call that process's own low-level keyboard
/// hooks (observed: not a single event reached the hook until this registration was removed), so the global
/// hotkeys would never fire. Window keyboard input (WM_KEYDOWN / WM_CHAR) is unaffected. Call on the UI thread
/// after the event loop exists (e.g. from the eframe app creator).
pub fn remove_raw_keyboard_input() -> Result<(), String> {
    let device = RAWINPUTDEVICE {
        usUsagePage: 0x01, // HID_USAGE_PAGE_GENERIC
        usUsage: 0x06,     // HID_USAGE_GENERIC_KEYBOARD
        dwFlags: RIDEV_REMOVE,
        hwndTarget: std::ptr::null_mut(),
    };
    // SAFETY: one valid RAWINPUTDEVICE with its size; RIDEV_REMOVE requires a null target window.
    let ok = unsafe { RegisterRawInputDevices(&device, 1, std::mem::size_of::<RAWINPUTDEVICE>() as u32) };
    if ok != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error().to_string())
    }
}

/// Whether a key is currently down (GetAsyncKeyState high bit).
pub fn is_down(virtual_key: i32) -> bool {
    // SAFETY: plain Win32 query.
    (unsafe { GetAsyncKeyState(virtual_key) } as u16 & 0x8000) != 0
}

fn hook_thread(handler: Handler, ready: mpsc::SyncSender<Result<u32, String>>) {
    HANDLER.with(|h| *h.borrow_mut() = Some(handler));
    // SAFETY: standard Win32 calls on this thread. PeekMessage creates the thread's message queue so that
    // PostThreadMessage(WM_QUIT) from Drop cannot be lost.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), GetModuleHandleW(std::ptr::null()), 0);
        if hook.is_null() {
            let err = std::io::Error::last_os_error();
            let _ = ready.send(Err(format!("Could not install the keyboard hook: {err}")));
            return;
        }
        let _ = ready.send(Ok(GetCurrentThreadId()));
        // The hook procedure is called from inside GetMessage; WM_QUIT (or an error) ends the loop.
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
        UnhookWindowsHookEx(hook);
    }
    HANDLER.with(|h| *h.borrow_mut() = None);
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let msg = wparam as u32;
        let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
        if down || up {
            // SAFETY: for WH_KEYBOARD_LL with code >= 0, lparam points to a KBDLLHOOKSTRUCT.
            let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
            let event = KeyEvent {
                vk: info.vkCode as i32,
                extended: (info.flags & LLKHF_EXTENDED) != 0,
                down,
                ctrl: is_down(VK_CONTROL),
                alt: is_down(VK_MENU),
                shift: is_down(VK_SHIFT),
            };
            HANDLER.with(|h| {
                if let Ok(mut slot) = h.try_borrow_mut() {
                    if let Some(handler) = slot.as_mut() {
                        // Handler failures must not break the hook (C#: caught and written to the debug output).
                        let _ = catch_unwind(AssertUnwindSafe(|| handler(event)));
                    }
                }
            });
        }
    }
    // SAFETY: always pass the event on; the hook handle argument is ignored by Windows.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}
