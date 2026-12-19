//! Everything the window does besides drawing (port of the non-layout parts of `MainWindow.xaml.cs`):
//! host calls run one at a time off the UI thread, feedback (sound + footer message), the global hotkeys,
//! and shutdown.

use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use eframe::egui;
use g2_cheats::{CheatDefinition, CheatHost, CheatKind, CheatStatus, Hotkey, HostOptions};

use crate::hotkeys::{HotkeyAction, HotkeyMatcher};
use crate::keyboard_hook::{self, KeyboardHook};
use crate::view::{format_value, out_of_range_message};
use crate::win::{self, Sound};

/// How long closing waits for the host call that is running (C#: 3 s).
const QUEUE_DRAIN_WAIT: Duration = Duration::from_secs(3);

/// Last footer message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FooterMessage {
    /// "HH:mm:ss  message".
    pub text: String,
    pub tooltip: String,
    pub error: bool,
}

/// State shared between the UI thread, the host-call thread, the hook thread and the host's change callback.
#[derive(Default)]
pub struct UiShared {
    ctx: OnceLock<egui::Context>,
    message: Mutex<Option<FooterMessage>>,
    pub hotkeys_enabled: AtomicBool,
    pub hook_installed: AtomicBool,
    /// Our window is active and a number box has keyboard focus (updated by the UI every frame).
    pub typing_in_value_box: AtomicBool,
    pub closing: AtomicBool,
}

impl UiShared {
    pub fn set_context(&self, ctx: egui::Context) {
        let _ = self.ctx.set(ctx);
    }

    /// Wakes the UI thread (safe from any thread).
    pub fn repaint(&self) {
        if let Some(ctx) = self.ctx.get() {
            ctx.request_repaint();
        }
    }

    pub fn closing(&self) -> bool {
        self.closing.load(Ordering::SeqCst)
    }

    pub fn message(&self) -> Option<FooterMessage> {
        self.message.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn show_message(&self, message: &str, error: bool) {
        let m = FooterMessage { text: format!("{}  {message}", win::local_time_text()), tooltip: message.to_string(), error };
        *self.message.lock().unwrap_or_else(|e| e.into_inner()) = Some(m);
        self.repaint();
    }

    pub fn feedback(&self, sound: Sound, message: &str, error: bool) {
        win::play(sound);
        self.show_message(message, error);
    }
}

type Job = Box<dyn FnOnce() + Send>;

/// Runs host calls one at a time off the UI thread: the host holds its lock while attaching, which can take a
/// while, and the keyboard hook callback must never block.
struct HostQueue {
    tx: Mutex<Option<Sender<Job>>>,
    done: Mutex<Option<Receiver<()>>>,
}

impl HostQueue {
    fn start(ui: Arc<UiShared>) -> HostQueue {
        let (tx, rx) = mpsc::channel::<Job>();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("G2 host calls".into())
            .spawn(move || {
                for job in rx {
                    if ui.closing() {
                        continue;
                    }
                    if let Err(p) = catch_unwind(AssertUnwindSafe(job)) {
                        let what = p
                            .downcast_ref::<&str>()
                            .map(|s| s.to_string())
                            .or_else(|| p.downcast_ref::<String>().cloned())
                            .unwrap_or_else(|| "unknown error".into());
                        ui.feedback(Sound::Fail, &format!("Error: {what}"), true);
                    }
                }
                let _ = done_tx.send(());
            })
            .expect("failed to spawn the host call thread");
        HostQueue { tx: Mutex::new(Some(tx)), done: Mutex::new(Some(done_rx)) }
    }

    fn run(&self, job: Job) {
        if let Some(tx) = self.tx.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = tx.send(job);
        }
    }

    /// Stops accepting work and waits (bounded) for the call in progress; queued calls are skipped because
    /// `closing` is already set.
    fn drain(&self) {
        drop(self.tx.lock().unwrap_or_else(|e| e.into_inner()).take());
        if let Some(done) = self.done.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = done.recv_timeout(QUEUE_DRAIN_WAIT); // errors were already reported
        }
    }
}

pub struct Controller {
    pub host: CheatHost,
    pub ui: Arc<UiShared>,
    queue: HostQueue,
    hook: Mutex<Option<KeyboardHook>>,
    shut_down: AtomicBool,
}

impl Controller {
    /// Creates the host (not started yet) with a change callback that wakes the UI.
    pub fn new() -> Arc<Controller> {
        let ui = Arc::new(UiShared::default());
        ui.hotkeys_enabled.store(true, Ordering::SeqCst);
        let on_change_ui = ui.clone();
        let host = CheatHost::new(HostOptions {
            // Raised on a background thread; the UI coalesces it into one refresh per frame.
            on_change: Some(Arc::new(move || {
                if !on_change_ui.closing() {
                    on_change_ui.repaint();
                }
            })),
            ..Default::default()
        });
        Arc::new(Controller {
            host,
            queue: HostQueue::start(ui.clone()),
            ui,
            hook: Mutex::new(None),
            shut_down: AtomicBool::new(false),
        })
    }

