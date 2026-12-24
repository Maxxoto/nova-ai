//! LLM config (RFC-0007): user-supplied OpenAI-compatible endpoint via the
//! Python brain's LiteLLM adapter. Non-secret parts persist in settings.json;
//! the API key lives in the macOS Keychain and is injected as env vars when
//! the brain sidecar spawns — never written to disk in plaintext.

use std::time::Duration;

use keyring::Entry;
use serde_json::Value;

use crate::brain::BrainLink;
use crate::settings::LlmSettings;

/// The macOS Keychain service both entries live in. One declaration for the
/// app, shared with the search key (`search.rs`): two copies of this string are
/// two ways to land the same key in different services.
pub(crate) const KEYCHAIN_SERVICE: &str = "com.ruoxi.shell";
const KEYCHAIN_USER: &str = "llm-api-key";

/// The account this module's Keychain entry occupies. Exposed so the search key
/// can prove it is a second entry (`search::KEYCHAIN_USER_SEARCH`) and not this
/// one — clearing the search key must never clear the key that answers.
pub fn keychain_user() -> &'static str {
    KEYCHAIN_USER
}
pub const ENV_BASE_URL: &str = "RUOXI_LLM_BASE_URL";
pub const ENV_API_KEY: &str = "RUOXI_LLM_API_KEY";
pub const ENV_MODEL: &str = "RUOXI_LLM_MODEL";
pub const ENV_VISION_MODEL: &str = "RUOXI_LLM_VISION_MODEL";
pub const ENV_OFFLINE: &str = "RUOXI_OFFLINE";
/// research-assistant R7: the Obsidian vault a research brief is filed into.
/// Resolved from Settings by the shell (meeting-secretary R5 owns the folder),
/// so the brain reads a path that was validated rather than one it guessed.
pub const ENV_VAULT_PATH: &str = "RUOXI_VAULT_PATH";

fn keychain_entry() -> Result<Entry, String> {
    Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_USER).map_err(|e| format!("keychain unavailable: {e}"))
}

pub fn stored_api_key() -> Option<String> {
    keychain_entry().ok()?.get_password().ok()
}

/// How long the spawn path waits for the Keychain before giving up on the key
/// this round. An unanswered access prompt must never starve the supervisor —
/// while it blocked, the brain never spawned and logged nothing at all.
const KEYCHAIN_READ_TIMEOUT: Duration = Duration::from_secs(3);

/// Keychain read that cannot block the caller indefinitely. The read runs on
/// its own thread; if it is still waiting when the timeout expires (an access
/// prompt is up), the brain spawns without the key, and the waiter recycles
/// the brain once the user answers — so the key lands without an app restart.
fn stored_api_key_bounded() -> Option<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let key = stored_api_key();
        if tx.send(key.clone()).is_err() {
            // The spawn already gave up waiting: the prompt was answered
            // afterwards, so take the key into a fresh brain generation.
            if key.is_some() {
                eprintln!("ruoxi: keychain answered late — recycling the brain with the key");
                crate::supervisor::request_brain_restart();
            }
        }
    });
    match rx.recv_timeout(KEYCHAIN_READ_TIMEOUT) {
        Ok(key) => key,
        Err(_) => {
            eprintln!(
                "ruoxi: keychain read still waiting (access prompt?) — spawning the brain without the key"
            );
            None
        }
    }
}

/// Env vars injected at sidecar spawn; empty when unconfigured.
pub fn env_for_sidecar(settings: &crate::settings::Settings) -> Vec<(String, String)> {
    let mut env = env_from_parts(settings, stored_api_key_bounded());
    // The search key travels with the model key: `WebSearchTool` reads
    // `BRAVE_API_KEY` from the same environment (research-assistant R1).
    env.extend(crate::search::env_for_key(
        crate::search::stored_search_key_bounded(),
    ));
    env
}

/// Fields injected here are mirrored by `settings::brain_recycle_needed`;
/// add any new spawn-read field to both sites.
fn env_from_parts(
    settings: &crate::settings::Settings,
    stored_key: Option<String>,
) -> Vec<(String, String)> {
    let mut env = vec![(ENV_OFFLINE.to_string(), settings.offline.to_string())];
    if !settings.llm.base_url.is_empty() {
        env.push((ENV_BASE_URL.to_string(), settings.llm.base_url.clone()));
    }
    if let Some(key) = stored_key {
        env.push((ENV_API_KEY.to_string(), key));
    }
    if !settings.llm.model.is_empty() {
        env.push((ENV_MODEL.to_string(), settings.llm.model.clone()));
    }
    if !settings.llm.vision_model.is_empty() {
        env.push((
            ENV_VISION_MODEL.to_string(),
            settings.llm.vision_model.clone(),
        ));
    }
    if let Some(vault) = settings.vault_path.as_deref() {
        env.push((
            ENV_VAULT_PATH.to_string(),
            vault.display().to_string(),
        ));
    }
    env
}

