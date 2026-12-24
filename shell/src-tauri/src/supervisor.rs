//! Brain sidecar supervisor (M0). RFC-0002 §4.7 — spawn, ping health-check,
//! exponential-backoff restart, give up into a degraded tray state.
//!
//! `SidecarProcess` is the transport core (spawn + JSON-RPC over stdio) and is
//! exercised by the cross-language integration tests in `tests/`; `run` is the
//! tray-facing pump: it pings on a cadence and writes requests queued by the
//! Tauri commands (`crate::brain`), streaming `session.ask` back as panel events.

use std::collections::VecDeque;
use std::io;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use tauri::Emitter;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::{sleep, Instant};

use crate::brain::{BrainLink, BrainRequest};
use crate::settings;
use crate::RequestRouter;

const PING_TIMEOUT: Duration = Duration::from_secs(3);
const ASK_TIMEOUT: Duration = Duration::from_secs(30);
/// A research job plans, searches and reads pages: the panel is showing progress
/// for a minute or two, not the fraction of a second an ask takes.
const RESEARCH_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_RESTARTS: u32 = 5;

/// Which half of the resting state the link is in (RFC-0016 §5): a retry is
/// still scheduled, or the restart budget is spent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestingPhase {
    Restarting,
    Stopped,
}

impl RestingPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            RestingPhase::Restarting => "restarting",
            RestingPhase::Stopped => "stopped",
        }
    }
}

/// The phase is a function of the restart counter alone, not of timing: no
/// spent attempt yet means a generation is running, any attempt while the
/// budget lasts still means a retry is coming, and past `MAX_RESTARTS` the
/// budget is spent. RFC-0016 §5.
pub fn phase_for(restarts: u32) -> Option<RestingPhase> {
    if restarts == 0 {
        None
    } else if restarts > MAX_RESTARTS {
        Some(RestingPhase::Stopped)
    } else {
        Some(RestingPhase::Restarting)
    }
}

/// What the shell tells the window about the brain link (RFC-0016 §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkAnnouncement {
    /// A generation has spawned: the panel drops its resting banner.
    Ready,
    /// The link is down, and whether a retry is still coming.
    Resting(RestingPhase),
}

/// The announcement `restarts` calls for. Split from the emit so the whole
/// test surface is a counter and needs no window.
pub fn announcement_for(restarts: u32) -> LinkAnnouncement {
    match phase_for(restarts) {
        Some(phase) => LinkAnnouncement::Resting(phase),
        None => LinkAnnouncement::Ready,
    }
}

/// Where an announcement goes. Implemented by `tauri::AppHandle` for the
/// running app and by a collector in the tests.
pub trait LinkAnnouncer {
    fn announce(&self, announcement: LinkAnnouncement);
}

impl LinkAnnouncer for tauri::AppHandle {
    fn announce(&self, announcement: LinkAnnouncement) {
        if let LinkAnnouncement::Resting(phase) = announcement {
            eprintln!("ruoxi: brain resting ({})", phase.as_str());
        }
        let (event, payload) = announcement_event(announcement);
        let _ = self.emit(event, payload);
    }
}

/// The event name and payload a window hears for an announcement (RFC-0016
/// §5). Split from the emit so a test can pin the strings the panel actually
/// listens for — `panel:ready`, `panel:resting` and its `phase` key — instead
/// of only the enum a test collector sees: a typo on this side of the boundary
/// would otherwise pass every gate and ship a banner nobody shows.
pub fn announcement_event(announcement: LinkAnnouncement) -> (&'static str, Value) {
    match announcement {
        LinkAnnouncement::Ready => ("panel:ready", json!({})),
        LinkAnnouncement::Resting(phase) => ("panel:resting", json!({ "phase": phase.as_str() })),
    }
}

/// Announced once per transition, never per ping. RFC-0016 §5.
pub fn announce(announcer: &impl LinkAnnouncer, restarts: u32) {
    announcer.announce(announcement_for(restarts));
}

/// The restart counter and the signal a person's click sends (RFC-0016 §5).
/// The counter lives here, not in `run`'s stack, so `brain_restart` can refuse
/// a stray click without asking the pump anything, and the permit outlives a
/// click that lands before the pump is waiting on it.
pub struct Revive {
    restarts: AtomicU32,
    signal: tokio::sync::Notify,
}

impl Revive {
    pub fn new() -> Self {
        Self {
            restarts: AtomicU32::new(0),
            signal: tokio::sync::Notify::new(),
        }
    }

    /// How many generations have ended since the last revive.
    pub fn restarts(&self) -> u32 {
        self.restarts.load(Ordering::SeqCst)
    }

    /// The phase the counter is in: `None` while a generation is alive.
    pub fn phase(&self) -> Option<RestingPhase> {
        phase_for(self.restarts())
    }

