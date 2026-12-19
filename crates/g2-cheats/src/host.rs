//! [`CheatHost`]: owns the game connection and runs the cheats on a worker thread.

use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use g2_memory::{PatchManager, ProcessMemory, SharedMemory};
use g2_unreal::UnrealEngine;

use crate::catalog::{CheatDefinition, CheatKind, CATALOG};
use crate::cheat::{Cheat, CheatContext};

const TICK: Duration = Duration::from_millis(50);
const ATTACH_RETRY: Duration = Duration::from_secs(3);
const STOP_WAIT: Duration = Duration::from_secs(2);
const WAITING: &str = "Waiting for game";

/// Live state of one option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CheatStatus {
    /// Game not attached yet.
    Waiting,
    Off,
    On,
    /// Not implemented, or what it needs was not found in this game version. See `message`.
    Unavailable,
    /// Failed while running and was switched off. See `message`.
    Error,
}

/// Snapshot of one row of the trainer: the catalog definition plus live state.
#[derive(Debug, Clone, PartialEq)]
pub struct CheatEntry {
    pub definition: &'static CheatDefinition,
    pub status: CheatStatus,
    pub message: Option<String>,
    pub value: f64,
}

/// Change notification: called (on the worker or the calling thread, never under the host lock)
/// whenever any entry or the attach state changes.
pub type ChangeCallback = Arc<dyn Fn() + Send + Sync>;

/// Construction options for [`CheatHost::new`].
#[derive(Default)]
pub struct HostOptions {
    /// Open the game without write access: cheats initialize (resolve offsets) but cannot change anything.
    /// For diagnostics.
    pub read_only: bool,
    /// See [`ChangeCallback`].
    pub on_change: Option<ChangeCallback>,
    /// Implementations to use; `None` = [`crate::registry::all`].
    pub cheats: Option<Vec<Box<dyn Cheat>>>,
}

struct Slot {
    definition: &'static CheatDefinition,
    status: CheatStatus,
    message: Option<String>,
    value: f64,
    implementation: Option<Box<dyn Cheat>>,
}

impl Slot {
    fn snapshot(&self) -> CheatEntry {
        CheatEntry { definition: self.definition, status: self.status, message: self.message.clone(), value: self.value }
    }
}

struct State {
    slots: Vec<Slot>,
    context: Option<CheatContext>,
    process_name: Option<String>,
    process_id: u32,
    status_text: String,
}

struct Shared {
    state: Mutex<State>,
    stop: AtomicBool,
    finished: AtomicBool,
    read_only: bool,
    on_change: Option<ChangeCallback>,
    changes: AtomicU64,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn notify(&self) {
        self.changes.fetch_add(1, Ordering::SeqCst);
        if let Some(cb) = &self.on_change {
            cb();
        }
    }
}

/// Owns the game connection and runs the cheats. The UI talks only to this type: read [`CheatHost::entries`],
/// call [`CheatHost::toggle`] / [`CheatHost::trigger`] / [`CheatHost::set_value`], listen via
/// [`HostOptions::on_change`] (or poll [`CheatHost::change_count`]). Dropping it (or [`CheatHost::stop`])
/// switches every cheat off, restores all code patches and releases the game.
pub struct CheatHost {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
    stopped: AtomicBool,
}

impl Default for CheatHost {
    fn default() -> Self {
        Self::new(HostOptions::default())
    }
}

impl CheatHost {
    /// Builds the entries from the catalog and binds implementations by id (later duplicates win, as in C#;
    /// implementations whose id is not in the catalog are ignored). Call [`Self::start`] to begin attaching.
    pub fn new(options: HostOptions) -> Self {
        let mut slots: Vec<Slot> = CATALOG
            .iter()
            .map(|d| Slot {
                definition: d,
                status: CheatStatus::Waiting,
                message: None,
                value: d.default_value.unwrap_or(0.0),
                implementation: None,
            })
            .collect();
        for cheat in options.cheats.unwrap_or_else(crate::registry::all) {
            if let Some(slot) = slots.iter_mut().find(|s| s.definition.id == cheat.id()) {
                slot.implementation = Some(cheat);
            }
        }
        CheatHost {
            shared: Arc::new(Shared {
                state: Mutex::new(State {
                    slots,
                    context: None,
                    process_name: None,
                    process_id: 0,
                    status_text: WAITING.to_string(),
                }),
                stop: AtomicBool::new(false),
                finished: AtomicBool::new(false),
                read_only: options.read_only,
                on_change: options.on_change,
                changes: AtomicU64::new(0),
            }),
            worker: Mutex::new(None),
            stopped: AtomicBool::new(false),
        }
    }

