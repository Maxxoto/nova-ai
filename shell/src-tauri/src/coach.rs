//! The live watch behind the tray (R6 of `docs/prd/coach-the-game.md`).
//!
//! [`crate::watcher`] is the watch's bookkeeping — budget, presence, buffer —
//! and this module is the watch that is actually running: which window the
//! person nominated, the thread that ticks it, and the one stop control that
//! releases both. It exists as its own module because the two lifetimes are
//! different: a watcher is a value a test can build and step by hand, and a
//! live watch is process state the tray has to be able to reach from a menu
//! click.
//!
//! What it never does is write. A watched frame is published to the ask slot and
//! shown in a tray row; the capture store is not imported here at all, so a
//! stop is not a save and a watch cannot fill the store behind the person's
//! back. Saving a frame is the person's action, in a later requirement.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use tauri::AppHandle;

use crate::watcher::{Presence, Step, Stopped, WatchMark, WatchTarget, Watcher};

/// One running watch and the thread that owns it.
struct Live {
    watcher: Watcher,
    /// The watch's own clock. Frames are stamped with this watch's elapsed
    /// milliseconds, so the buffer's span is the watch's age rather than an
    /// absolute time that would read the same for two different watches.
    started: Instant,
    /// Which watch this is. A replaced or stopped watch leaves the old ticker
    /// with a different number, and it exits on its next loop instead of
    /// ticking a watcher it no longer owns.
    generation: u64,
}

static LIVE: Mutex<Option<Live>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn slot() -> MutexGuard<'static, Option<Live>> {
    // A poisoned lock still owns a usable slot; recover instead of panicking.
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the tray says about the running watch — the same words whether the tray
/// is drawing its first row or refreshing one after a tick.
pub fn mark() -> WatchMark {
    match slot().as_ref() {
        Some(live) => live.watcher.mark(),
        None => WatchMark::default(),
    }
}

pub fn is_watching() -> bool {
    slot().is_some()
}

/// Nominate the frontmost window — the one a one-shot capture would take — as
/// this watch's target. `false` means there was nothing to nominate, which the
/// tray says instead of starting a watch of nothing.
pub fn watch_frontmost(app: &AppHandle) -> bool {
    match crate::capture::watch_candidate(std::process::id()) {
        Some(target) => {
            start(app, target);
            true
        }
        None => false,
    }
}

/// Starts a watch, replacing any watch already running: one window at a time,
/// because two buffers would make "the last few seconds" ambiguous.
pub fn start(app: &AppHandle, target: WatchTarget) {
    let settings = crate::settings::load(app);
    let watcher = Watcher::from_settings(target, &settings);
    let generation = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let mark = watcher.mark();
    *slot() = Some(Live {
        watcher,
        started: Instant::now(),
        generation,
    });
    crate::tray::note_watch(app, &mark);
    spawn_ticker(app.clone(), generation);
}

/// Stops the running watch: the stream is released, the buffer is dropped and
/// the tray's mark goes back to "not watching". Nothing is saved — the frame
/// count in the report is what is left of the frames, not a copy of them.
pub fn stop(app: &AppHandle) -> Option<Stopped> {
    // The slot empties first: the ticker sees no watch on its next loop and
    // exits, so the stream is released before the tray is told it is gone.
    let live = slot().take()?;
    let mut watcher = live.watcher;
    let stopped = watcher.stop();
    crate::ask::clear_watch();
    crate::tray::note_watch(app, &watcher.mark());
    Some(stopped)
}

/// The tick loop. It reads the window, takes a frame when the watch's budget
/// and presence allow one, publishes the buffer for the ask, and rewrites the
/// tray row — then sleeps for exactly the delay the watcher asks for (the frame
/// budget while frontmost, the slower backoff poll while not).
fn spawn_ticker(app: AppHandle, generation: u64) {
    std::thread::spawn(move || loop {
        let (delay, mark, published) = {
            let mut guard = slot();
            let Some(live) = guard.as_mut() else { break };
            if live.generation != generation {
                break;
            }
            let now_ms = live.started.elapsed().as_millis() as u64;
            // The existing pause switch bounds a watch too: a paused app takes
            // no frame, and the refusal is recorded as the backoff it is.
            let presence = if crate::settings::load(&app).pause_captures {
                Presence::Background
            } else {
                crate::capture::watch_presence(live.watcher.target())
            };
            let step = live
                .watcher
                .step(now_ms, presence, crate::capture::capture_nominated);
            // Only a captured frame is published: the ask answers from the last
            // few seconds the watch holds, so it must read the newest buffer,
            // and a refused tick must not republish a stale one as new.
            let published = match step {
                Step::Captured(_) => Some((
                    live.watcher.target().clone(),
                    live.watcher.buffer().snapshot(),
                )),
                _ => None,
            };
            (
                live.watcher.poll_delay_ms(),
                live.watcher.mark(),
                published,
            )
        };
        if let Some((target, frames)) = published {
            crate::ask::set_watch(target, frames);
        }
        crate::tray::note_watch(&app, &mark);
        std::thread::sleep(std::time::Duration::from_millis(delay));
    });
}