    /// Installs the global keyboard hook (call on the UI thread, after the event loop exists).
    /// `rows[i]` is the definition of layout row `i`.
    pub fn install_hook(self: &Arc<Self>, hotkeys: HashMap<Hotkey, usize>, rows: Vec<&'static CheatDefinition>) {
        let me = self.clone();
        let mut matcher = HotkeyMatcher::new(hotkeys);
        let handler = Box::new(move |ev| {
            if me.ui.closing() {
                return;
            }
            match matcher.handle(ev, me.ui.typing_in_value_box.load(Ordering::SeqCst)) {
                HotkeyAction::None => {}
                HotkeyAction::SetEnabled(on) => {
                    me.ui.hotkeys_enabled.store(on, Ordering::SeqCst);
                    let (sound, text) = if on { (Sound::On, "Hotkeys enabled.") } else { (Sound::Off, "Hotkeys disabled.") };
                    me.ui.feedback(sound, text, false);
                }
                HotkeyAction::Activate(row) => me.activate(rows[row]),
            }
        });
        // Without this the hook is installed but never called (see the function's docs).
        if let Err(e) = keyboard_hook::remove_raw_keyboard_input() {
            self.ui.show_message(&format!("Global hotkeys may not work: {e}"), true);
        }
        match KeyboardHook::install(handler) {
            Ok(hook) => {
                *self.hook.lock().unwrap_or_else(|e| e.into_inner()) = Some(hook);
                self.ui.hook_installed.store(true, Ordering::SeqCst);
            }
            Err(e) => self.ui.show_message(&format!("Global hotkeys unavailable: {e}"), true),
        }
    }

    fn run_on_host(self: &Arc<Self>, job: impl FnOnce(&Controller) + Send + 'static) {
        let me = self.clone();
        self.queue.run(Box::new(move || job(&me)));
    }

    /// Toggle or trigger an option, from a click or a hotkey.
    pub fn activate(self: &Arc<Self>, def: &'static CheatDefinition) {
        self.run_on_host(move |c| {
            let ui = &c.ui;
            let host = &c.host;
            if !host.is_attached() {
                ui.feedback(Sound::Fail, &format!("{}: game not attached ({}).", def.name, host.status_text()), false);
                return;
            }
            let Some(entry) = host.entry(def.id) else { return };
            let message = |e: &Option<String>| e.clone().unwrap_or_default();
            match entry.status {
                CheatStatus::Unavailable => {
                    ui.feedback(Sound::Fail, &format!("{}: unavailable - {}", def.name, message(&entry.message)), true);
                    return;
                }
                CheatStatus::Waiting => {
                    ui.feedback(Sound::Fail, &format!("{}: not ready yet.", def.name), false);
                    return;
                }
                _ => {}
            }

            if def.kind == CheatKind::Action {
                host.trigger(def.id);
                let Some(entry) = host.entry(def.id) else { return };
                if entry.status == CheatStatus::Error {
                    ui.feedback(Sound::Fail, &format!("{} failed: {}", def.name, message(&entry.message)), true);
                } else {
                    let suffix =
                        if def.default_value.is_some() { format!(" ({}).", format_value(entry.value)) } else { ".".into() };
                    ui.feedback(Sound::Action, &format!("{} applied{suffix}", def.name), false);
                }
            } else {
                host.toggle(def.id);
                let Some(entry) = host.entry(def.id) else { return };
                match entry.status {
                    CheatStatus::On => ui.feedback(Sound::On, &format!("{} ON.", def.name), false),
                    CheatStatus::Off => ui.feedback(Sound::Off, &format!("{} OFF.", def.name), false),
                    CheatStatus::Error => {
                        ui.feedback(Sound::Fail, &format!("{} failed: {}", def.name, message(&entry.message)), true)
                    }
                    other => {
                        let text = format!("{}: {other:?} {}", def.name, message(&entry.message));
                        ui.feedback(Sound::Fail, text.trim_end(), true);
                    }
                }
            }
        });
    }

    /// Sets an option's number; reports when the host clamped it.
    pub fn set_value(self: &Arc<Self>, def: &'static CheatDefinition, value: f64) {
        self.run_on_host(move |c| {
            c.host.set_value(def.id, value);
            let Some(entry) = c.host.entry(def.id) else { return };
            if let Some(text) = out_of_range_message(def, value, entry.value) {
                c.ui.show_message(&text, true);
            }
        });
    }

    /// Closing: stop hotkeys, wait for the host call in progress, then stop the host (switches everything off
    /// and restores the game's code). Idempotent.
    pub fn shutdown(&self) {
        if self.shut_down.swap(true, Ordering::SeqCst) {
            return;
        }
        self.ui.closing.store(true, Ordering::SeqCst);
        drop(self.hook.lock().unwrap_or_else(|e| e.into_inner()).take());
        self.queue.drain();
        self.host.stop();
    }
}