    /// One generation ended: count it and hand back the number to announce.
    pub fn spent_attempt(&self) -> u32 {
        self.restarts.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// The `brain_restart` half: start a fresh budget and wake the pump.
    /// Refused — never queued, never acted on — while the budget is not spent,
    /// so a stray click cannot spawn a second sidecar beside a live one.
    pub fn revive(&self) -> Result<(), String> {
        if self.phase() != Some(RestingPhase::Stopped) {
            return Err("brain is running".to_string());
        }
        self.restarts.store(0, Ordering::SeqCst);
        self.signal.notify_one();
        Ok(())
    }

    /// The pump half: wait for a click. The permit is stored, so a click that
    /// lands before this is awaited is not lost.
    pub async fn wait_for_revive(&self) {
        self.signal.notified().await;
    }
}

impl Default for Revive {
    fn default() -> Self {
        Self::new()
    }
}

/// Restarts supervision with a fresh budget (RFC-0016 §5). `Err("brain is
/// running")` while a sidecar is alive: the panel's Restart is the recovery,
/// not a second process.
#[tauri::command]
pub fn brain_restart(revive: tauri::State<'_, Arc<Revive>>) -> Result<(), String> {
    revive.revive()
}

/// `true` while one research job's stream is being pumped. Esc reads it to
/// decide between stopping the job and stopping the read-aloud.
static RESEARCH_ACTIVE: AtomicBool = AtomicBool::new(false);

/// `true` from the moment `apply_start` accepts a question until
/// `stream_research` starts pumping it. Kept apart from `RESEARCH_ACTIVE` so a
/// job that is only queued behind an ask is refused for a second start but is
/// not mistaken by Esc for a streaming turn.
static RESEARCH_PENDING: AtomicBool = AtomicBool::new(false);

/// `true` while one ordinary ask's stream is being pumped. The panel's footer
/// promises "Esc aborts" for these turns too, so Esc reads this as well as the
/// research flag instead of treating an in-flight ask as idle. The supervisor
/// pump awaits each request before popping the next, so asks are strictly
/// serialised on one task and a single flag cannot be cleared by a sibling.
static ASK_ACTIVE: AtomicBool = AtomicBool::new(false);

/// A research job's stream is running in the shell right now. A queued job
/// that has not begun streaming is deliberately excluded: Esc aborts the
/// turn that is actually streaming, not a pending start.
pub fn research_is_active() -> bool {
    RESEARCH_ACTIVE.load(Ordering::SeqCst)
}

/// Whether a research job is queued or streaming, i.e. the single slot is
/// taken and another question must be refused.
pub fn research_slot_claimed() -> bool {
    RESEARCH_ACTIVE.load(Ordering::SeqCst) || RESEARCH_PENDING.load(Ordering::SeqCst)
}

/// Claims the single research slot when a question is accepted, before the
/// supervisor picks the queued request up. The compare-exchange claims the
/// pending bit atomically first, then re-checks the active flag and releases
/// the claim on conflict so a handoff racing this call cannot leave two jobs
/// queued.
pub fn claim_research() -> Result<(), String> {
    RESEARCH_PENDING
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .map_err(|_| "a research job is already running".to_string())?;
    if RESEARCH_ACTIVE.load(Ordering::SeqCst) {
        RESEARCH_PENDING.store(false, Ordering::SeqCst);
        return Err("a research job is already running".to_string());
    }
    Ok(())
}

/// Releases the queued claim when an accepted question could not be queued or
/// its request was dropped before `stream_research` could take it over.
pub fn release_research() {
    RESEARCH_PENDING.store(false, Ordering::SeqCst);
}

/// Whether an ordinary ask stream is running in the shell right now.
pub fn ask_stream_is_active() -> bool {
    ASK_ACTIVE.load(Ordering::SeqCst)
}

/// Whether either kind of turn is streaming: what Esc aborts. A pending
/// research start is not a turn yet, so it cannot make Esc send an abort.
pub fn turn_is_active() -> bool {
    research_is_active() || ask_stream_is_active()
}

/// Marks the ask stream active for as long as it pumps, clearing on every
/// exit path (including cancellation), so Esc can never abort a finished turn
/// or miss a running one.
struct ActiveAskGuard;

impl ActiveAskGuard {
    fn begin() -> Self {
        // The single flag is only sound while `handle_request` is awaited
        // inline in the pump loop (see `supervise_once`): a second concurrent
        // stream would overwrite the first one's guard and its completion
        // would clear the flag while an ask is still running.
        let overlapping = ask_stream_is_active();
        debug_assert!(
            !overlapping,
            "ask streams must not overlap; a second guard would clobber the first"
        );
        if overlapping {
            eprintln!(
                "ruoxi: overlapping ask stream started; ASK_ACTIVE may clear while a turn is live"
            );
        }
        ASK_ACTIVE.store(true, Ordering::SeqCst);
        Self
    }
}

impl Drop for ActiveAskGuard {
    fn drop(&mut self) {
        ASK_ACTIVE.store(false, Ordering::SeqCst);
    }
}

/// Asks the sidecar to stop whichever turn is running. A research job keeps
/// what it already streamed — the abort is a stop, not a discard
/// (`docs/prd/research-assistant.md` R6) — and an ordinary ask settles with
/// `ABORTED` without adding the cancelled turn to history.
pub fn abort_active_turn(app: &tauri::AppHandle) -> bool {
    use tauri::Manager;
    // Return before touching managed state when there is no turn to stop.
    if !turn_is_active() {
        return false;
    }
    abort_turn_if_active(&app.state::<BrainLink>())
}

/// The panel event a terminal ask signal emits: an aborted ask returns to its
/// ready-to-ask state instead of painting a model error and offering Retry.
fn ask_terminal_event(signal: &AskSignal) -> Option<(&'static str, Value)> {
    match signal {
        AskSignal::Aborted => Some(("panel:ask_cancelled", json!({}))),
        AskSignal::Failed(message) => Some(("panel:error", json!({ "message": message }))),
        _ => None,
    }
}

/// Queues the turn-generic `session.abort` when a turn is active. Split from
/// `abort_active_turn` so a test can pin that Esc's abort reaches the link
/// with only an ask active, without an AppHandle. Reads `turn_is_active()`
/// itself so a caller cannot hand it a stale answer.
fn abort_turn_if_active(link: &BrainLink) -> bool {
    if !turn_is_active() {
        return false;
    }
    link.send("session.abort", serde_json::json!({})).is_ok()
}

pub async fn run(app: tauri::AppHandle, link: BrainLink, revive: Arc<Revive>) {
    // Taken once so queued requests survive sidecar respawns.
    let mut requests = link.take_receiver();
    loop {
        supervise_once(&app, &link, &mut requests).await;
        let restarts = revive.spent_attempt();
        announce(&app, restarts);
        if phase_for(restarts) == Some(RestingPhase::Stopped) {
            // The budget is spent: nothing is scheduled, so this waits for a
            // person's click instead of returning and leaving the app with no
            // way back (RFC-0016 §4.2).
            set_tooltip(&app, "Ruoxi — resting (brain offline — Restart in the panel)");
            revive.wait_for_revive().await;
            continue;
        }
        let backoff_secs = 1u64 << (restarts - 1).min(5);
        sleep(Duration::from_secs(backoff_secs)).await;
    }
}

/// Bumped whenever the sidecar-relevant settings change; the pump loop
/// watches it and recycles the brain so the new environment (offline flag,
/// model endpoint, key) actually takes effect — spawn-time env otherwise
/// sticks for the process' whole life.
static BRAIN_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Requests a brain respawn on the next pump tick.
pub fn request_brain_restart() {
    BRAIN_EPOCH.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
}

/// Shared last-announced profile the `settings:changed` listener and silent
/// settings writers compare against (RFC-0025 §5).
static SETTINGS_BASELINE: std::sync::OnceLock<std::sync::Mutex<settings::Settings>> =
    std::sync::OnceLock::new();

fn seed_settings_baseline_into(
    cell: &std::sync::OnceLock<std::sync::Mutex<settings::Settings>>,
    initial: settings::Settings,
) -> bool {
    cell.set(std::sync::Mutex::new(initial)).is_ok()
}

/// Seeds the baseline from the profile on disk before the listener registers,
/// so app launch itself is not mistaken for a settings change.
pub fn seed_settings_baseline(initial: settings::Settings) {
    if !seed_settings_baseline_into(&SETTINGS_BASELINE, initial) {
        eprintln!(
            "ruoxi: settings baseline seeded more than once — keeping the existing profile"
        );
    }
}

/// The listener's and silent writers' shared baseline (RFC-0025 §5).
pub fn settings_baseline() -> &'static std::sync::Mutex<settings::Settings> {
    SETTINGS_BASELINE.get_or_init(|| {
        eprintln!(
            "ruoxi: settings baseline read before seed — starting from the default profile"
        );
        std::sync::Mutex::new(settings::Settings::default())
    })
}

/// Compares an announced profile against the baseline, records it, and
/// requests one recycle only when a spawn-read field changed (RFC-0025 §4.2).
pub fn note_settings_change(
    last: &std::sync::Mutex<settings::Settings>,
    next: &settings::Settings,
) -> bool {
    let mut baseline = last.lock().unwrap_or_else(|e| e.into_inner());
    let recycle = settings::brain_recycle_needed(&baseline, next);
    *baseline = next.clone();
    drop(baseline);
    if recycle {
        request_brain_restart();
    }
    recycle
}

/// Refreshes the baseline after a silent settings write (`llm_save_config`,
/// `llm_clear_api_key`) without requesting a recycle (RFC-0025 §4.1, §4.2).
pub fn sync_settings_baseline(
    last: &std::sync::Mutex<settings::Settings>,
    next: &settings::Settings,
) {
    let mut baseline = last.lock().unwrap_or_else(|e| e.into_inner());
    *baseline = next.clone();
}

/// Applies one `settings:changed` payload the way the shell listener does
/// (RFC-0025 §4.2): parse the complete emitted profile, compare it against the
/// baseline, and recycle on a spawn-read change or an unreadable payload.
pub fn handle_settings_changed(
    last: &std::sync::Mutex<settings::Settings>,
    payload: &str,
) -> bool {
    match serde_json::from_str::<settings::Settings>(payload) {
        Ok(next) => note_settings_change(last, &next),
        Err(error) => {
            eprintln!(
                "ruoxi: settings:changed payload unreadable ({error}) — recycling sidecar"
            );
            request_brain_restart();
            true
        }
    }
}

/// Test seam for code that must prove it requested a recycle.
#[cfg(test)]
pub(crate) fn brain_epoch() -> u64 {
    BRAIN_EPOCH.load(std::sync::atomic::Ordering::SeqCst)
}