/// Pure half of `llm_save_config`: writes the endpoint/models into a profile
/// without emitting `settings:changed` or requesting a recycle (RFC-0025).
pub(crate) fn apply_llm_config(
    settings: &mut crate::settings::Settings,
    base_url: &str,
    model: &str,
    vision_model: &str,
    api_key_written: bool,
) {
    let had_key = settings.llm.api_key_set || api_key_written;
    settings.llm = LlmSettings {
        base_url: base_url.trim().to_string(),
        model: model.trim().to_string(),
        vision_model: vision_model.trim().to_string(),
        api_key_set: had_key,
    };
}

/// Pure half of `llm_clear_api_key`: clears the stored flag without emitting
/// `settings:changed` or requesting a recycle (RFC-0025).
pub(crate) fn apply_llm_key_cleared(settings: &mut crate::settings::Settings) {
    settings.llm.api_key_set = false;
}

#[tauri::command]
pub fn llm_save_config(
    app: tauri::AppHandle,
    base_url: String,
    model: String,
    vision_model: String,
    api_key: Option<String>,
) -> Result<LlmSettings, String> {
    let api_key_written = api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .is_some();
    if let Some(key) = api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        keychain_entry()?.set_password(key).map_err(|e| format!("keychain write failed: {e}"))?;
    }
    let saved = crate::settings::update(&app, |settings| {
        apply_llm_config(
            settings,
            &base_url,
            &model,
            &vision_model,
            api_key_written,
        );
        settings.clone()
    })?;
    // The write is silent (no `settings:changed` event by design), so refresh
    // the listener baseline or a later per-use save would look like a change.
    crate::supervisor::sync_settings_baseline(
        crate::supervisor::settings_baseline(),
        &saved,
    );
    Ok(saved.llm)
}

#[tauri::command]
pub fn llm_clear_api_key(app: tauri::AppHandle) -> Result<LlmSettings, String> {
    keychain_entry()?
        .delete_credential()
        .or_else(|e| match e {
            keyring::Error::NoEntry => Ok(()),
            other => Err(other),
        })
        .map_err(|e| format!("keychain delete failed: {e}"))?;
    let cleared = crate::settings::update(&app, |settings| {
        apply_llm_key_cleared(settings);
        settings.clone()
    })?;
    crate::supervisor::sync_settings_baseline(
        crate::supervisor::settings_baseline(),
        &cleared,
    );
    Ok(cleared.llm)
}

/// Round-trips `config.test` through the brain, which performs a 1-token
/// LiteLLM call. Explicit params (freshly typed in the UI) override the
/// spawn-time env config, so a new key can be verified before saving.
#[tauri::command]
pub fn llm_test(
    brain: tauri::State<BrainLink>,
    base_url: Option<String>,
    model: Option<String>,
    api_key: Option<String>,
) -> Result<Value, String> {
    brain.rpc(
        "config.test",
        serde_json::json!({
            "base_url": base_url.unwrap_or_default(),
            "model": model.unwrap_or_default(),
            "api_key": api_key.unwrap_or_default(),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_carries_only_the_offline_flag_until_configured() {
        let settings = crate::settings::Settings::default();
        assert_eq!(
            env_from_parts(&settings, None),
            vec![(ENV_OFFLINE.to_string(), "true".to_string())]
        );
    }

    #[test]
    fn env_carries_the_stored_key_when_configured() {
        let settings = crate::settings::Settings::default();
        assert_eq!(
            env_from_parts(&settings, Some("k".to_string())),
            vec![
                (ENV_OFFLINE.to_string(), "true".to_string()),
                (ENV_API_KEY.to_string(), "k".to_string()),
            ]
        );
    }

    #[test]
    fn env_carries_the_vault_when_one_is_configured() {
        let mut settings = crate::settings::Settings::default();
        assert!(
            !env_from_parts(&settings, None)
                .iter()
                .any(|(name, _)| name == ENV_VAULT_PATH),
            "no vault, no env var"
        );
        settings.vault_path = Some(std::path::PathBuf::from("/Users/me/Obsidian/Brain"));
        assert_eq!(
            env_from_parts(&settings, None),
            vec![
                (ENV_OFFLINE.to_string(), "true".to_string()),
                (
                    ENV_VAULT_PATH.to_string(),
                    "/Users/me/Obsidian/Brain".to_string()
                ),
            ]
        );
    }
}
