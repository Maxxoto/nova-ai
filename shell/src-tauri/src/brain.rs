//! Brain link (M0 wiring): the bridge between Tauri commands and the
//! supervised sidecar pump. Commands queue `BrainRequest`s here; the
//! supervisor (`crate::supervisor`) takes the receiver once and writes them
//! to the sidecar, streaming `session.ask` back as panel events.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

pub struct BrainRequest {
    pub method: String,
    pub params: Value,
    /// Set for request/response round-trips (e.g. `config.test`); `None`
    /// leaves handling to the pump (asks stream as panel events).
    pub reply: Option<std::sync::mpsc::Sender<Result<Value, String>>>,
}

#[derive(Clone)]
pub struct BrainLink {
    tx: Arc<UnboundedSender<BrainRequest>>,
    online: Arc<AtomicBool>,
    receiver: Arc<Mutex<Option<UnboundedReceiver<BrainRequest>>>>,
}

impl BrainLink {
    pub fn new() -> Self {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        Self {
            tx: Arc::new(tx),
            online: Arc::new(AtomicBool::new(false)),
            receiver: Arc::new(Mutex::new(Some(rx))),
        }
    }

    /// Hands the request queue to the supervisor exactly once; `None` on
    /// subsequent calls (the pump never gets a second receiver).
    pub fn take_receiver(&self) -> Option<UnboundedReceiver<BrainRequest>> {
        self.receiver.lock().unwrap().take()
    }

    pub fn set_online(&self, value: bool) {
        self.online.store(value, Ordering::Relaxed);
    }

    pub fn is_online(&self) -> bool {
        self.online.load(Ordering::Relaxed)
    }

    pub fn send(&self, method: &str, params: Value) -> Result<(), String> {
        if !self.is_online() {
            return Err("brain offline".to_string());
        }
        self.tx
            .send(BrainRequest {
                method: method.to_string(),
                params,
                reply: None,
            })
            .map_err(|_| "brain offline".to_string())
    }

    /// Blocking request/response round-trip through the sidecar pump.
    pub fn rpc(&self, method: &str, params: Value) -> Result<Value, String> {
        let (reply, inbox) = std::sync::mpsc::channel();
        self.tx
            .send(BrainRequest {
                method: method.to_string(),
                params,
                reply: Some(reply),
            })
            .map_err(|_| "brain offline".to_string())?;
        inbox
            .recv_timeout(std::time::Duration::from_secs(20))
            .map_err(|_| "request timed out".to_string())?
    }
}

/// R1: the typed ask carries the same length the voice ask does. The app
/// handle is injected by Tauri, so the WebView's `invoke` args are unchanged.
/// Split from the command so a unit test can exercise the route payload
/// without a live `AppHandle`.
fn send_session_ask(
    brain: &BrainLink,
    settings: &crate::settings::Settings,
    transcript: String,
    capture_ids: Vec<String>,
) -> Result<(), String> {
    let mut params = crate::ask::with_answer_length(
        json!({ "transcript": transcript, "capture_ids": capture_ids }),
        &settings.answer_length,
    );
    // R2 of `docs/prd/live-companion.md`: a typed ask with no capture is
    // grounded in the live buffer when it holds frames.
    crate::live_context::attach_to_ask(&mut params, settings.live_context.enabled);
    brain.send("session.ask", params)
}

#[tauri::command]
pub fn session_ask(
    app: tauri::AppHandle,
    brain: tauri::State<BrainLink>,
    transcript: String,
    capture_ids: Vec<String>,
) -> Result<(), String> {
    let settings = crate::settings::load(&app);
    send_session_ask(&brain, &settings, transcript, capture_ids)
}

/// Sends a research job over the existing brain link. A research job needs a
/// non-empty spoken question, and the sidecar plans, searches and reads pages
/// from there (`docs/prd/research-assistant.md` R6). Shared by the registered
/// `research_start` command and the panel's Research-mode take.
pub fn send_research(brain: &BrainLink, question: String) -> Result<(), String> {
    if question.trim().is_empty() {
        return Err("a research job needs a question".to_string());
    }
    let (method, params) = crate::ask::research_request(&question);
    brain.send(method, params)
}

/// Starts a research job: the sidecar plans, searches and reads pages, and the
/// supervisor streams the plan, every step and the brief into the panel
/// (`docs/prd/research-assistant.md` R6). The question is the user's; the step
/// budget is the job's own.
#[tauri::command]
pub fn research_start(brain: tauri::State<BrainLink>, question: String) -> Result<(), String> {
    send_research(&brain, question)
}

#[tauri::command]
pub fn session_abort(brain: tauri::State<BrainLink>) -> Result<(), String> {
    brain.send("session.abort", json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_link_rejects_requests() {
        let link = BrainLink::new();
        assert_eq!(
            link.send("session.ask", json!({})),
            Err("brain offline".to_string())
        );
    }

    #[test]
    fn online_link_queues_and_yields_once() {
        let link = BrainLink::new();
        link.set_online(true);
        assert!(link.send("session.ask", json!({"transcript": "hi"})).is_ok());
        let mut rx = link.take_receiver().expect("first take");
        assert!(link.take_receiver().is_none());
        let request = rx.try_recv().expect("queued request");
        assert_eq!(request.method, "session.ask");
        assert_eq!(request.params["transcript"], "hi");
    }

    /// R1: the typed `session.ask` command builds its payload through the one
    /// length helper, so `normal` reaches the brain and an unknown stored value
    /// leaves as `short`.
    #[test]
    fn the_typed_session_ask_route_carries_the_saved_answer_length() {
        let link = BrainLink::new();
        link.set_online(true);

        let mut normal = crate::settings::Settings::default();
        normal.answer_length = "normal".to_string();
        normal.live_context.enabled = false;
        send_session_ask(
            &link,
            &normal,
            "why did it fail".to_string(),
            vec!["cap_1".to_string()],
        )
        .expect("normal ask queues");

        let mut unknown = crate::settings::Settings::default();
        unknown.answer_length = "verbose".to_string();
        unknown.live_context.enabled = false;
        send_session_ask(&link, &unknown, "and now".to_string(), Vec::new())
            .expect("unknown ask queues");

        let mut rx = link.take_receiver().expect("receiver");
        let first = rx.try_recv().expect("first ask queued");
        assert_eq!(first.method, "session.ask");
        assert_eq!(first.params["answer_length"], json!("normal"));
        assert_eq!(first.params["transcript"], json!("why did it fail"));
        assert_eq!(first.params["capture_ids"], json!(["cap_1"]));

        let second = rx.try_recv().expect("second ask queued");
        assert_eq!(second.params["answer_length"], json!("short"));
        assert_eq!(second.params["transcript"], json!("and now"));
    }
}