/// Serialises tests that read or bump the process-global `BRAIN_EPOCH` so the
/// parallel runner cannot turn a sibling test's recycle into a random flake.
#[cfg(test)]
static BRAIN_EPOCH_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
pub(crate) fn lock_brain_epoch_test() -> std::sync::MutexGuard<'static, ()> {
    BRAIN_EPOCH_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

/// One sidecar generation: spawn, pump until it dies, then kill it.
async fn supervise_once(
    app: &tauri::AppHandle,
    link: &BrainLink,
    requests: &mut Option<UnboundedReceiver<BrainRequest>>,
) {
    let settings = settings::load(app);
    let interval = Duration::from_secs(settings.ping_interval_secs.max(1));

    // Agent workspace: where the brain's file/shell tools are sandboxed. Lives
    // inside our app data dir so the sandbox is self-contained and deletable.
    let workspace = {
        use tauri::Manager;
        app.path()
            .app_data_dir()
            .ok()
            .map(|dir| dir.join("workspace"))
            .filter(|dir| std::fs::create_dir_all(dir).is_ok())
    };

    // Prefer the frozen brain shipped inside the app (no Python needed on
    // this machine) whenever the sidecar config is still the default; an
    // explicit `sidecar_command` override always wins (dev trees, venvs).
    let mut effective = settings.clone();
    if settings.sidecar_is_default() {
        use tauri::Manager;
        if let Ok(resource) = app.path().resource_dir() {
            let brain = resource.join("brain").join("brain");
            if brain.is_file() {
                effective.sidecar_command = brain.to_string_lossy().into_owned();
                effective.sidecar_args = Vec::new();
            }
        }
    }

    link.set_online(false);
    let mut sidecar = match SidecarProcess::spawn(&effective, workspace) {
        Ok(sidecar) => match capture_router(app) {
            Some(router) => sidecar.with_router(router),
            None => sidecar,
        },
        Err(e) => {
            eprintln!("ruoxi: brain sidecar failed to spawn: {e}");
            return;
        }
    };
    link.set_online(true);
    set_tooltip(app, "Ruoxi — brain connected");
    announce(app, 0);

    let mut ping = tokio::time::interval(interval);
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut deferred: VecDeque<BrainRequest> = VecDeque::new();
    let spawned_epoch = BRAIN_EPOCH.load(std::sync::atomic::Ordering::SeqCst);

    loop {
        // Recycle only at a quiet point: an epoch change with work already
        // popped would drop that ask (the channel's un-taken requests survive
        // the respawn; an in-flight one does not).
        if deferred.is_empty()
            && BRAIN_EPOCH.load(std::sync::atomic::Ordering::SeqCst) != spawned_epoch
        {
            eprintln!("ruoxi: brain settings changed — recycling sidecar");
            break;
        }
        let event = match deferred.pop_front() {
            Some(request) => PumpEvent::Request(request),
            None => tokio::select! {
                _ = ping.tick() => PumpEvent::Ping,
                maybe = recv(requests) => match maybe {
                    Some(request) => PumpEvent::Request(request),
                    None => PumpEvent::Closed,
                },
            },
        };

        let alive = match event {
            PumpEvent::Ping => sidecar.ping(PING_TIMEOUT).await,
            PumpEvent::Closed => false,
            PumpEvent::Request(request) => {
                // Awaited inline: at most one stream (and one ActiveAskGuard)
                // can be live at a time, which the single ASK_ACTIVE flag relies on.
                handle_request(app, &mut sidecar, requests, &mut deferred, request).await
            }
        };
        if !alive {
            break;
        }
    }

    // Requests deferred behind a turn that ended because the sidecar died are
    // dropped with this generation: release a queued research claim so the
    // next question is not refused forever.
    release_abandoned_research(&mut deferred);

    link.set_online(false);
    sidecar.kill().await;
}

/// Drops deferred requests and releases the research claim when one of them
/// was a queued `research.start` that will never reach `stream_research`.
fn release_abandoned_research(deferred: &mut VecDeque<BrainRequest>) {
    let dropped_research = deferred.iter().any(|request| request.method == "research.start");
    deferred.clear();
    if dropped_research {
        release_research();
    }
}

enum PumpEvent {
    Ping,
    Request(BrainRequest),
    Closed,
}

/// Writes one queued request; `session.ask` streams back as panel events.
/// Returns `false` once the sidecar is gone and supervision should restart.
async fn handle_request(
    app: &tauri::AppHandle,
    sidecar: &mut SidecarProcess,
    requests: &mut Option<UnboundedReceiver<BrainRequest>>,
    deferred: &mut VecDeque<BrainRequest>,
    request: BrainRequest,
) -> bool {
    if let Some(reply) = request.reply {
        let id = sidecar
            .request(&request.method, &request.params.to_string())
            .await;
        let response = sidecar.wait_response(id, ASK_TIMEOUT).await;
        let outcome = match response {
            Some(value) => {
                if let Some(result) = value.get("result") {
                    Ok(result.clone())
                } else {
                    Err(value
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .unwrap_or("brain error")
                        .to_string())
                }
            }
            None => Err("brain request timed out".to_string()),
        };
        let _ = reply.send(outcome);
        true
    } else if request.method == "session.ask" {
        stream_ask(app, sidecar, requests, deferred, &request.params).await
    } else if request.method == "research.start" {
        stream_research(app, sidecar, requests, deferred, &request.params).await
    } else {
        let _ = sidecar
            .request(&request.method, &request.params.to_string())
            .await;
        true
    }
}

/// Writes `session.ask` then pumps its stream: `agent.token` → `panel:token`,
/// the final response → `panel:complete`, errors/timeouts → `panel:error`.
/// Aborts queued meanwhile are written immediately; other requests defer until
/// the ask ends.
async fn stream_ask(
    app: &tauri::AppHandle,
    sidecar: &mut SidecarProcess,
    requests: &mut Option<UnboundedReceiver<BrainRequest>>,
    deferred: &mut VecDeque<BrainRequest>,
    params: &Value,
) -> bool {
    let _active = ActiveAskGuard::begin();
    let ask_id = sidecar.request("session.ask", &params.to_string()).await;
    let deadline = Instant::now() + ASK_TIMEOUT;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            emit(app, "panel:error", serde_json::json!({ "message": "brain timed out" }));
            return true;
        }
        let event = tokio::select! {
            state = sidecar.next_message(remaining) => AskEvent::Line(state),
            maybe = recv(requests) => match maybe {
                Some(request) if request.method == "session.abort" => AskEvent::Abort(request),
                Some(request) => AskEvent::Defer(request),
                None => AskEvent::Closed,
            },
        };
        match event {
            AskEvent::Line(LineState::Gone) => {
                emit(app, "panel:error", serde_json::json!({ "message": "brain restarted" }));
                return false;
            }
            AskEvent::Line(LineState::Idle) => {
                emit(app, "panel:error", serde_json::json!({ "message": "brain timed out" }));
                return true;
            }
            AskEvent::Line(LineState::Received(line)) => match classify_ask_line(&line, ask_id) {
                AskSignal::Token(delta) => {
                    emit(app, "panel:token", serde_json::json!({ "delta": delta }))
                }
                AskSignal::ToolStep(step, of, tool) => {
                    emit(
                        app,
                        "panel:tool_step",
                        serde_json::json!({ "step": step, "of": of, "tool": tool }),
                    );
                }
                AskSignal::Complete {
                    answer,
                    live_refs,
                    live_window,
                    live_seconds,
                    draw_ops,
                    dropped,
                } => {
                    if dropped > 0 {
                        eprintln!("ruoxi: annotations dropped {dropped} op(s)");
                    }
                    let context_row = match (&live_window, live_seconds) {
                        (Some(window), Some(seconds)) => {
                            crate::panel::live_context_row(window, seconds)
                        }
                        _ => None,
                    };
                    emit(
                        app,
                        "panel:complete",
                        serde_json::json!({
                            "answer": answer,
                            "live_source": {
                                "window": live_window,
                                "seconds": live_seconds,
                                "refs": live_refs,
                                "context_row": context_row,
                            },
                        }),
                    );
                    // R7 of `docs/prd/annotate-the-screen.md`: the read-aloud path
                    // is handed the drawing too, so a label is named in the order
                    // its op is drawn instead of the voice running ahead of it.
                    crate::annotations::speak_answer(app, &answer, &draw_ops);
                    log_episodic(app, params, &answer);
                    return true;
                }
                signal @ (AskSignal::Aborted | AskSignal::Failed(_)) => {
                    if let AskSignal::Failed(message) = &signal {
                        eprintln!("ruoxi: ask failed: {message}");
                    }
                    // The user stopped an ask: return to ready-to-ask instead of
                    // claiming the model could not be reached.
                    if let Some((event, payload)) = ask_terminal_event(&signal) {
                        emit(app, event, payload);
                    }
                    return true;
                }
                AskSignal::ResearchPlan(_) | AskSignal::Ignored => {}
            },
            AskEvent::Abort(request) => {
                let _ = sidecar
                    .request(&request.method, &request.params.to_string())
                    .await;
            }
            AskEvent::Defer(request) => deferred.push_back(request),
            AskEvent::Closed => return true,
        }
    }
}

