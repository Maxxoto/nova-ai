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
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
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
const MAX_RESTARTS: u32 = 5;

pub async fn run(app: tauri::AppHandle, link: BrainLink) {
    let mut restarts: u32 = 0;
    // Taken once so queued requests survive sidecar respawns.
    let mut requests = link.take_receiver();
    loop {
        supervise_once(&app, &link, &mut requests).await;
        restarts += 1;
        if restarts > MAX_RESTARTS {
            set_tooltip(&app, "Ruoxi — resting (brain offline — restart app)");
            return;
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
                handle_request(app, &mut sidecar, requests, &mut deferred, request).await
            }
        };
        if !alive {
            break;
        }
    }

    link.set_online(false);
    sidecar.kill().await;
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
                    draw_ops,
                    live_refs,
                    context_row,
                } => {
                    emit(
                        app,
                        "panel:complete",
                        serde_json::json!({
                            "answer": answer,
                            "live_source": { "refs": live_refs },
                            "context_row": context_row.map(|row| row.to_json()),
                        }),
                    );
                    // R5 of `docs/prd/coach-the-game.md`: the guide this answer
                    // cites is remembered for the one keystroke that opens it,
                    // and an answer that cites none clears the last one so the
                    // key cannot open a guide the answer on screen does not name.
                    match crate::guide::remember(&answer) {
                        Some(link) => emit(
                            app,
                            "guide:cited",
                            serde_json::json!({ "url": link.url() }),
                        ),
                        None => emit(app, "guide:cited", serde_json::json!({ "url": null })),
                    }
                    // R7 of `docs/prd/annotate-the-screen.md`: the read-aloud path
                    // is handed the drawing too, so a label is named in the order
                    // its op is drawn instead of the voice running ahead of it.
                    crate::annotations::speak_answer(app, &answer, &draw_ops);
                    log_episodic(app, params, &answer);
                    return true;
                }
                AskSignal::Failed(message) => {
                    eprintln!("ruoxi: ask failed: {message}");
                    emit(app, "panel:error", serde_json::json!({ "message": message }));
                    return true;
                }
                AskSignal::Ignored => {}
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
    /// The answer, with the drawing the sidecar emitted beside it (R1). An op
    /// the shell cannot deserialize is dropped here rather than failing the
    /// answer: the drawing is the second channel, never the message.
    ///
    /// `live_refs` is who the answer read (R5 of `docs/prd/live-companion.md`):
    /// the frames it was grounded in, named but never carried, so the panel can
    /// hand them to a save and the note keeps its provenance. `context_row` is
    /// the row that same answer shows (R6): the window and the seconds the
    /// answer used, in place of the capture row.
    Complete {
        answer: String,
        draw_ops: Vec<crate::annotations::DrawOp>,
        live_refs: Vec<String>,
        context_row: Option<crate::panel::PanelContextRow>,
    },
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
            let live_refs = result
                .pointer("/live_source/refs")
                .and_then(Value::as_array)
                .map(|refs| {
                    refs.iter()
                        .filter_map(|r| r.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            // R6 of `docs/prd/live-companion.md`: the same source names the
            // panel's context row. An answer with no live source carries no
            // row, and the panel keeps the capture row it already draws.
            let context_row = result
                .pointer("/live_source/window")
                .and_then(Value::as_str)
                .map(|window| {
                    let seconds = result
                        .pointer("/live_source/seconds")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    crate::panel::live_context_row(window, seconds)
                });
            return AskSignal::Complete {
                answer: answer.to_string(),
                draw_ops,
                live_refs,
                context_row,
            };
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

/// Episodic auto-log (RFC-0006 §4.3): every completed ask becomes a diary
/// entry referencing its captures. Never agent-writable.
///
/// R5 of `docs/prd/live-companion.md` closes the door on one kind of turn: an
/// answer grounded in the live buffer is the user's own screen, and it is not a
/// record until they ask for it. Its provenance rides with the answer instead,
/// so a save records which frames it used.
fn remembers_turn(params: &Value) -> bool {
    match params.get("live_context").and_then(Value::as_array) {
        Some(frames) => frames.is_empty(),
        None => true,
    }
}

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
                draw_ops: Vec::new(),
                live_refs: Vec::new(),
                context_row: None,
            }
        );
        // R7: the answer's drawing arrives with it, in the order the sidecar
        // emitted it, and an op that does not deserialize costs the drawing and
        // not the answer.
        let drawn = r#"{"jsonrpc":"2.0","id":7,"result":{"answer":"here","draw_ops":[{"shape":"arrow","start":[0.1,0.2],"end":[0.8,0.9]},{"shape":"label","at":[0.5,0.5],"text":"hypotenuse"},{"nonsense":true}]}}"#;
        let AskSignal::Complete {
            answer, draw_ops, ..
        } = classify_ask_line(drawn, 7)
        else {
            panic!("a result is a complete answer");
        };
        assert_eq!(answer, "here");
        assert_eq!(draw_ops.len(), 2);
        assert_eq!(draw_ops[0].shape, "arrow");
        assert_eq!(draw_ops[1].text.as_deref(), Some("hypotenuse"));
        let aborted = r#"{"jsonrpc":"2.0","id":7,"error":{"code":-32000,"message":"aborted by user"}}"#;
        assert_eq!(
            classify_ask_line(aborted, 7),
            AskSignal::Failed("aborted by user".to_string())
        );
    }

    #[test]
    fn live_refs_ride_with_the_answer_and_nothing_else() {
        // R5 of `docs/prd/live-companion.md`: an answer read from the buffer
        // hands the shell the frames it used, named but not carried, so the
        // panel can hand them to a save.
        let live = r#"{"jsonrpc":"2.0","id":7,"result":{"answer":"live","live_source":{"window":"Terminal — \"make test\"","seconds":4,"refs":["live:Terminal@1000","live:Terminal@3000"]}}}"#;
        let AskSignal::Complete { live_refs, .. } = classify_ask_line(live, 7) else {
            panic!("a result is a complete answer");
        };
        assert_eq!(
            live_refs,
            vec!["live:Terminal@1000".to_string(), "live:Terminal@3000".to_string()]
        );
        // R6: the same payload names the panel's context row for that answer,
        // so the panel says which window and how long instead of drawing a
        // capture it never had.
        let AskSignal::Complete { context_row, .. } = classify_ask_line(live, 7) else {
            panic!("a result is a complete answer");
        };
        let row = context_row.expect("a live answer carries a context row");
        assert!(row.live, "the row has to say it is live context");
        assert_eq!(row.label, "Terminal — \"make test\" — last 4 s");
        // A capture-based answer claims no live source at all — and no row, so
        // the panel keeps its own capture row.
        let plain = r#"{"jsonrpc":"2.0","id":7,"result":{"answer":"captured","live_source":{}}}"#;
        let AskSignal::Complete {
            live_refs,
            context_row,
            ..
        } = classify_ask_line(plain, 7)
        else {
            panic!("a result is a complete answer");
        };
        assert!(live_refs.is_empty());
        assert!(context_row.is_none(), "a capture answer was given a live row");
    }

    #[test]
    fn a_live_context_turn_is_not_written_to_memory_by_itself() {
        // The first half of R5: an answer read from the live buffer is not a
        // permanent record until the user saves it.
        let live = serde_json::json!({ "transcript": "what was that?", "live_context": [{ "app": "Terminal", "at_ms": 1000 }] });
        assert!(!remembers_turn(&live), "a live-context turn was auto-remembered");
        let capture = serde_json::json!({ "transcript": "what is this?", "capture_ids": ["cap_1"] });
        assert!(remembers_turn(&capture), "a captured turn stopped being logged");
        let empty = serde_json::json!({ "transcript": "hello", "live_context": [] });
        assert!(remembers_turn(&empty), "an empty buffer turned logging off");
        let bare = serde_json::json!({ "transcript": "hello" });
        assert!(remembers_turn(&bare), "a plain turn stopped being logged");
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
}