    /// Starts the worker thread (attach every 3 s until the game is found, then tick every ~50 ms).
    /// Calling it again, or after [`Self::stop`], does nothing.
    pub fn start(&self) {
        let mut worker = self.worker.lock().unwrap_or_else(|e| e.into_inner());
        if worker.is_some() || self.stopped.load(Ordering::SeqCst) {
            return;
        }
        let shared = self.shared.clone();
        *worker = Some(
            std::thread::Builder::new()
                .name("G2 cheat host".into())
                .spawn(move || run(&shared))
                .expect("failed to spawn the cheat host thread"),
        );
    }

    /// Switches every cheat off (all `disable`s, then all `reset`s), restores all code patches and releases the
    /// game. Waits up to 2 s for the worker. Idempotent; also done on drop.
    pub fn stop(&self) {
        if self.stopped.swap(true, Ordering::SeqCst) {
            return;
        }
        self.shared.stop.store(true, Ordering::SeqCst);
        let handle = self.worker.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(handle) = handle {
            let deadline = Instant::now() + STOP_WAIT;
            while !self.shared.finished.load(Ordering::SeqCst) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if self.shared.finished.load(Ordering::SeqCst) {
                let _ = handle.join();
            }
            // Otherwise the worker is still attaching; it sees `stop` and discards its new context.
        }
        detach(&mut self.shared.lock(), true);
    }

    /// Snapshot of every entry, in catalog order.
    pub fn entries(&self) -> Vec<CheatEntry> {
        self.shared.lock().slots.iter().map(Slot::snapshot).collect()
    }

    /// Snapshot of one entry.
    pub fn entry(&self, id: &str) -> Option<CheatEntry> {
        self.shared.lock().slots.iter().find(|s| s.definition.id == id).map(Slot::snapshot)
    }

    /// Incremented on every change notification; lets a UI poll cheaply instead of (or besides) the callback.
    pub fn change_count(&self) -> u64 {
        self.shared.changes.load(Ordering::SeqCst)
    }

    pub fn read_only(&self) -> bool {
        self.shared.read_only
    }

    pub fn is_attached(&self) -> bool {
        self.shared.lock().context.is_some()
    }

    pub fn process_name(&self) -> Option<String> {
        self.shared.lock().process_name.clone()
    }

    /// 0 when not attached.
    pub fn process_id(&self) -> u32 {
        self.shared.lock().process_id
    }

    /// Human-readable connection state, e.g. "Waiting for game", "Attached" or "Attach failed: ...".
    pub fn status_text(&self) -> String {
        self.shared.lock().status_text.clone()
    }

    /// Switches a toggle option; ignored when unavailable or not attached.
    pub fn toggle(&self, id: &str) {
        self.set_enabled(id, None);
    }

    /// Sets a toggle on/off (`None` = flip); ignored when unavailable, not a toggle, or not attached.
    pub fn set_enabled(&self, id: &str, on: Option<bool>) {
        {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            let Some(ctx) = st.context.as_mut() else { return };
            let Some(slot) = st.slots.iter_mut().find(|s| s.definition.id == id) else { return };
            if slot.implementation.is_none() || slot.definition.kind != CheatKind::Toggle {
                return;
            }
            if matches!(slot.status, CheatStatus::Unavailable | CheatStatus::Waiting) {
                return;
            }
            let want = on.unwrap_or(slot.status != CheatStatus::On);
            if want == (slot.status == CheatStatus::On) {
                return;
            }
            let value = slot.value;
            let ok = guard_call(slot, ctx, |c, ctx| {
                c.set_value(value);
                if want {
                    c.enable(ctx)
                } else {
                    c.disable(ctx)
                }
            });
            if ok {
                slot.status = if want { CheatStatus::On } else { CheatStatus::Off };
                slot.message = None;
            }
        }
        self.shared.notify();
    }