/// Writes `research.start` then pumps its stream: `research.plan` and every
/// `agent.tool_step` reach the panel as they happen, tokens as they stream, and
/// the final brief replaces them. Esc aborts the job through `session.abort`,
/// and an aborted job ends with `panel:aborted` carrying what it already found
/// — never `panel:error`, which would throw the findings away.
struct ActiveResearchGuard;

impl ActiveResearchGuard {
    /// Takes over the queued claim: active is set before pending is cleared so
    /// `research_slot_claimed()` never reads false during the handoff.
    fn begin() -> Self {
        RESEARCH_ACTIVE.store(true, Ordering::SeqCst);
        RESEARCH_PENDING.store(false, Ordering::SeqCst);
        Self
    }
}

impl Drop for ActiveResearchGuard {
    fn drop(&mut self) {
        RESEARCH_ACTIVE.store(false, Ordering::SeqCst);
    }
}

async fn stream_research(
    app: &tauri::AppHandle,
    sidecar: &mut SidecarProcess,
    requests: &mut Option<UnboundedReceiver<BrainRequest>>,
    deferred: &mut VecDeque<BrainRequest>,
    params: &Value,
) -> bool {
    let _active = ActiveResearchGuard::begin();
    let research_id = sidecar.request("research.start", &params.to_string()).await;
    pump_research(app, sidecar, requests, deferred, research_id).await
}

async fn pump_research(
    app: &tauri::AppHandle,
    sidecar: &mut SidecarProcess,
    requests: &mut Option<UnboundedReceiver<BrainRequest>>,
    deferred: &mut VecDeque<BrainRequest>,
    research_id: u64,
) -> bool {
    let deadline = Instant::now() + RESEARCH_TIMEOUT;
    let mut progress = ResearchProgress::default();
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            emit(app, "panel:error", serde_json::json!({ "message": "research timed out" }));
            return true;
        }
        let event = tokio::select! {
            state = sidecar.next_message(remaining) => AskEvent::Line(state),
            maybe = recv(requests) => match maybe {
                Some(request) if request.method == "session.abort" => AskEvent::Abort(request),
                Some(request) => AskEvent::Defer(request),
                None => AskEvent::Closed,
            },
        };
        match event {
            AskEvent::Line(LineState::Gone) => {
                emit(app, "panel:error", serde_json::json!({ "message": "brain restarted" }));
                return false;
            }
            AskEvent::Line(LineState::Idle) => {
                emit(app, "panel:error", serde_json::json!({ "message": "research timed out" }));
                return true;
            }
            AskEvent::Line(LineState::Received(line)) => {
                let signal = classify_ask_line(&line, research_id);
                match &signal {
                    AskSignal::Token(delta) => {
                        emit(app, "panel:token", serde_json::json!({ "delta": delta }))
                    }
                    AskSignal::ToolStep(step, of, tool) => emit(
                        app,
                        "panel:tool_step",
                        serde_json::json!({ "step": step, "of": of, "tool": tool }),
                    ),
                    AskSignal::ResearchPlan(questions) => emit(
                        app,
                        "panel:research_plan",
                        serde_json::json!({ "questions": questions }),
                    ),
                    _ => {}
                }
                progress.apply(signal);
                match progress.ended.clone() {
                    Some(ResearchEnd::Complete) => {
                        emit(
                            app,
                            "panel:complete",
                            serde_json::json!({ "answer": progress.text }),
                        );
                        crate::tts::speak_answer(app, &progress.text);
                        return true;
                    }
                    Some(ResearchEnd::Aborted) => {
                        emit(
                            app,
                            "panel:aborted",
                            serde_json::json!({
                                "answer": progress.text,
                                "steps": progress.steps.len(),
                                "plan": progress.plan,
                            }),
                        );
                        return true;
                    }
                    Some(ResearchEnd::Failed(message)) => {
                        eprintln!("ruoxi: research failed: {message}");
                        emit(app, "panel:error", serde_json::json!({ "message": message }));
                        return true;
                    }
                    None => {}
                }
            }
            AskEvent::Abort(request) => {
                let _ = sidecar
                    .request(&request.method, &request.params.to_string())
                    .await;
            }
            AskEvent::Defer(request) => deferred.push_back(request),
            AskEvent::Closed => return true,
        }
    }
}

enum AskEvent {
    Line(LineState),
    Abort(BrainRequest),
    Defer(BrainRequest),
    Closed,
}

#[derive(Debug, PartialEq)]
enum AskSignal {
    Token(String),
    ToolStep(u32, u32, String),
    /// The sub-questions a research job means to answer, announced before its
    /// first search (`research.plan`).
    ResearchPlan(Vec<String>),
    /// The answer, plus the frames a live-context answer read (R5 of
    /// `docs/prd/live-companion.md`): named but never carried, so the panel
    /// can hand them to a save and the note keeps its provenance.
    ///
    /// The answer also carries the drawing the sidecar emitted beside it (R1).
    /// An op the shell cannot deserialize is dropped here rather than failing
    /// the answer: the drawing is the second channel, never the message.
    Complete {
        answer: String,
        live_refs: Vec<String>,
        live_window: Option<String>,
        live_seconds: Option<u64>,
        draw_ops: Vec<crate::annotations::DrawOp>,
        /// Ops the sidecar refused this turn (R2) — counted and surfaced in
        /// the log rather than left at the process boundary.
        dropped: u64,
    },
    /// The job stopped because the user asked it to — `ErrorCode::ABORTED`,
    /// `-32000` — which is not a failure: what it already found is kept.
    Aborted,
    Failed(String),
    Ignored,
}

