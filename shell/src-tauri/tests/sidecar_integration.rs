//! Cross-language integration tests: the Rust supervisor driving the REAL
//! Python brain sidecar (`python -m app.interfaces.sidecar`) over stdio.
//!
//! Falls back to a `uv` ephemeral environment when the system python lacks
//! pydantic, so the tests run on bare CI boxes too.

use std::path::PathBuf;
use std::process::Command as StdCommand;
use std::time::Duration;

use nova_shell::settings::Settings;
use nova_shell::supervisor::{LineState, SidecarProcess};

const ASK_TIMEOUT: Duration = Duration::from_secs(30);

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|shell| shell.parent())
        .map(PathBuf::from)
        .expect("src-tauri sits at <repo>/shell/src-tauri")
}

fn system_python_has_pydantic() -> bool {
    StdCommand::new("python3")
        .args(["-c", "import pydantic"])
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

fn test_sidecar_settings() -> Settings {
    std::env::set_var("PYTHONPATH", repo_root().join("src"));
    std::env::set_var("RUOXI_LLM_MOCK", "1");
    let mut settings = if system_python_has_pydantic() {
        Settings::default()
    } else {
        Settings {
            sidecar_command: "uv".to_string(),
            sidecar_args: vec![
                "run".to_string(),
                "--no-project".to_string(),
                "--with".to_string(),
                "pydantic".to_string(),
                "python".to_string(),
                "-m".to_string(),
                "app.interfaces.sidecar".to_string(),
            ],
            ..Settings::default()
        }
    };
    // The privacy-first default gates answers; the mock path must not be gated.
    settings.offline = false;
    settings
}

/// A sidecar and the workspace that has to outlive it. The brain restores its
/// panel thread from `RUOXI_WORKSPACE` at startup, so a test that spawns it
/// without one writes into the developer's `~/.nova`; each spawn owns a temp
/// directory instead, dropped with the sidecar.
struct TestSidecar {
    sidecar: SidecarProcess,
    _workspace: tempfile::TempDir,
}

async fn spawn_test_sidecar() -> TestSidecar {
    let settings = test_sidecar_settings();
    let workspace = tempfile::tempdir().expect("test workspace must be creatable");
    let sidecar = SidecarProcess::spawn(&settings, Some(workspace.path().to_path_buf()))
        .expect("python sidecar must spawn");
    TestSidecar {
        sidecar,
        _workspace: workspace,
    }
}

#[tokio::test]
async fn python_sidecar_answers_ping() {
    let work = tokio::time::timeout(ASK_TIMEOUT, async {
        let mut spawned = spawn_test_sidecar().await;
        let alive = spawned.sidecar.ping(Duration::from_secs(10)).await;
        spawned.sidecar.kill().await;
        alive
    });
    assert!(work.await.is_ok_and(|alive| alive), "ping must round-trip");
}

#[tokio::test]
async fn python_sidecar_streams_tokens_then_final_answer() {
    let work = tokio::time::timeout(ASK_TIMEOUT, async {
        let mut spawned = spawn_test_sidecar().await;
        let id = spawned
            .sidecar
            .request(
                "session.ask",
                r#"{"transcript":"integration check","capture_ids":[]}"#,
            )
            .await;
        let mut tokens = 0u32;
        loop {
            match spawned.sidecar.next_message(Duration::from_secs(10)).await {
                LineState::Received(line) => {
                    let value: serde_json::Value = serde_json::from_str(&line).expect("valid json");
                    if value.get("id").and_then(|v| v.as_u64()) == Some(id) {
                        let answer = value["result"]["answer"].as_str().unwrap_or_default();
                        let answer_id = value["result"]["answer_id"].as_str().unwrap_or_default();
                        spawned.sidecar.kill().await;
                        return Some((tokens, answer.to_string(), answer_id.to_string()));
                    }
                    if value.get("method").and_then(|m| m.as_str()) == Some("agent.token") {
                        tokens += 1;
                    }
                }
                _ => {
                    spawned.sidecar.kill().await;
                    return None;
                }
            }
        }
    });
    let (tokens, answer, answer_id) = work
        .await
        .expect("ask completes within timeout")
        .expect("final response with streamed tokens");
    assert!(tokens >= 1, "expected at least one agent.token");
    assert!(answer.contains("integration check"));
    assert!(answer_id.starts_with("ans_"));
}

#[tokio::test]
async fn python_sidecar_can_be_respawned_after_kill() {
    let work = tokio::time::timeout(ASK_TIMEOUT, async {
        let mut first = spawn_test_sidecar().await;
        let healthy = first.sidecar.ping(Duration::from_secs(10)).await;
        first.sidecar.kill().await;

        let mut second = spawn_test_sidecar().await;
        let healthy_after = second.sidecar.ping(Duration::from_secs(10)).await;
        second.sidecar.kill().await;
        (healthy, healthy_after)
    });
    assert!(
        work.await.is_ok_and(|(before, after)| before && after),
        "sidecar must ping before and after respawn"
    );
}
