//! Small Win32 helpers: system sounds, local time, error message box.

use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, MB_ICONASTERISK, MB_ICONERROR, MB_ICONEXCLAMATION, MB_ICONHAND, MB_OK,
};

/// Feedback sounds, as in the C# (`SystemSounds.*.Play()`, which is `MessageBeep` with these types).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    /// Switched on: Asterisk.
    On,
    /// Switched off: Beep (default sound).
    Off,
    /// Action applied: Exclamation.
    Action,
    /// Refused or failed: Hand (critical stop).
    Fail,
}

pub fn play(sound: Sound) {
    let kind = match sound {
        Sound::On => MB_ICONASTERISK,
        Sound::Off => MB_OK,
        Sound::Action => MB_ICONEXCLAMATION,
        Sound::Fail => MB_ICONHAND,
    };
    // SAFETY: plain Win32 call; it queues the sound and returns. A failure is ignored (sound is a nicety).
    unsafe { MessageBeep(kind) };
}

/// Local wall-clock time as "HH:mm:ss".
pub fn local_time_text() -> String {
    // SAFETY: GetLocalTime fills the struct and cannot fail.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond)
}

/// Modal error box (used for unexpected errors, like the C# App's unhandled-exception handler).
pub fn error_box(title: &str, text: &str) {
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (title, text) = (wide(title), wide(text));
    // SAFETY: both strings are NUL-terminated UTF-16 buffers that outlive the call.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR) };
}