/// Classifies one sidecar line seen while waiting for ask `ask_id`.
fn classify_ask_line(line: &str, ask_id: u64) -> AskSignal {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return AskSignal::Ignored;
    };
    if value.get("id").and_then(Value::as_u64) == Some(ask_id) {
        if let Some(result) = value.get("result") {
            let answer = result
                .get("answer")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let live_refs = result
                .pointer("/live_source/refs")
                .and_then(Value::as_array)
                .map(|refs| {
                    refs.iter()
                        .filter_map(|r| r.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            let live_window = result
                .pointer("/live_source/window")
                .and_then(Value::as_str)
                .map(str::to_string);
            let live_seconds = result
                .pointer("/live_source/seconds")
                .and_then(Value::as_u64);
            let draw_ops = result
                .get("draw_ops")
                .and_then(Value::as_array)
                .map(|ops| {
                    ops.iter()
                        .filter_map(|op| {
                            serde_json::from_value::<crate::annotations::DrawOp>(op.clone()).ok()
                        })
                        .collect()
                })
                .unwrap_or_default();
            let dropped = result
                .get("draw_ops_dropped")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            return AskSignal::Complete {
                answer: answer.to_string(),
                live_refs,
                live_window,
                live_seconds,
                draw_ops,
                dropped,
            };
        }
        if value.pointer("/error/code").and_then(Value::as_i64) == Some(-32000) {
            return AskSignal::Aborted;
        }
        let message = value
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or("brain error");
        return AskSignal::Failed(message.to_string());
    }
    let method = value.get("method").and_then(Value::as_str);
    if method == Some("agent.token") {
        if let Some(delta) = value.pointer("/params/delta").and_then(Value::as_str) {
            return AskSignal::Token(delta.to_string());
        }
    }
    if method == Some("research.plan") {
        let questions = value
            .pointer("/params/sub_questions")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        return AskSignal::ResearchPlan(questions);
    }
    if method == Some("agent.tool_step") {
        let step = value.pointer("/params/step").and_then(Value::as_u64).unwrap_or(0) as u32;
        let of = value.pointer("/params/of").and_then(Value::as_u64).unwrap_or(3) as u32;
        let tool = value
            .pointer("/params/tool")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        return AskSignal::ToolStep(step, of, tool);
    }
    AskSignal::Ignored
}

/// One executed research step, as the panel is told about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResearchStepLine {
    pub step: u32,
    pub of: u32,
    pub tool: String,
}

/// How a research job ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResearchEnd {
    Complete,
    /// Stopped by the user: the findings already streamed are kept, not erased.
    Aborted,
    Failed(String),
}

/// The panel's view of one research job, built from the sidecar's stream.
///
/// `text` is what the panel has been shown. It accumulates tokens and is kept
/// when the job is aborted — Esc stops the job, it does not throw away the part
/// of the brief that had already arrived (`docs/prd/research-assistant.md` R6).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ResearchProgress {
    pub plan: Vec<String>,
    pub steps: Vec<ResearchStepLine>,
    pub text: String,
    pub ended: Option<ResearchEnd>,
}

impl ResearchProgress {
    fn apply(&mut self, signal: AskSignal) {
        match signal {
            AskSignal::Token(delta) => self.text.push_str(&delta),
            AskSignal::ToolStep(step, of, tool) => self.steps.push(ResearchStepLine {
                step,
                of,
                tool,
            }),
            AskSignal::ResearchPlan(questions) => self.plan = questions,
            AskSignal::Complete { answer, .. } => {
                self.text = answer;
                self.ended = Some(ResearchEnd::Complete);
            }
            // The abort keeps `text` exactly as it is: that is the finding the
            // panel already has, and the reason the user can stop a long job.
            AskSignal::Aborted => self.ended = Some(ResearchEnd::Aborted),
            AskSignal::Failed(message) => self.ended = Some(ResearchEnd::Failed(message)),
            AskSignal::Ignored => {}
        }
    }
}