    /// Runs an Action option once; ignored when unavailable, not an action, or not attached.
    pub fn trigger(&self, id: &str) {
        {
            let mut guard = self.shared.lock();
            let st = &mut *guard;
            let Some(ctx) = st.context.as_mut() else { return };
            let Some(slot) = st.slots.iter_mut().find(|s| s.definition.id == id) else { return };
            if slot.implementation.is_none() || slot.definition.kind != CheatKind::Action {
                return;
            }
            if matches!(slot.status, CheatStatus::Unavailable | CheatStatus::Waiting) {
                return;
            }
            let value = slot.value;
            let ok = guard_call(slot, ctx, |c, ctx| {
                c.set_value(value);
                c.apply(ctx)
            });
            if ok {
                slot.status = CheatStatus::Off;
                slot.message = None;
            }
        }
        self.shared.notify();
    }

    /// Changes an option's number, clamped to the definition's range. Live cheats see it on their next tick.
    pub fn set_value(&self, id: &str, value: f64) {
        {
            let mut st = self.shared.lock();
            let Some(slot) = st.slots.iter_mut().find(|s| s.definition.id == id) else { return };
            slot.value = value.clamp(slot.definition.min, slot.definition.max);
            let v = slot.value;
            if let Some(c) = slot.implementation.as_mut() {
                c.set_value(v);
            }
        }
        self.shared.notify();
    }
}

impl Drop for CheatHost {
    fn drop(&mut self) {
        self.stop();
    }
}

fn panic_text(p: Box<dyn Any + Send>) -> String {
    let what = p
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into());
    format!("Internal error: {what}")
}

/// Runs `f` on the slot's implementation. On error (or panic) the cheat is disabled (best effort) and the slot
/// set to Error with the message. Returns true on success.
fn guard_call(
    slot: &mut Slot,
    ctx: &mut CheatContext,
    f: impl FnOnce(&mut dyn Cheat, &mut CheatContext) -> anyhow::Result<()>,
) -> bool {
    let Some(imp) = slot.implementation.as_mut() else { return false };
    let message = match catch_unwind(AssertUnwindSafe(|| f(imp.as_mut(), ctx))) {
        Ok(Ok(())) => return true,
        Ok(Err(e)) => e.to_string(),
        Err(p) => panic_text(p),
    };
    let _ = catch_unwind(AssertUnwindSafe(|| imp.disable(ctx))); // already failing
    slot.status = CheatStatus::Error;
    slot.message = Some(message);
    false
}

fn run(shared: &Shared) {
    let mut last_attach_attempt: Option<Instant> = None;
    while !shared.stop.load(Ordering::SeqCst) {
        let mut changed = false;
        // Attaching takes seconds (image capture, object table); it runs outside the lock so UI calls never
        // block on it. Only this thread installs the context, so checking it first is safe.
        let attached = shared.lock().context.is_some();
        if !attached && last_attach_attempt.is_none_or(|t| t.elapsed() > ATTACH_RETRY) {
            last_attach_attempt = Some(Instant::now());
            changed = try_attach(shared);
        }
        {
            let mut guard = shared.lock();
            let st = &mut *guard;
            if let Some(ctx) = st.context.as_mut() {
                if ctx.process.has_exited() {
                    detach(st, false);
                    changed = true;
                } else {
                    for slot in st.slots.iter_mut().filter(|s| s.status == CheatStatus::On) {
                        let before = slot.status;
                        guard_call(slot, ctx, |c, ctx| c.tick(ctx));
                        changed |= slot.status != before;
                    }
                }
            }
        }
        if changed {
            shared.notify();
        }
        std::thread::sleep(TICK);
    }
    shared.finished.store(true, Ordering::SeqCst);
}