/// Awaits the next queued request, or stays pending forever when the supervisor
/// never received the link.
async fn recv(rx: &mut Option<UnboundedReceiver<BrainRequest>>) -> Option<BrainRequest> {
    match rx {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

fn capture_router(app: &tauri::AppHandle) -> Option<Arc<dyn RequestRouter>> {
    use tauri::Manager;
    let dir = app.path().app_data_dir().ok()?;
    let store = crate::capture_store::CaptureStore::open(&dir).ok()?;
    let memory = crate::memory::MemoryStore::open(&dir).ok()?;
    Some(Arc::new(ChainedRouter(vec![
        Arc::new(crate::capture_store::CaptureRouter::new(store)),
        Arc::new(crate::memory::MemoryRouter::new(Arc::new(memory))),
    ])))
}

/// Tries each router in order; the first that knows the method answers.
struct ChainedRouter(Vec<Arc<dyn RequestRouter>>);

impl RequestRouter for ChainedRouter {
    fn route(&self, method: &str, params: &Value) -> Result<Value, String> {
        for router in &self.0 {
            if router.handles(method) {
                return router.route(method, params);
            }
        }
        Err(format!("unknown method: {method}"))
    }
}

/// R5 of `docs/prd/live-companion.md`: an answer grounded in the live buffer is
/// the user's own screen, and it is not a record until they ask for it. Its
/// provenance rides with the answer instead, so a save records which frames it
/// used.
fn remembers_turn(params: &Value) -> bool {
    match params.get("live_context").and_then(Value::as_array) {
        Some(frames) => frames.is_empty(),
        None => true,
    }
}

/// Episodic auto-log (RFC-0006 §4.3): every completed ask becomes a diary
/// entry referencing its captures. Never agent-writable.
fn log_episodic(app: &tauri::AppHandle, params: &Value, answer: &str) {
    if !remembers_turn(params) {
        return;
    }
    use tauri::Manager;
    let Ok(dir) = app.path().app_data_dir() else {
        return;
    };
    let Ok(store) = crate::memory::MemoryStore::open(&dir) else {
        return;
    };
    let question = params
        .get("transcript")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let captures = params
        .get("capture_ids")
        .and_then(|v| v.as_array())
        .map(|ids| {
            ids.iter()
                .filter_map(|id| id.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let mut entry = crate::memory::MemoryEntry::new(
        crate::memory::MemoryType::Episodic,
        format!("Q: {question}\nA: {answer}"),
    );
    entry.source_refs = captures;
    if let Err(e) = store.write(&entry) {
        eprintln!("ruoxi: episodic log failed: {e}");
    }
}

fn emit(app: &tauri::AppHandle, event: &str, payload: Value) {
    if let Err(e) = app.emit(event, payload) {
        eprintln!("ruoxi: {event} emit failed: {e}");
    }
}

pub enum LineState {
    /// No output before the deadline passed.
    Idle,
    /// stdout closed or unreadable: the child is gone.
    Gone,
    /// A line arrived within the deadline.
    Received(String),
}

pub struct SidecarProcess {
    child: Child,
    stdin: ChildStdin,
    lines: tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    next_id: u64,
    router: Option<Arc<dyn RequestRouter>>,
}

impl SidecarProcess {
    pub fn spawn(
        settings: &settings::Settings,
        workspace: Option<std::path::PathBuf>,
    ) -> io::Result<Self> {
        let mut command = Command::new(&settings.sidecar_command);
        command
            .args(&settings.sidecar_args)
            .envs(crate::llm::env_for_sidecar(settings))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true);
        if let Some(dir) = &workspace {
            command.env("RUOXI_WORKSPACE", dir);
        }
        let mut child = command.spawn()?;
        eprintln!(
            "ruoxi: brain sidecar spawned ({} {:?}, pid {:?}, workspace {:?})",
            settings.sidecar_command, settings.sidecar_args, child.id(), workspace
        );
        let (stdin, stdout) = match (child.stdin.take(), child.stdout.take()) {
            (Some(stdin), Some(stdout)) => (stdin, stdout),
            _ => {
                return Err(io::Error::other("sidecar stdio was not piped"));
            }
        };
        Ok(Self {
            child,
            stdin,
            lines: BufReader::new(stdout).lines(),
            next_id: 0,
            router: None,
        })
    }

    pub fn with_router(mut self, router: Arc<dyn RequestRouter>) -> Self {
        self.router = Some(router);
        self
    }

    /// Sends a request and returns the id used for matching the response.
    pub async fn request(&mut self, method: &str, params_json: &str) -> u64 {
        self.next_id += 1;
        let line = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"{method}\",\"params\":{params_json}}}\n",
            self.next_id
        );
        let _ = self.stdin.write_all(line.as_bytes()).await;
        self.next_id
    }

    pub async fn ping(&mut self, timeout: Duration) -> bool {
        let id = self.request("ping", "{}").await;
        self.wait_response(id, timeout).await.is_some()
    }

    /// Reads until the response for `want_id` arrives; notifications seen on
    /// the way are skipped. Returns `None` on timeout, EOF, or IO error.
    pub async fn wait_response(
        &mut self,
        want_id: u64,
        timeout: Duration,
    ) -> Option<serde_json::Value> {
        let deadline = Instant::now() + timeout;
        loop {
            let now = Instant::now();
            let remaining = if deadline > now {
                deadline - now
            } else {
                return None;
            };
            match self.next_message(remaining).await {
                LineState::Idle | LineState::Gone => return None,
                LineState::Received(line) => {
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) {
                        if value.get("id").and_then(|v| v.as_u64()) == Some(want_id) {
                            return Some(value);
                        }
                    }
                }
            }
        }
    }

    /// Yields the next non-request line; inbound JSON-RPC requests from the
    /// brain are routed and answered inline, never surfaced to the caller.
    pub async fn next_message(&mut self, within: Duration) -> LineState {
        loop {
            match self.next_line(within).await {
                LineState::Idle => return LineState::Idle,
                LineState::Gone => return LineState::Gone,
                LineState::Received(line) => {
                    if !self.answer_if_request(&line).await {
                        return LineState::Received(line);
                    }
                }
            }
        }
    }

    pub async fn next_line(&mut self, within: Duration) -> LineState {
        match tokio::time::timeout(within, self.lines.next_line()).await {
            Err(_elapsed) => LineState::Idle,
            Ok(Err(_)) | Ok(Ok(None)) => LineState::Gone,
            Ok(Ok(Some(line))) => LineState::Received(line),
        }
    }

    async fn answer_if_request(&mut self, line: &str) -> bool {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            return false;
        };
        if value.get("method").is_none() || value.get("id").is_none() {
            return false;
        }
        let method = value["method"].as_str().unwrap_or_default().to_string();
        let params = value.get("params").cloned().unwrap_or(serde_json::Value::Null);
        let id = value["id"].clone();

        let outcome = match self.router.as_ref() {
            Some(router) => router.route(&method, &params).map_err(|message| {
                serde_json::json!({ "code": -32000, "message": message })
            }),
            None => Err(serde_json::json!({
                "code": -32601,
                "message": format!("unknown method: {method}")
            })),
        };

        let response = match outcome {
            Ok(result) => serde_json::json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err(error) => serde_json::json!({ "jsonrpc": "2.0", "id": id, "error": error }),
        };
        let _ = self
            .stdin
            .write_all(format!("{response}\n").as_bytes())
            .await;
        true
    }

    pub async fn kill(&mut self) {
        let _ = self.child.kill().await;
        let _ = self.child.wait().await;
    }
}

fn set_tooltip(app: &tauri::AppHandle, text: &str) {
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc::error::TryRecvError;

    struct Heard(std::cell::RefCell<Vec<LinkAnnouncement>>);

    impl LinkAnnouncer for Heard {
        fn announce(&self, announcement: LinkAnnouncement) {
            self.0.borrow_mut().push(announcement);
        }
    }

    /// R1: the link is announced on every transition — `ready` when a
    /// generation spawns, `resting` with a phase that depends only on the
    /// restart counter while the budget is being spent.
    #[test]
    fn the_panel_hears_the_brain_leave_and_return() {
        let heard = Heard(std::cell::RefCell::new(Vec::new()));

        // A generation spawned: the panel is told the brain is back.
        announce(&heard, 0);

        // Every spent attempt within the budget says a retry is still coming…
        for restarts in 1..=MAX_RESTARTS {
            announce(&heard, restarts);
        }
        // …and the attempt past the budget says it is not.
        announce(&heard, MAX_RESTARTS + 1);

        // A revive resets the counter, and the panel hears it return.
        announce(&heard, 0);

        let expected: Vec<LinkAnnouncement> = std::iter::once(LinkAnnouncement::Ready)
            .chain((1..=MAX_RESTARTS).map(|_| {
                LinkAnnouncement::Resting(RestingPhase::Restarting)
            }))
            .chain(std::iter::once(LinkAnnouncement::Resting(
                RestingPhase::Stopped,
            )))
            .chain(std::iter::once(LinkAnnouncement::Ready))
            .collect();
        assert_eq!(*heard.0.borrow(), expected);

        // The phase is the counter's function alone, and the words are the ones
        // the panel renders (RFC-0016 §5).
        assert_eq!(phase_for(0), None);
        assert_eq!(phase_for(MAX_RESTARTS), Some(RestingPhase::Restarting));
        assert_eq!(phase_for(MAX_RESTARTS + 1), Some(RestingPhase::Stopped));
        assert_eq!(RestingPhase::Restarting.as_str(), "restarting");
        assert_eq!(RestingPhase::Stopped.as_str(), "stopped");
    }

    /// R1: the names and payload on the wire are the ones the panel listens
    /// for. `App.tsx` subscribes to `panel:resting` / `panel:ready` and reads
    /// `phase`, and the e2e specs stand in for the shell at exactly those
    /// strings, so a rename in the emit used to pass every gate and ship a
    /// banner nobody shows. This is the pure half of the emit.
    #[test]
    fn the_announcement_names_the_events_the_panel_listens_for() {
        assert_eq!(
            announcement_event(LinkAnnouncement::Ready),
            ("panel:ready", json!({}))
        );
        assert_eq!(
            announcement_event(LinkAnnouncement::Resting(RestingPhase::Restarting)),
            ("panel:resting", json!({ "phase": "restarting" }))
        );
        assert_eq!(
            announcement_event(LinkAnnouncement::Resting(RestingPhase::Stopped)),
            ("panel:resting", json!({ "phase": "stopped" }))
        );
    }

    /// R3: a restart asked for after the budget is spent supervises again
    /// with a fresh budget and announces `ready` on the next spawn; a request
    /// while a generation is alive is refused with a reason, not queued.
    #[test]
    fn a_restart_after_giving_up_supervises_again() {
        let revive = Revive::new();
        let heard = Heard(std::cell::RefCell::new(Vec::new()));

        // A generation is alive: nothing is spent, and a stray click is
        // refused with a reason the caller can read.
        assert_eq!(revive.restarts(), 0);
        assert_eq!(revive.phase(), None);
        assert_eq!(revive.revive(), Err("brain is running".to_string()));

        // The budget is still being spent: a retry is coming, so the ask is
        // refused too — it is neither queued nor acted on.
        for _ in 0..MAX_RESTARTS {
            revive.spent_attempt();
        }
        assert_eq!(revive.phase(), Some(RestingPhase::Restarting));
        assert_eq!(revive.revive(), Err("brain is running".to_string()));

        // The attempt past the budget gives up and says so.
        let spent = revive.spent_attempt();
        announce(&heard, spent);
        assert_eq!(revive.phase(), Some(RestingPhase::Stopped));

        // The panel's ask: accepted, and it resets the counter a person's
        // click pays for — the app is not relaunched to get here.
        assert_eq!(revive.revive(), Ok(()));
        assert_eq!(revive.restarts(), 0);
        assert_eq!(revive.phase(), None);

        // A second click while the revived generation is alive is refused, so
        // no second sidecar can be spawned beside it.
        assert_eq!(revive.revive(), Err("brain is running".to_string()));

        // The spawn announces `ready`, and that is what the panel hears.
        announce(&heard, revive.restarts());
        assert_eq!(
            *heard.0.borrow(),
            vec![
                LinkAnnouncement::Resting(RestingPhase::Stopped),
                LinkAnnouncement::Ready,
            ]
        );
    }

    #[test]
    fn token_notification_is_extracted() {
        let line = r#"{"jsonrpc":"2.0","method":"agent.token","params":{"answer_id":"ans_1","delta":"hi "}}"#;
        assert_eq!(
            classify_ask_line(line, 7),
            AskSignal::Token("hi ".to_string())
        );
    }

    #[test]
    fn matching_response_is_complete_and_errors_are_failed() {
        let done = r#"{"jsonrpc":"2.0","id":7,"result":{"answer_id":"ans_1","answer":"done","steps":[],"aborted":false}}"#;
        assert_eq!(
            classify_ask_line(done, 7),
            AskSignal::Complete {
                answer: "done".to_string(),
                live_refs: Vec::new(),
                live_window: None,
                live_seconds: None,
                draw_ops: Vec::new(),
                dropped: 0,
            }
        );
        // R7: the answer's drawing arrives with it, in the order the sidecar
        // emitted it, and an op that does not deserialize costs the drawing and
        // not the answer.
        let drawn = r#"{"jsonrpc":"2.0","id":7,"result":{"answer":"here","draw_ops":[{"shape":"arrow","start":[0.1,0.2],"end":[0.8,0.9]},{"shape":"label","at":[0.5,0.5],"text":"hypotenuse"},{"nonsense":true}],"draw_ops_dropped":3}}"#;
        let AskSignal::Complete {
            answer,
            draw_ops,
            dropped,
            ..
        } = classify_ask_line(drawn, 7)
        else {
            panic!("a result is a complete answer");
        };
        assert_eq!(answer, "here");
        assert_eq!(dropped, 3);
        assert_eq!(draw_ops.len(), 2);
        assert_eq!(draw_ops[0].shape, "arrow");
        assert_eq!(draw_ops[1].text.as_deref(), Some("hypotenuse"));
        // An abort is its own outcome, not a failure: the research pump keeps
        // what the job already found instead of erasing it (R6).
        let aborted = r#"{"jsonrpc":"2.0","id":7,"error":{"code":-32000,"message":"aborted by user"}}"#;
        assert_eq!(classify_ask_line(aborted, 7), AskSignal::Aborted);
        let broken = r#"{"jsonrpc":"2.0","id":7,"error":{"code":-32603,"message":"boom"}}"#;
        assert_eq!(
            classify_ask_line(broken, 7),
            AskSignal::Failed("boom".to_string())
        );
    }

    #[test]
    fn other_ids_and_junk_are_ignored() {
        let other = r#"{"jsonrpc":"2.0","id":8,"result":{"answer":"nope"}}"#;
        assert_eq!(classify_ask_line(other, 7), AskSignal::Ignored);
        assert_eq!(classify_ask_line("not json", 7), AskSignal::Ignored);
        let other_notification = r#"{"jsonrpc":"2.0","method":"agent.other","params":{}}"#;
        assert_eq!(
            classify_ask_line(other_notification, 7),
            AskSignal::Ignored
        );
    }

    /// R6 of `docs/prd/research-assistant.md`: the panel is told every step of a
    /// running job — its number out of the job's own budget, and the tool it ran
    /// — and Esc stops the job without throwing away the findings already shown.
    #[test]
    fn research_steps_reach_the_panel_and_abort_keeps_findings() {
        let mut run = ResearchProgress::default();

        // The plan leaves the sidecar before the first search.
        run.apply(classify_ask_line(
            r#"{"jsonrpc":"2.0","method":"research.plan","params":{"answer_id":"res_1","sub_questions":["who won","when"]}}"#,
            9,
        ));
        assert_eq!(run.plan, vec!["who won".to_string(), "when".to_string()]);

        // A step reaches the panel with the number and the budget the job was
        // given — 12, not the ask's 3 — and the tool that ran.
        run.apply(classify_ask_line(
            r#"{"jsonrpc":"2.0","method":"agent.tool_step","params":{"answer_id":"res_1","step":5,"of":12,"tool":"web_fetch"}}"#,
            9,
        ));
        assert_eq!(
            run.steps,
            vec![ResearchStepLine {
                step: 5,
                of: 12,
                tool: "web_fetch".to_string(),
            }]
        );

        // What has streamed so far is what the panel is showing.
        run.apply(classify_ask_line(
            r##"{"jsonrpc":"2.0","method":"agent.token","params":{"answer_id":"res_1","delta":"Findings\n- Adoption grew 40% — https://example.org/report\n"}}"##,
            9,
        ));
        let findings = run.text.clone();
        assert!(findings.contains("Adoption grew 40%"));

        // Esc: the job is aborted, and the finding it already had is still here.
        run.apply(classify_ask_line(
            r#"{"jsonrpc":"2.0","id":9,"error":{"code":-32000,"message":"aborted by user"}}"#,
            9,
        ));
        assert_eq!(run.ended, Some(ResearchEnd::Aborted));
        assert_eq!(run.text, findings);
    }

    #[test]
    fn live_refs_ride_with_the_answer_and_nothing_else() {
        // R5 of `docs/prd/live-companion.md`: an answer read from the buffer
        // hands the shell the frames it used, named but not carried, so the
        // panel can hand them to a save.
        let live = r#"{"jsonrpc":"2.0","id":7,"result":{"answer":"live","live_source":{"window":"Terminal — \"make test\"","seconds":4,"refs":["live:Terminal@1000","live:Terminal@3000"]}}}"#;
        let AskSignal::Complete {
            live_refs,
            live_window,
            live_seconds,
            ..
        } = classify_ask_line(live, 7)
        else {
            panic!("a result is a complete answer");
        };
        assert_eq!(
            live_refs,
            vec!["live:Terminal@1000".to_string(), "live:Terminal@3000".to_string()]
        );
        assert_eq!(live_window.as_deref(), Some("Terminal — \"make test\""));
        assert_eq!(live_seconds, Some(4));
        // A capture-based answer claims no live source at all.
        let plain = r#"{"jsonrpc":"2.0","id":7,"result":{"answer":"captured","live_source":{}}}"#;
        let AskSignal::Complete { live_refs, .. } = classify_ask_line(plain, 7) else {
            panic!("a result is a complete answer");
        };
        assert!(live_refs.is_empty());
    }

    /// Serialises tests that flip either process-wide turn flag (`ASK_ACTIVE`
    /// or `RESEARCH_ACTIVE`) so a sibling test cannot change `turn_is_active()`
    /// mid-assertion under the parallel runner.
    static TURN_FLAG_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn reset_turn_flags() {
        RESEARCH_ACTIVE.store(false, Ordering::SeqCst);
        RESEARCH_PENDING.store(false, Ordering::SeqCst);
        ASK_ACTIVE.store(false, Ordering::SeqCst);
    }

    #[test]
    fn a_question_accepted_for_research_reserves_the_slot_before_the_pump_starts() {
        let _serial = TURN_FLAG_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        reset_turn_flags();
        let link = BrainLink::new();
        link.set_online(true);
        let mut requests = link.take_receiver().expect("request queue");

        assert_eq!(
            crate::research::reserve_research_start("what changed?", &link),
            Ok(vec![
                crate::research::StartEffect::HideQuestionWindow,
                crate::research::StartEffect::ShowPanel,
            ]),
            "the accepted question queues the start and returns its effects"
        );
        assert!(
            research_slot_claimed(),
            "the slot is claimed at acceptance, before the supervisor pumps"
        );
        assert!(
            !research_is_active() && !turn_is_active(),
            "a queued job is not streaming yet, so Esc must not treat it as an active turn"
        );
        assert_eq!(
            crate::research::reserve_research_start("and again?", &link),
            Err("a research job is already running".to_string()),
            "a second question in the gap is refused without touching the brain"
        );
        let sent = requests.try_recv().expect("research.start queued");
        assert_eq!(sent.method, "research.start");
        assert!(
            requests.try_recv().is_err(),
            "only the first question was sent"
        );

        release_research();
        assert!(!research_slot_claimed());
        assert_eq!(
            crate::research::reserve_research_start("   ", &link),
            Err("a research job needs a question".to_string())
        );
        assert!(
            !research_slot_claimed(),
            "a refused question releases the slot for the next try"
        );
    }

    #[test]
    fn a_pending_research_job_refuses_a_second_start_without_triggering_esc_abort() {
        let _serial = TURN_FLAG_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        reset_turn_flags();
        let link = BrainLink::new();
        link.set_online(true);
        let mut requests = link.take_receiver().expect("request queue");

        claim_research().expect("the first question claims the slot");
        assert!(research_slot_claimed());
        assert!(!research_is_active());
        assert!(
            !turn_is_active(),
            "a research start queued behind an ask is not a streaming research turn"
        );
        assert!(!abort_turn_if_active(&link));
        assert!(
            matches!(requests.try_recv(), Err(TryRecvError::Empty)),
            "pending only sends no session.abort"
        );
        assert_eq!(
            claim_research(),
            Err("a research job is already running".to_string()),
            "a second question is refused while the first is pending"
        );

        {
            let _ask = ActiveAskGuard::begin();
            assert!(turn_is_active(), "the streaming ask is still abortable");
            assert!(abort_turn_if_active(&link));
        }
        let abort = requests.try_recv().expect("abort queued for the ask");
        assert_eq!(abort.method, "session.abort");

        release_research();
        assert!(!research_slot_claimed());
    }

    #[test]
    fn claim_refuses_an_active_job_without_leaving_a_pending_claim() {
        let _serial = TURN_FLAG_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        reset_turn_flags();
        RESEARCH_ACTIVE.store(true, Ordering::SeqCst);
        assert_eq!(
            claim_research(),
            Err("a research job is already running".to_string())
        );
        assert!(
            !RESEARCH_PENDING.load(Ordering::SeqCst),
            "a claim that loses to an active job releases its pending bit"
        );
        assert!(research_is_active() && research_slot_claimed());
        reset_turn_flags();
        assert!(!research_slot_claimed());
    }

    #[test]
    fn the_active_research_guard_takes_over_pending_and_clears_active_on_drop() {
        let _serial = TURN_FLAG_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        reset_turn_flags();
        claim_research().expect("queued question claims the slot");
        {
            let _active = ActiveResearchGuard::begin();
            assert!(research_is_active());
            assert!(research_slot_claimed());
            assert!(
                !RESEARCH_PENDING.load(Ordering::SeqCst),
                "the handoff leaves only the active bit set"
            );
            assert_eq!(
                claim_research(),
                Err("a research job is already running".to_string()),
                "a claim during the stream refuses and does not leave pending set"
            );
            assert!(!RESEARCH_PENDING.load(Ordering::SeqCst));
        }
        assert!(!research_is_active());
        assert!(
            !research_slot_claimed(),
            "dropping the stream guard frees the slot on every exit path"
        );
    }

    #[test]
    fn a_dropped_queued_research_start_releases_the_slot() {
        let _serial = TURN_FLAG_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        reset_turn_flags();
        let link = BrainLink::new();
        link.set_online(true);
        let mut requests = link.take_receiver().expect("request queue");
        claim_research().expect("queued question claims the slot");
        link.send("research.start", json!({ "question": "what changed?" }))
            .expect("queued");
        let mut deferred = VecDeque::new();
        deferred.push_back(requests.try_recv().expect("research.start queued"));
        assert!(research_slot_claimed());

        release_abandoned_research(&mut deferred);
        assert!(deferred.is_empty());
        assert!(
            !research_slot_claimed(),
            "a queued start dropped with its generation releases the slot"
        );

        claim_research().expect("the next question can claim again");
        let mut unrelated = VecDeque::new();
        unrelated.push_back(BrainRequest {
            method: "session.ask".to_string(),
            params: json!({}),
            reply: None,
        });
        release_abandoned_research(&mut unrelated);
        assert!(
            research_slot_claimed(),
            "dropping an unrelated request leaves the research claim alone"
        );
        release_research();
    }

    #[test]
    fn an_active_ask_turn_is_visible_to_esc_and_clears_afterwards() {
        let _serial = TURN_FLAG_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        assert!(!ask_stream_is_active());
        assert!(!turn_is_active());
        {
            let _active = ActiveAskGuard::begin();
            assert!(ask_stream_is_active());
            assert!(turn_is_active(), "Esc must abort an in-flight ask, not only research");
        }
        assert!(!ask_stream_is_active());
        assert!(!turn_is_active());
    }

    #[test]
    fn only_an_active_ask_turn_sends_the_turn_generic_abort() {
        let _serial = TURN_FLAG_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let link = BrainLink::new();
        link.set_online(true);
        let mut requests = link.take_receiver().expect("first take");
        assert!(!abort_turn_if_active(&link));
        assert!(matches!(requests.try_recv(), Err(TryRecvError::Empty)));
        {
            let _active = ActiveAskGuard::begin();
            assert!(abort_turn_if_active(&link));
        }
        let request = requests.try_recv().expect("abort queued");
        assert_eq!(request.method, "session.abort");
        assert_eq!(request.params, serde_json::json!({}));
        assert!(!abort_turn_if_active(&link));
        assert!(
            matches!(requests.try_recv(), Err(TryRecvError::Empty)),
            "abort queued only while a turn is live"
        );
    }

    #[test]
    fn an_aborted_ask_sends_the_panel_back_not_the_error_banner() {
        let line = r#"{"jsonrpc":"2.0","id":7,"error":{"code":-32000,"message":"aborted by user"}}"#;
        let signal = classify_ask_line(line, 7);
        assert_eq!(signal, AskSignal::Aborted);
        assert_eq!(
            ask_terminal_event(&signal),
            Some(("panel:ask_cancelled", json!({})))
        );
        let failed = AskSignal::Failed("boom".to_string());
        assert_eq!(
            ask_terminal_event(&failed),
            Some(("panel:error", json!({ "message": "boom" })))
        );
    }

    #[test]
    fn settings_baseline_seeds_once_and_keeps_the_first_profile() {
        let cell = std::sync::OnceLock::new();
        let mut first = settings::Settings::default();
        first.answer_length = "normal".to_string();
        assert!(seed_settings_baseline_into(&cell, first.clone()));
        let mut second = settings::Settings::default();
        second.answer_length = "short".to_string();
        assert!(!seed_settings_baseline_into(&cell, second));
        assert_eq!(*cell.get().unwrap().lock().unwrap(), first);
    }

    #[test]
    fn settings_baseline_defaults_to_the_default_profile() {
        let baseline = settings_baseline()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        assert_eq!(*baseline, settings::Settings::default());
    }

    #[test]
    fn a_live_context_turn_is_not_written_to_memory_by_itself() {
        // The first half of R5: an answer read from the live buffer is not a
        // permanent record until the user saves it.
        let live = serde_json::json!({ "transcript": "what was that?", "live_context": [{ "app": "Terminal", "at_ms": 1000 }] });
        assert!(!remembers_turn(&live));
        // An ordinary ask, or one with an empty buffer, keeps its diary entry.
        let plain = serde_json::json!({ "transcript": "what was that?" });
        assert!(remembers_turn(&plain));
        let empty = serde_json::json!({ "transcript": "what was that?", "live_context": [] });
        assert!(remembers_turn(&empty));
    }
}