/// One attach attempt. Returns true when something visible changed.
fn try_attach(shared: &Shared) -> bool {
    let previous = shared.lock().status_text.clone();
    let set_status = |text: String| -> bool {
        let mut st = shared.lock();
        st.status_text = text;
        st.status_text != previous
    };

    let process = match ProcessMemory::attach(shared.read_only, &[]) {
        Ok(Some(p)) => Arc::new(p),
        Ok(None) => return set_status(WAITING.to_string()),
        // Typically: access denied.
        Err(e) => return set_status(format!("Attach failed: {e}")),
    };
    let image = Arc::new(process.capture_image());
    // Typically fails while the game is still starting up (Unreal tables not built yet).
    let unreal = match UnrealEngine::attach(process.clone() as SharedMemory, image.clone()) {
        Ok(u) => u,
        Err(e) => return set_status(format!("Attach failed: {e}")),
    };
    let mut ctx = CheatContext { process: process.clone(), image, unreal, patches: PatchManager::for_process(process.clone()) };

    // Initialize outside the lock: take the implementations out (UI calls ignore entries without one, and
    // nothing is attached yet), then put them back together with the new context.
    let (mut impls, values): (Vec<Option<Box<dyn Cheat>>>, Vec<f64>) = {
        let mut st = shared.lock();
        st.slots.iter_mut().map(|s| (s.implementation.take(), s.value)).unzip()
    };
    let results: Vec<(CheatStatus, Option<String>)> = impls
        .iter_mut()
        .zip(values)
        .map(|(imp, value)| match imp {
            None => (CheatStatus::Unavailable, Some("Not implemented yet.".to_string())),
            Some(c) => {
                let r = catch_unwind(AssertUnwindSafe(|| {
                    c.reset();
                    c.set_value(value);
                    c.initialize(&mut ctx)
                }));
                match r {
                    Ok(Ok(())) => (CheatStatus::Off, None),
                    Ok(Err(e)) => (CheatStatus::Unavailable, Some(e.to_string())),
                    Err(p) => (CheatStatus::Unavailable, Some(panic_text(p))),
                }
            }
        })
        .collect();

    let mut guard = shared.lock();
    let st = &mut *guard;
    let stopping = shared.stop.load(Ordering::SeqCst);
    for ((slot, imp), (status, message)) in st.slots.iter_mut().zip(impls).zip(results) {
        slot.implementation = imp;
        if let Some(c) = slot.implementation.as_mut() {
            if stopping {
                let _ = catch_unwind(AssertUnwindSafe(|| c.reset()));
                continue;
            }
            c.set_value(slot.value); // the user may have changed it meanwhile
        }
        if !stopping {
            slot.status = status;
            slot.message = message;
        }
    }
    if stopping {
        return false; // the host is shutting down: release the game instead of attaching
    }
    st.process_name = Some(ctx.process.process_name().to_string());
    st.process_id = ctx.process.process_id();
    st.context = Some(ctx);
    st.status_text = "Attached".to_string();
    true
}

fn detach(st: &mut State, restore: bool) {
    let Some(mut ctx) = st.context.take() else { return };
    // Disable everything before any reset: cheats that share a field need the others' state to restore it.
    if restore {
        for slot in st.slots.iter_mut().filter(|s| s.status == CheatStatus::On) {
            if let Some(c) = slot.implementation.as_mut() {
                let _ = catch_unwind(AssertUnwindSafe(|| c.disable(&mut ctx))); // best effort on shutdown
            }
        }
    }
    for slot in st.slots.iter_mut() {
        if let Some(c) = slot.implementation.as_mut() {
            let _ = catch_unwind(AssertUnwindSafe(|| c.reset())); // reset must not block detach
        }
        slot.status = CheatStatus::Waiting;
        slot.message = None;
    }
    if restore {
        ctx.patches.restore_all();
    }
    drop(ctx); // closes the process handle (unless a cheat still holds an Arc to it)
    st.process_name = None;
    st.process_id = 0;
    st.status_text = WAITING.to_string();
}
