//! Settings persistence (M0): JSON file in the app data dir.
//! RFC-0002 §4.2 — tray lifecycle configuration surface.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::login_item;

fn default_dismiss_hotkey() -> String {
    crate::hotkeys::DISMISS_ACCELERATOR.to_string()
}

// Slot order follows `hotkeys::ALL_ACCELERATORS`: Region, Window, Fullscreen.
fn default_capture_region_hotkey() -> String {
    crate::hotkeys::ALL_ACCELERATORS[0].to_string()
}

fn default_capture_window_hotkey() -> String {
    crate::hotkeys::ALL_ACCELERATORS[1].to_string()
}

fn default_capture_fullscreen_hotkey() -> String {
    crate::hotkeys::ALL_ACCELERATORS[2].to_string()
}

fn default_sidecar_command() -> String {
    "python3".to_string()
}

fn default_sidecar_args() -> Vec<String> {
    vec!["-m".to_string(), "app.interfaces.sidecar".to_string()]
}

impl Settings {
    /// True while the sidecar config is still the untouched `python3 -m`
    /// default — the signal to prefer the frozen brain bundled with the app.
    pub fn sidecar_is_default(&self) -> bool {
        self.sidecar_command == "python3"
            && self.sidecar_args == vec!["-m".to_string(), "app.interfaces.sidecar".to_string()]
    }
}

fn default_ping_interval_secs() -> u64 {
    5
}

/// Privacy-first default: "start with nothing leaving this Mac", so a fresh
/// (or upgraded, offline-field-less) settings file starts offline.
fn default_true() -> bool {
    true
}

fn default_answer_length() -> String {
    "short".to_string()
}

fn default_theme() -> String {
    "system".to_string()
}

fn default_default_scope() -> String {
    "window".to_string()
}

/// Panel placement (settings.html "Panel placement"): "near" the capture or
/// at a "fixed" anchor.
fn default_panel_placement() -> String {
    "near".to_string()
}

/// Fixed-position anchor cell of the 3×3 grid (design `is-<anchor>` classes).
fn default_panel_anchor() -> String {
    "tr".to_string()
}

/// The surface a capture opens as: the mini mark by default — a capture
/// stays out of the way until asked for the full panel. (The design
/// prototype opens as the panel; defaulting to mini is a deliberate product
/// choice.)
fn default_panel_open_as() -> String {
    "mini".to_string()
}

/// Voice-ask chord per the design convention (⌥⇧V); stored settings keep
/// their own binding, this only seeds fresh (or unrecoverable) profiles.
fn default_ptt_hotkey() -> String {
    "Alt+Shift+V".to_string()
}

fn default_stt() -> SttSettings {
    SttSettings {
        model: String::new(),
        backend: default_stt_backend(),
        flash_attn: default_stt_flash_attn(),
        language: default_stt_language(),
    }
}

/// The language a transcript is taken in (PRD `transcribe-my-language` R1).
/// `auto` asks the model to detect one, which is what every profile has done
/// until now: the setting exists so a meeting in Indonesian can be pinned to
/// `id` instead of re-detected per window.
fn default_stt_language() -> String {
    "auto".to_string()
}

/// Which ggml backend the speech engine runs on (PRD `gpu-speech-backend` R3).
/// `auto` lets the build, the recorded verdict and Low Power Mode decide;
/// `metal` and `blas` force one, the first for measurement and the second as
/// the escape hatch.
fn default_stt_backend() -> String {
    "auto".to_string()
}

/// Whether the engine decodes with flash attention (RFC-0013 §4.5, §9 R6).
/// `auto` is the recorded constant, not a third opinion: the setting exists so
/// a profile can choose the other graph, and silence means the measurement's
/// own answer.
fn default_stt_flash_attn() -> String {
    "auto".to_string()
}

fn default_tts() -> TtsSettings {
    TtsSettings {
        voice: String::new(),
        model: String::new(),
        rate: default_tts_rate(),
        backend: default_tts_backend(),
        flash_attn: default_tts_flash_attn(),
        language: default_tts_language(),
    }
}

/// The language a fresh profile speaks (RFC-0014 §4.6): the only one whose
/// voices are in the pack, taken from the enum so the store and the picker
/// cannot name two different values.
fn default_tts_language() -> String {
    crate::tts_voice::TtsLanguage::En.name().to_string()
}

/// The device a fresh profile speaks on (RFC-0014 §4.2): the one
/// `tts_backend::DEFAULT_TTS_BACKEND` names, so the settings default and the
/// engine's default cannot drift apart.
fn default_tts_backend() -> String {
    crate::tts_backend::DEFAULT_TTS_BACKEND.name().to_string()
}

/// The fused-attention policy a fresh profile runs under (RFC-0014 §4.2): the
/// one `tts_backend::DEFAULT_FLASH_ATTN` names, so the settings default and the
/// engine's default cannot drift apart.
fn default_tts_flash_attn() -> String {
    crate::tts_backend::DEFAULT_FLASH_ATTN.name().to_string()
}

/// Speaking rate multiplier (1.0× = the engine's normal pace).
fn default_tts_rate() -> f64 {
    1.0
}

fn default_llm() -> LlmSettings {
    LlmSettings {
        base_url: String::new(),
        model: String::new(),
        vision_model: String::new(),
        api_key_set: false,
    }
}

/// Bytes in a gibibyte — the unit `formatBytes` shows capture sizes in, so a
/// `quota_gb` of 5 reads as "5 GB" to the same person the Settings window
/// reports the store's size to.
const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// RFC-0003 §4.7's "default 5 GB" soft cap, in bytes.
pub const DEFAULT_QUOTA_BYTES: u64 = 5 * 1024 * 1024 * 1024;

fn default_quota_gb() -> f64 {
    DEFAULT_QUOTA_BYTES as f64 / GIB
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SttSettings {
    #[serde(default)]
    pub model: String,
    /// `auto` | `metal` | `blas` (PRD R3, RFC-0012 §4.2). Absent from an older
    /// `settings.json` reads as `auto`, so an upgraded profile makes the same
    /// decision a fresh one does. Exposing it as a Settings row is a later
    /// PRD; this is the value that PRD would write.
    #[serde(default = "default_stt_backend")]
    pub backend: String,
    /// `auto` | `on` | `off` — whisper.cpp's flash attention (RFC-0013 §4.5,
    /// §9 R6). `auto` reads `stt_backend::RECORDED_FLASH_ATTN`, so a profile
    /// that says nothing decodes the graph the measurement recorded, and a
    /// profile that wants the faster graph says `on` instead of rebuilding the
    /// product. A closed list for the same reason `language` is one: an
    /// unreadable value falls back to `auto` and `normalize` rewrites it, so a
    /// typo can never pin a graph nobody asked for.
    #[serde(default = "default_stt_flash_attn")]
    pub flash_attn: String,
    /// `auto` | `en` | `id` (PRD `transcribe-my-language` R1). A closed list,
    /// because the value reaches a speech engine that transcribes in whatever
    /// it is handed: an unknown value reads as `auto` and `normalize` rewrites
    /// it, so a typo can never pick a language nobody asked for.
    #[serde(default = "default_stt_language")]
    pub language: String,
}

impl SttSettings {
    /// The language the engine will be handed, as the closed variant rather
    /// than the stored string: `auto` for an unknown value, so nothing below
    /// this line has to interpret a setting.
    pub fn language(&self) -> crate::stt_language::SttLanguage {
        crate::stt_language::SttLanguage::from_setting(&self.language)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TtsSettings {
    #[serde(default)]
    pub voice: String,
    #[serde(default)]
    pub model: String,
    #[serde(default = "default_tts_rate")]
    pub rate: f64,
    /// `tts.backend` (RFC-0014 §5): `metal` or `cpu`, resolved once at engine
    /// load by `tts_backend::resolve`. Kept as the raw string the way the
    /// other enums are, so an unreadable value is a typo `normalize` repairs
    /// rather than a load that cannot deserialize.
    #[serde(default = "default_tts_backend")]
    pub backend: String,
    /// `tts.flash_attn` (RFC-0014 §4.4, §5): `on` or `off`, resolved once at
    /// engine load by `tts_backend::resolve_flash_attn` into ONNX Runtime's
    /// process-wide fused-attention policy. Raw string for the same reason
    /// `backend` is: a value this build does not name is a typo to repair, not
    /// a profile that cannot be read.
    #[serde(default = "default_tts_flash_attn")]
    pub flash_attn: String,
    /// `tts.language` (RFC-0014 §4.6, §5): the closed set of languages the app
    /// can speak, `en` today. Raw string for the same reason `backend` is, and
    /// the language the voice default is read from, so a profile cannot hold an
    /// English voice under a language whose voices are not in the pack.
    #[serde(default = "default_tts_language")]
    pub language: String,
}

/// Non-secret LLM config; the API key lives in the macOS Keychain and is
/// injected as an env var when the brain sidecar spawns (RFC-0007 §BrainConfig).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LlmSettings {
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub vision_model: String,
    #[serde(default)]
    pub api_key_set: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    #[serde(default)]
    pub launch_at_login: bool,
    #[serde(default)]
    pub pause_captures: bool,
    #[serde(default = "default_true")]
    pub offline: bool,
    #[serde(default = "default_true")]
    pub needs_onboarding: bool,
    #[serde(default = "default_capture_region_hotkey")]
    pub capture_region_hotkey: String,
    #[serde(default = "default_capture_window_hotkey")]
    pub capture_window_hotkey: String,
    #[serde(default = "default_capture_fullscreen_hotkey")]
    pub capture_fullscreen_hotkey: String,
    #[serde(default = "default_dismiss_hotkey")]
    pub dismiss_hotkey: String,
    #[serde(default)]
    pub read_aloud: bool,
    #[serde(default = "default_answer_length")]
    pub answer_length: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default = "default_default_scope")]
    pub default_scope: String,
    #[serde(default = "default_panel_placement")]
    pub panel_placement: String,
    #[serde(default = "default_panel_anchor")]
    pub panel_anchor: String,
    #[serde(default = "default_panel_open_as")]
    pub panel_open_as: String,
    /// Dragged panel origin in AppKit bottom-left logical points — exactly
    /// the space `panel::place_panel` places in. Written by the native drag
    /// watcher together with `panel_placement = "custom"`.
    #[serde(default)]
    pub panel_custom_x: Option<f64>,
    #[serde(default)]
    pub panel_custom_y: Option<f64>,
    /// Preferred whole-screen display (xcap monitor id); `None` keeps the
    /// original behavior — the display under the cursor.
    #[serde(default)]
    pub fullscreen_display_id: Option<u32>,
    #[serde(default = "default_ptt_hotkey")]
    pub ptt_hotkey: String,
    #[serde(default = "default_sidecar_command")]
    pub sidecar_command: String,
    #[serde(default = "default_sidecar_args")]
    pub sidecar_args: Vec<String>,
    #[serde(default = "default_ping_interval_secs")]
    pub ping_interval_secs: u64,
    #[serde(default = "default_stt")]
    pub stt: SttSettings,
    #[serde(default = "default_tts")]
    pub tts: TtsSettings,
    #[serde(default = "default_llm")]
    pub llm: LlmSettings,
    /// What the person has been looking at (R1 of `docs/prd/live-companion.md`):
    /// the rolling window of recent frames, off until they turn it on. Absent
    /// from an older `settings.json` reads as off, with a 60 s window.
    #[serde(default)]
    pub live_context: crate::live_context::LiveContextSettings,
    /// How the answer's drawings are painted — colour, stroke width and
    /// lifetime (R5 of `docs/prd/annotate-the-screen.md`). Absent from an
    /// older `settings.json` reads as the built-in defaults: red, medium,
    /// six seconds.
    #[serde(default)]
    pub annotation: crate::annotations::AnnotationSettings,
    /// How hard a watched window is polled (R1 of
    /// `docs/prd/coach-the-game.md`): the frame budget, one frame per two
    /// seconds by default. Absent from an older `settings.json` reads as that
    /// default.
    #[serde(default)]
    pub watch: crate::watcher::WatchSettings,
    /// RFC-0009 §5 `retention_days`: how many days a capture is kept before the
    /// store trims it. `None` keeps everything (RFC-0003 §4.7's "auto-delete
    /// window" is the opt-in part); absent from an older `settings.json` reads
    /// as `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention_days: Option<u32>,
    /// RFC-0009 §5 `quota_gb`: the soft cap on the capture store's bytes.
    #[serde(default = "default_quota_gb")]
    pub quota_gb: f64,
    /// R5: the Obsidian vault a meeting note is written into. `None` means no
    /// vault is configured, so nothing is written outside the capture store.
    /// Set only through `set_vault_path`, which stores the absolute path it
    /// validated — never re-derived from a relative string at write time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vault_path: Option<PathBuf>,
    /// RFC-0019 §4.5: when on (default), a closed meeting asks the brain for a
    /// grounded structured digest; when off, the shell writes the existing
    /// flat-transcript note unchanged.
    #[serde(default = "default_true")]
    pub meeting_context_summary: bool,
    /// research-assistant R1: a Brave Search key is on file in the Keychain. The
    /// key itself is never in this file — only the fact that the Settings row
    /// should read "stored in Keychain" on the next launch.
    #[serde(default)]
    pub search_key_set: bool,
    /// Live conversation provider choice, chosen voice and whether a Resemble
    /// key is on file in the Keychain. The live connection stays preconfigured.
    #[serde(default)]
    pub live_conversation: crate::live_conversation::LiveConversationSettings,
}

static CAPTURE_REGION_HOTKEY_LOGGED: OnceLock<()> = OnceLock::new();
static CAPTURE_WINDOW_HOTKEY_LOGGED: OnceLock<()> = OnceLock::new();
static CAPTURE_FULLSCREEN_HOTKEY_LOGGED: OnceLock<()> = OnceLock::new();
static PTT_HOTKEY_LOGGED: OnceLock<()> = OnceLock::new();
static DISMISS_HOTKEY_LOGGED: OnceLock<()> = OnceLock::new();

/// Equality over the shared accelerator normalization (`ptt_conflict` with one
/// candidate): symmetric, reflexive, and order/alias-insensitive, so it is a
/// valid equality for every hotkey slot, not only capture-vs-PTT.
fn hotkeys_equal(a: &str, b: &str) -> bool {
    crate::hotkeys::ptt_conflict(a, &[b])
}

fn log_replaced_hotkey(guard: &OnceLock<()>, field: &str, replaced: &str, replacement: &str) {
    if guard.set(()).is_ok() {
        eprintln!("ruoxi: {field} {replaced:?} -> {replacement:?} (unmappable or colliding)");
    }
}

impl Settings {
    /// RFC-0024 §4.6: keep the five global shortcuts mappable and distinct on
    /// every load. Capture slots normalize first (Region → Window → Fullscreen),
    /// then push-to-talk and dismiss, and any capture slot holding a key that
    /// push-to-talk or dismiss needed gives it up and re-walks the capture
    /// slots until all five chords are distinct.
    fn normalize_hotkeys(&mut self) {
        let defaults = crate::hotkeys::ALL_ACCELERATORS;
        let ptt_default = default_ptt_hotkey();
        let dismiss_default = default_dismiss_hotkey();
        let original_region = self.capture_region_hotkey.clone();
        let original_window = self.capture_window_hotkey.clone();
        let original_fullscreen = self.capture_fullscreen_hotkey.clone();
        let original_ptt = self.ptt_hotkey.clone();
        let original_dismiss = self.dismiss_hotkey.clone();

        let mut capture = [
            original_region.clone(),
            original_window.clone(),
            original_fullscreen.clone(),
        ];
        let mut ptt = original_ptt.clone();
        let mut dismiss = original_dismiss.clone();

        let mut converged = false;
        for _ in 0..4 {
            // Step 1: walk capture slots in Region → Window → Fullscreen order.
            let mut accepted: Vec<String> = Vec::new();
            for i in 0..3 {
                let invalid = capture[i].trim().is_empty()
                    || crate::hotkeys::ptt_keycode(&capture[i]).is_none();
                if invalid {
                    capture[i] = defaults[i].to_string();
                }
                if accepted.iter().any(|a| hotkeys_equal(&capture[i], a)) {
                    // Own default first, then the other two defaults in
                    // Region → Window → Fullscreen order.
                    let order: [&str; 3] = match i {
                        0 => [defaults[0], defaults[1], defaults[2]],
                        1 => [defaults[1], defaults[0], defaults[2]],
                        _ => [defaults[2], defaults[0], defaults[1]],
                    };
                    for candidate in order {
                        if !accepted.iter().any(|a| hotkeys_equal(candidate, a)) {
                            capture[i] = candidate.to_string();
                            break;
                        }
                    }
                }
                accepted.push(capture[i].clone());
            }

            // Step 2: push-to-talk then dismiss, each resetting to its own
            // default when blank, unmappable, or equal to an accepted chord.
            let ptt_other_valid = !dismiss.trim().is_empty()
                && crate::hotkeys::ptt_keycode(&dismiss).is_some();
            if ptt.trim().is_empty()
                || crate::hotkeys::ptt_keycode(&ptt).is_none()
                || accepted.iter().any(|a| hotkeys_equal(&ptt, a))
                || (ptt_other_valid && hotkeys_equal(&ptt, &dismiss))
            {
                ptt = ptt_default.clone();
            }
            if dismiss.trim().is_empty()
                || crate::hotkeys::ptt_keycode(&dismiss).is_none()
                || accepted.iter().any(|a| hotkeys_equal(&dismiss, a))
                || hotkeys_equal(&dismiss, &ptt)
            {
                dismiss = dismiss_default.clone();
            }

            // Step 3: a capture slot holding the chord PTT or dismiss needed
            // yields its own default so the capture pass can re-walk.
            let mut moved = false;
            for i in 0..3 {
                if hotkeys_equal(&capture[i], &ptt) || hotkeys_equal(&capture[i], &dismiss) {
                    capture[i] = defaults[i].to_string();
                    moved = true;
                }
            }
            if !moved {
                converged = true;
                break;
            }
        }
        debug_assert!(
            converged,
            "hotkey normalization did not converge in 4 passes"
        );
        if !converged {
            eprintln!("ruoxi: hotkey normalization did not converge in 4 passes");
        }

        self.capture_region_hotkey = capture[0].clone();
        self.capture_window_hotkey = capture[1].clone();
        self.capture_fullscreen_hotkey = capture[2].clone();
        self.ptt_hotkey = ptt;
        self.dismiss_hotkey = dismiss;

        if self.capture_region_hotkey != original_region {
            log_replaced_hotkey(
                &CAPTURE_REGION_HOTKEY_LOGGED,
                "capture_region_hotkey",
                &original_region,
                &self.capture_region_hotkey,
            );
        }
        if self.capture_window_hotkey != original_window {
            log_replaced_hotkey(
                &CAPTURE_WINDOW_HOTKEY_LOGGED,
                "capture_window_hotkey",
                &original_window,
                &self.capture_window_hotkey,
            );
        }
        if self.capture_fullscreen_hotkey != original_fullscreen {
            log_replaced_hotkey(
                &CAPTURE_FULLSCREEN_HOTKEY_LOGGED,
                "capture_fullscreen_hotkey",
                &original_fullscreen,
                &self.capture_fullscreen_hotkey,
            );
        }
        if self.ptt_hotkey != original_ptt {
            log_replaced_hotkey(
                &PTT_HOTKEY_LOGGED,
                "ptt_hotkey",
                &original_ptt,
                &self.ptt_hotkey,
            );
        }
        if self.dismiss_hotkey != original_dismiss {
            log_replaced_hotkey(
                &DISMISS_HOTKEY_LOGGED,
                "dismiss_hotkey",
                &original_dismiss,
                &self.dismiss_hotkey,
            );
        }
    }

    /// Resets any unrecognized enum-ish string to its default. Callers may
    /// trust `load` output; `set_settings` round-trips whatever the UI sends.
    pub fn normalize(&mut self) {
        if !matches!(self.answer_length.as_str(), "short" | "normal") {
            self.answer_length = default_answer_length();
        }
        if !matches!(self.theme.as_str(), "system" | "dawn" | "night") {
            self.theme = default_theme();
        }
        if !matches!(self.default_scope.as_str(), "window" | "fullscreen") {
            self.default_scope = default_default_scope();
        }
        if !matches!(self.panel_placement.as_str(), "near" | "fixed" | "custom") {
            self.panel_placement = default_panel_placement();
        }
        if !is_panel_anchor(&self.panel_anchor) {
            self.panel_anchor = default_panel_anchor();
        }
        if !matches!(self.panel_open_as.as_str(), "mini" | "panel") {
            self.panel_open_as = default_panel_open_as();
        }
        if !self.tts.rate.is_finite() || !(0.5..=2.0).contains(&self.tts.rate) {
            self.tts.rate = default_tts_rate();
        }
        // R3 (kokoro-one-voice): a device this build does not name must never
        // reach the engine, where it would be read as "the default" while the
        // profile says something else. Two values, and the typo is rewritten.
        if !matches!(self.tts.backend.as_str(), "metal" | "cpu") {
            self.tts.backend = default_tts_backend();
        }
        // R6 (kokoro-one-voice): the flash-attention key is the other half of
        // the rollback §4.5 promises, so it is repaired here for the same
        // reason `backend` is — the profile keeps a value the engine can read,
        // and `off` survives as a choice rather than being mistaken for the
        // default. An unreadable value never reaches the engine.
        if !matches!(self.tts.flash_attn.as_str(), "on" | "off") {
            self.tts.flash_attn = default_tts_flash_attn();
        }
        // R7 (kokoro-one-voice): the language is the closed set RFC-0014 §4.6
        // defines, and the voice default is read from it. Interpreting the
        // string and writing its name back normalises the value in one place,
        // the way `stt_language` already does, so a value from a newer build
        // cannot select a language whose voices are not in the pack.
        let language = crate::tts_voice::TtsLanguage::from_setting(&self.tts.language);
        self.tts.language = language.name().to_string();
        // R2 (kokoro-one-voice): a profile that still carries a macOS voice
        // name (`Tingting`) would reach Kokoro as `Voice not found` on every
        // read-aloud. There is one voice vocabulary now, so a voice the
        // catalogue does not name becomes the language default, and one line
        // says what was replaced (RFC-0014 §4.6, §5). R7 narrowed this from
        // "a Kokoro-shaped id" to "an id the catalogue offers": `af_sarah`
        // is real and is not on the list, so it is replaced with a reason
        // rather than a different voice appearing one day with no explanation.
        // A `+`-joined mix is not a catalogue entry but is a voice the engine
        // parses, so it stays a choice (R2's own test). The `engine` key beside
        // it is dropped at deserialization by R1, so it cannot select a second
        // engine.
        if !self.tts.voice.is_empty() && !crate::tts_voice::is_offered(&self.tts.voice) {
            let replaced = std::mem::take(&mut self.tts.voice);
            self.tts.voice = crate::tts_voice::default_voice(language).to_string();
            eprintln!(
                "ruoxi: tts voice {replaced} -> {} (not in the catalogue)",
                self.tts.voice
            );
        }
        if !matches!(self.stt.backend.as_str(), "auto" | "metal" | "blas") {
            self.stt.backend = default_stt_backend();
        }
        if !matches!(self.stt.flash_attn.as_str(), "auto" | "on" | "off") {
            self.stt.flash_attn = default_stt_flash_attn();
        }
        // The closed set is `SttLanguage`'s own: interpreting the string and
        // writing its name back normalises any value in one place, so a fourth
        // language is added to the enum and nowhere else (review, PR #79
        // finding 5).
        self.stt.language =
            crate::stt_language::SttLanguage::from_setting(&self.stt.language)
                .name()
                .to_string();
        self.normalize_hotkeys();
        if !self.quota_gb.is_finite() || self.quota_gb <= 0.0 {
            self.quota_gb = default_quota_gb();
        }
        self.live_context.normalize();
        self.live_conversation.normalize();
        self.annotation.normalize();
        self.watch.normalize();
    }

    /// The soft cap the capture store trims to, in bytes.
    pub fn quota_bytes(&self) -> u64 {
        (self.quota_gb * GIB).round() as u64
    }

    /// The two retention keys as the capture store's own policy, so the cap
    /// and the window the person configured are what an insert trims to.
    pub fn retention_policy(&self) -> crate::capture_store::RetentionPolicy {
        crate::capture_store::RetentionPolicy {
            window_days: self.retention_days,
            quota_bytes: self.quota_bytes(),
        }
    }
}

fn is_panel_anchor(anchor: &str) -> bool {
    matches!(
        anchor,
        "tl" | "tc" | "tr" | "ml" | "mc" | "mr" | "bl" | "bc" | "br"
    )
}

/// True only when a field the sidecar reads at spawn differs between two
/// profiles (RFC-0025 §4.1, §5): offline mode, the LLM endpoint/models, the
/// vault path, the sidecar command/arguments and the ping interval. Every
/// other preference is read per use and needs no respawn.
///
/// Keep this list in sync with the spawn environment in
/// `llm::env_from_parts` and the sidecar command setup in
/// `supervisor.rs`; a new spawn-read field belongs in both places.
pub fn brain_recycle_needed(before: &Settings, after: &Settings) -> bool {
    before.offline != after.offline
        || before.llm.base_url != after.llm.base_url
        || before.llm.model != after.llm.model
        || before.llm.vision_model != after.llm.vision_model
        || before.vault_path != after.vault_path
        || before.sidecar_command != after.sidecar_command
        || before.sidecar_args != after.sidecar_args
        || before.ping_interval_secs != after.ping_interval_secs
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            launch_at_login: false,
            pause_captures: false,
            offline: true,
            needs_onboarding: true,
            capture_region_hotkey: default_capture_region_hotkey(),
            capture_window_hotkey: default_capture_window_hotkey(),
            capture_fullscreen_hotkey: default_capture_fullscreen_hotkey(),
            dismiss_hotkey: default_dismiss_hotkey(),
            read_aloud: false,
            answer_length: default_answer_length(),
            theme: default_theme(),
            default_scope: default_default_scope(),
            panel_placement: default_panel_placement(),
            panel_anchor: default_panel_anchor(),
            panel_open_as: default_panel_open_as(),
            panel_custom_x: None,
            panel_custom_y: None,
            fullscreen_display_id: None,
            ptt_hotkey: default_ptt_hotkey(),
            sidecar_command: default_sidecar_command(),
            sidecar_args: default_sidecar_args(),
            ping_interval_secs: default_ping_interval_secs(),
            stt: default_stt(),
            tts: default_tts(),
            llm: default_llm(),
            live_context: crate::live_context::LiveContextSettings::default(),
            annotation: crate::annotations::AnnotationSettings::default(),
            watch: crate::watcher::WatchSettings::default(),
            retention_days: None,
            quota_gb: default_quota_gb(),
            vault_path: None,
            meeting_context_summary: true,
            search_key_set: false,
            live_conversation: crate::live_conversation::LiveConversationSettings::default(),
        }
    }
}

/// R5 — a picked vault is a folder that already exists on this Mac, named by an
/// absolute path. Checked where it is picked so a stale or wrong path is
/// refused while the person is looking at the row that set it, instead of at
/// write time, when the meeting is over and the transcript is already on disk.
/// Returns the canonical absolute path the note writer should use.
pub fn validate_vault_path(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err(format!(
            "vault path must be absolute, got {}",
            path.display()
        ));
    }
    if !path.exists() {
        return Err(format!("vault does not exist: {}", path.display()));
    }
    if !path.is_dir() {
        return Err(format!("vault is not a directory: {}", path.display()));
    }
    path.canonicalize()
        .map_err(|e| format!("vault path is unreadable: {} ({e})", path.display()))
}

/// R2 (RFC-0033 §4.2): validate the brain sidecar command before it is saved.
/// A path must be absolute and name an existing regular executable file; a
/// bare name resolves on the inherited GUI `PATH`. The exact default is
/// accepted when a bundled brain exists, so a Python-free packaged Mac can
/// still save its untouched default. Returns the spelling and cleaned
/// arguments to store (the command is trimmed, each argument trimmed and
/// empty tokens dropped).
pub fn validate_sidecar_config(
    command: &str,
    args: &[String],
    bundled_brain: bool,
) -> Result<(String, Vec<String>), String> {
    let path_var = std::env::var_os("PATH");
    validate_sidecar_config_with_path(command, args, bundled_brain, path_var.as_deref())
}

fn validate_sidecar_config_with_path(
    command: &str,
    args: &[String],
    bundled_brain: bool,
    path_var: Option<&std::ffi::OsStr>,
) -> Result<(String, Vec<String>), String> {
    let command = command.trim();
    if command.is_empty() {
        return Err(
            "sidecar command is empty — enter the Python executable, for example /path/.venv/bin/python"
                .to_string(),
        );
    }
    let args: Vec<String> = args
        .iter()
        .map(|arg| arg.trim())
        .filter(|arg| !arg.is_empty())
        .map(str::to_string)
        .collect();

    let is_exact_default = command == "python3"
        && args.len() == 2
        && args[0] == "-m"
        && args[1] == "app.interfaces.sidecar";
    if bundled_brain && is_exact_default {
        return Ok((command.to_string(), args));
    }

    let looks_like_path = command.contains('/') || (cfg!(windows) && command.contains('\\'));
    if looks_like_path {
        let path = Path::new(command);
        if !path.is_absolute() {
            return Err(format!(
                "sidecar command must be an absolute path: {command}"
            ));
        }
        validate_sidecar_path(command, path)?;
        return Ok((command.to_string(), args));
    }

    if let Some(path_var) = path_var {
        for directory in std::env::split_paths(path_var) {
            if directory.as_os_str().is_empty() {
                continue;
            }
            if is_executable_file(&directory.join(command)) {
                return Ok((command.to_string(), args));
            }
        }
    }
    Err(format!(
        "sidecar command not found on PATH: {command} — use an absolute path"
    ))
}

fn validate_sidecar_path(command: &str, path: &Path) -> Result<(), String> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(_) => {
            return Err(format!("sidecar command does not exist: {command}"));
        }
    };
    if !metadata.is_file() {
        return Err(format!("sidecar command is not a file: {command}"));
    }
    if !is_executable_metadata(&metadata) {
        return Err(format!("sidecar command is not executable: {command}"));
    }
    Ok(())
}

fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path)
        .map(|metadata| metadata.is_file() && is_executable_metadata(&metadata))
        .unwrap_or(false)
}

#[cfg(unix)]
fn is_executable_metadata(metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable_metadata(_metadata: &fs::Metadata) -> bool {
    true
}

/// Validates and applies the sidecar config inside one locked profile update,
/// so a refusal returns before anything is mutated and the saved profile is
/// left untouched (R2).
fn apply_sidecar_config(
    settings: &mut Settings,
    command: &str,
    args: &[String],
    bundled_brain: bool,
) -> Result<(), String> {
    let (command, args) = validate_sidecar_config(command, args, bundled_brain)?;
    settings.sidecar_command = command;
    settings.sidecar_args = args;
    Ok(())
}

/// R3 (RFC-0033 §4.2, §5): announce one successful sidecar save through the
/// window event and let the `settings:changed` listener decide whether the
/// spawn-read change needs a brain recycle. A validation refusal returns the
/// error without emitting, so a refused save never announces an unapplied state.
fn finish_sidecar_config_save(
    result: Result<Settings, String>,
    emit: impl FnOnce(&Settings),
) -> Result<Settings, String> {
    let saved = result?;
    emit(&saved);
    Ok(saved)
}

fn settings_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    use tauri::Manager;
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("app data dir unavailable: {e}"))?;
    Ok(dir.join("settings.json"))
}

pub fn load(app: &tauri::AppHandle) -> Settings {
    match settings_path(app) {
        Ok(path) => read_path(&path),
        Err(_) => Settings::default(),
    }
}

/// Reads the profile without creating anything, preserving the cause when the
/// file exists but cannot be read or parsed. `NotFound` is `Ok(None)` so a
/// caller that only reads settings defaults to no vault; any other error is
/// returned rather than misreported as an unconfigured profile (RFC-0020 §5).
pub fn read_path_checked(path: &Path) -> Result<Option<Settings>, String> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("read settings {}: {e}", path.display())),
    };
    let mut settings: Settings = serde_json::from_str(&text)
        .map_err(|e| format!("settings {} is invalid JSON: {e}", path.display()))?;
    settings.normalize();
    Ok(Some(settings))
}

/// The profile as the file holds it, normalized — the read half of the seam a
/// test drives, so the write rule below is proved without a live app handle.
fn read_path(path: &Path) -> Settings {
    read_path_checked(path).ok().flatten().unwrap_or_default()
}

/// One write lock for the whole profile (PR #120 review, finding 3).
///
/// Every writer used to read the profile, change one field and write the whole
/// struct back, so a value another writer saved between the read and the write
/// was overwritten with the pre-change copy: a voice saved while a device
/// rebuild ran could put the old `backend` and `flash_attn` back. `save` takes
/// this lock so two writes cannot interleave, and [`update`] takes it across
/// its read as well, so a writer's snapshot cannot predate a write that has
/// already landed. Writers that hold a value across an `await` keep doing that
/// outside the lock and call [`update`] once they know what to write.
static PROFILE_WRITE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn write_lock() -> std::sync::MutexGuard<'static, ()> {
    // A poisoned lock still owns a usable profile file; recover instead of
    // panicking in the middle of a save.
    PROFILE_WRITE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the profile, applies `change` to it and writes it back under the one
/// write lock, so a writer never saves a snapshot it read before another
/// writer's write landed (PR #120 review, finding 3). `change` returns whatever
/// the caller needs — usually a field of the settings it just saved — and runs
/// while the lock is held, so it must not await or call back into `update`.
///
/// There is deliberately no whole-struct `save` any more: a caller holding a
/// `Settings` it read earlier is exactly the lost update this lock exists to
/// stop, so a writer has to say which fields it owns.
pub fn update<T>(
    app: &tauri::AppHandle,
    change: impl FnOnce(&mut Settings) -> T,
) -> Result<T, String> {
    let path = settings_path(app)?;
    update_path(&path, change)
}

fn update_path<T>(
    path: &Path,
    change: impl FnOnce(&mut Settings) -> T,
) -> Result<T, String> {
    let _writing = write_lock();
    let mut settings = read_path(path);
    let before = settings.clone();
    let out = change(&mut settings);
    if settings != before {
        write_path(path, &settings)?;
    }
    Ok(out)
}

/// The write half of the seam. Callers hold [`PROFILE_WRITE`] already.
///
/// The profile is replaced atomically: the serialized JSON goes to a sibling
/// temp file first, then a rename puts it in place, so a crash (or a bare
/// `load` racing the write) never sees a truncated file the parse fallback
/// would silently reset to defaults (PR #233 review, finding 2).
fn write_path(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create data dir: {e}"))?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    let mut temp_name = path.as_os_str().to_os_string();
    temp_name.push(".tmp");
    let temp = PathBuf::from(temp_name);
    fs::write(&temp, text).map_err(|e| format!("write settings: {e}"))?;
    if let Err(e) = fs::rename(&temp, path) {
        let _ = fs::remove_file(&temp);
        return Err(format!("replace settings: {e}"));
    }
    Ok(())
}

#[tauri::command]
pub fn get_settings(app: tauri::AppHandle) -> Result<Settings, String> {
    Ok(load(&app))
}

/// R5 — the vault row in Settings. The picked folder is validated before it is
/// saved, so a folder that is gone or a file that is not a folder comes back to
/// the row that picked it, and the stored value is the absolute path the note
/// writer will use. `None` (or an empty string, which is what an emptied field
/// sends) clears the vault.
#[tauri::command]
pub fn set_vault_path(app: tauri::AppHandle, path: Option<String>) -> Result<Settings, String> {
    // Validated before the write, so a refused folder never reaches the file.
    let validated = match path.as_deref().map(str::trim) {
        Some(picked) if !picked.is_empty() => Some(validate_vault_path(Path::new(picked))?),
        _ => None,
    };
    let settings = update(&app, |settings| {
        settings.vault_path = validated;
        settings.clone()
    })?;
    use tauri::Emitter;
    let _ = app.emit("settings:changed", &settings);
    Ok(settings)
}

/// True when the packaged resource directory contains the frozen brain at
/// `brain/brain`. Kept apart from the Tauri handle so a test can drive the
/// packaged-layout seam directly (PR #335 finding 2).
fn bundled_brain_in_resource_dir(resource_dir: Option<&Path>) -> bool {
    resource_dir
        .map(|dir| dir.join("brain").join("brain").is_file())
        .unwrap_or(false)
}

/// R2 (RFC-0033 §4.2, §5): Settings → Models' validated Brain save. Refuses a
/// bad command before the profile is written, keeps the typed spelling and
/// cleaned arguments on success, emits the saved profile and returns it so the
/// window adopts exactly what was stored.
#[tauri::command]
pub fn set_sidecar_config(
    app: tauri::AppHandle,
    command: String,
    args: Vec<String>,
) -> Result<Settings, String> {
    use tauri::Manager;
    let resource_dir = app.path().resource_dir().ok();
    let bundled_brain = bundled_brain_in_resource_dir(resource_dir.as_deref());
    let result = update(&app, |settings| {
        apply_sidecar_config(settings, &command, &args, bundled_brain)
            .map(|_| settings.clone())
    })?;
    finish_sidecar_config_save(result, |saved| {
        use tauri::Emitter;
        let _ = app.emit("settings:changed", saved);
    })
}

/// Writes `stt.language` through the closed set, so a value Settings cannot
/// serve never lands in the profile (PRD `transcribe-my-language` R1). Kept
/// pure and named beside the command so a test can assert the stored spelling
/// without a Tauri app. An unknown spelling is refused loudly rather than
/// coerced to `auto`, because a write has a caller that can act on the error
/// (review, PR #231 finding 3).
fn save_stt_language(settings: &mut Settings, raw: &str) -> Result<(), String> {
    let parsed = crate::stt_language::SttLanguage::parse(raw)
        .ok_or_else(|| format!("unknown speech to text language: {raw}"))?;
    settings.stt.language = parsed.name().to_string();
    Ok(())
}

/// The Settings row's language picker (`auto` | `en` | `id`).
#[tauri::command]
pub fn stt_save_language(app: tauri::AppHandle, language: String) -> Result<(), String> {
    update(&app, |settings| save_stt_language(settings, &language))??;
    Ok(())
}

/// Whether a settings change moves where a visible panel sits (and so
/// warrants a reposition). Pure so the decision is unit-testable.
fn placement_changed(old: &Settings, new: &Settings) -> bool {
    old.panel_placement != new.panel_placement || old.panel_anchor != new.panel_anchor
}

/// Applies the saved profile's launch-at-login switch only when it changes,
/// before the profile file is written, so a rejected login-item apply never
/// leaves the stored switch claiming a state that was never installed and an
/// unrelated save is never vetoed by an unwritable LaunchAgents directory.
fn apply_settings(
    current: &mut Settings,
    next: &Settings,
    apply_login_item: impl FnOnce(bool) -> Result<(), String>,
) -> Result<Settings, String> {
    let previous = current.clone();
    if previous.launch_at_login != next.launch_at_login {
        apply_login_item(next.launch_at_login)?;
    }
    // The sidecar command and arguments belong to the validated
    // `set_sidecar_config` path; a whole-profile save keeps the stored pair so
    // a stale or hand-built payload cannot write an unvalidated command
    // (RFC-0033, PR #335 finding 1).
    let mut applied = next.clone();
    applied.sidecar_command = current.sidecar_command.clone();
    applied.sidecar_args = current.sidecar_args.clone();
    *current = applied;
    Ok(previous)
}

/// Finishes a settings save: on success the saved profile is folded into the
/// live-context buffer before the command returns, so an off-list or window
/// change purges held frames now rather than waiting for the next pump tick.
/// An apply error reaches the saver unchanged, while a failed profile write
/// rolls back the login item that the apply installed so the plist and
/// settings.json do not disagree until the next launch.
fn finish_settings_save(
    result: Result<Result<Settings, String>, String>,
    applied_from: Option<bool>,
    settings: &Settings,
    rollback_login_item: impl FnOnce(bool) -> Result<(), String>,
) -> Result<Settings, String> {
    match result {
        Ok(outcome) => {
            if outcome.is_ok() {
                // Fold the saved profile into the live-context buffer before the
                // command returns, so an off-list or window change purges held
                // frames now rather than waiting for the next pump tick (R2, R3).
                // An apply error wrote nothing, so the buffer keeps the profile
                // that is still on disk (PR #331 review finding 1).
                crate::live_context::sync_settings(settings);
            }
            outcome
        }
        Err(error) => {
            if let Some(previous) = applied_from {
                if let Err(rollback) = rollback_login_item(previous) {
                    eprintln!(
                        "ruoxi: login item rollback after settings write failure failed: {rollback}"
                    );
                }
            }
            Err(error)
        }
    }
}

#[tauri::command]
pub async fn set_settings(app: tauri::AppHandle, settings: Settings) -> Result<(), String> {
    // The whole profile is replaced in one locked write, and the pre-change
    // copy comes back from the same locked read the replacement was made on —
    // the placement comparison below needs it, and a save that read the file
    // before another writer's write would put its values back (PR #120 review,
    // finding 3).
    // The switch takes effect now, not at the next launch. A failure comes
    // back to the caller that saved instead of being logged and dropped: the
    // person who flipped the switch is the one who can act on it, and the
    // profile keeps the previous value so the switch does not turn back on by
    // itself when Settings is reopened.
    let mut applied_from: Option<bool> = None;
    let mut saved_profile: Option<Settings> = None;
    let result = update(&app, |current| {
        let before = current.launch_at_login;
        let outcome = apply_settings(current, &settings, |enabled| {
            login_item::sync(enabled).map(|_| ())
        });
        if outcome.is_ok() {
            if before != current.launch_at_login {
                applied_from = Some(before);
            }
            saved_profile = Some(current.clone());
        }
        outcome
    });
    let saved = saved_profile.unwrap_or_else(|| settings.clone());
    let previous = finish_settings_save(result, applied_from, &saved, |enabled| {
        login_item::sync(enabled).map(|_| ())
    })?;
    use tauri::Emitter;
    let _ = app.emit("settings:changed", &saved);
    if placement_changed(&previous, &saved) {
        // Async commands run off the main thread; reposition keeps its window
        // calls on the main thread as the sync command used to.
        let handle = app.clone();
        if let Err(e) = app.run_on_main_thread(move || crate::panel::reposition(&handle)) {
            eprintln!("ruoxi: panel reposition dispatch failed: {e}");
        }
    }
    // A tighter cap or a shorter window takes effect when the person saves it,
    // not only at the next capture: trim the store now and raise the same tray
    // notice an insert's trim does. The scan runs off the IPC thread; a trim
    // failure is logged rather than failing a settings write that already saved.
    let previous_policy = previous.retention_policy();
    let policy = saved.retention_policy();
    if previous_policy != policy {
        use tauri::Manager;
        match app.path().app_data_dir() {
            Ok(data_dir) => {
                let now = crate::capture_store::now_ms();
                let report = tauri::async_runtime::spawn_blocking(move || {
                    crate::capture_store::trim_on_policy_change(&data_dir, previous_policy, policy, now)
                })
                .await
                .unwrap_or_else(|e| Err(format!("trim task failed: {e}")));
                match report {
                    Ok(Some(trimmed)) => {
                        crate::tray::note_trim(&app, &trimmed);
                        crate::tray::refresh_forget_line(&app);
                    }
                    Ok(None) => {}
                    Err(e) => eprintln!("ruoxi: store trim after settings change failed: {e}"),
                }
            }
            Err(e) => eprintln!("ruoxi: store trim skipped, app data dir unavailable: {e}"),
        }
    }
    Ok(())
}

/// The same apply against an explicit executable and agents directory, so a
/// test of the failure path needs neither a login nor a home directory.
///
/// Test-only: the shipping path is [`login_item::sync`], which resolves the
/// executable and the agents directory itself. Without this attribute every
/// non-test build warns that the function is never used, and a build that warns
/// on its own crate teaches its reader to skip warnings.
#[cfg(test)]
fn apply_login_item_at(settings: &Settings, exe: &Path, agents_dir: &Path) -> Result<(), String> {
    login_item::sync_at(settings.launch_at_login, exe, agents_dir).map(|_| ())
}

pub const SETTINGS_LABEL: &str = "settings";

/// Opens the Settings window, focusing the existing one if it is already up.
/// An ordinary window (decorated, resizable, not always-on-top) — unlike the
/// panel it may take focus (docs/DESIGN.md: settings windows are ordinary
/// windows).
pub fn show(app: &tauri::AppHandle) {
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

    if let Some(win) = app.get_webview_window(SETTINGS_LABEL) {
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }

    let built = WebviewWindowBuilder::new(
        app,
        SETTINGS_LABEL,
        WebviewUrl::App("index.html?view=settings".into()),
    )
    .title("Ruoxi — Settings")
    .inner_size(900.0, 700.0)
    .min_inner_size(640.0, 480.0)
    .resizable(true)
    .decorations(true)
    .always_on_top(false)
    .transparent(false)
    .center()
    .build();

    if let Err(e) = built {
        eprintln!("ruoxi: settings window build failed: {e}");
    }
}

#[tauri::command]
pub fn show_settings(app: tauri::AppHandle) {
    show(&app);
}

#[tauri::command]
pub fn hide_onboarding(app: tauri::AppHandle) {
    use tauri::Manager;
    // Completing the ritual is what clears the first-run gate; a quit part
    // way through leaves it set, so the next launch opens the ritual again.
    // The check belongs inside the locked update: an unchanged profile is not
    // rewritten, and a concurrent writer cannot be read around.
    if let Err(e) = update(&app, |settings| settings.needs_onboarding = false) {
        eprintln!("ruoxi: failed to persist onboarding completion: {e}");
    }
    if let Some(win) = app.get_webview_window(ONBOARDING_LABEL) {
        let _ = win.hide();
    }
}

pub const ONBOARDING_LABEL: &str = "onboarding";

/// Opens the onboarding window, focusing the existing one if it is already up.
/// Same ordinary-window treatment as [`show`].
pub fn show_onboarding_window(app: &tauri::AppHandle) {
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

    if let Some(win) = app.get_webview_window(ONBOARDING_LABEL) {
        let _ = win.show();
        let _ = win.set_focus();
        return;
    }

    let built = WebviewWindowBuilder::new(
        app,
        ONBOARDING_LABEL,
        WebviewUrl::App("index.html?view=onboarding".into()),
    )
    .title("Ruoxi — Setup")
    .inner_size(640.0, 620.0)
    .resizable(true)
    .decorations(true)
    .always_on_top(false)
    .transparent(false)
    .center()
    .build();

    if let Err(e) = built {
        eprintln!("ruoxi: onboarding window build failed: {e}");
    }
}

#[tauri::command]
pub fn show_onboarding(app: tauri::AppHandle) {
    show_onboarding_window(&app);
}

/// Hug the onboarding window to the wizard's measured height (logical px),
/// keeping width at 640 so the wizard surface fills the window edge-to-edge
/// (no page margins). The height is clamped to `[420, monitor_height − 56]`
/// (28pt of breathing room top and bottom) and the window is re-positioned so
/// it stays fully on screen: vertically centred when it fits, top-pinned at
/// 28pt when the tall first-capture step has to scroll, and horizontally
/// centred on its monitor. An unknown monitor falls back to a 982pt-tall
/// primary.
#[tauri::command]
pub fn resize_onboarding(app: tauri::AppHandle, height: f64, content_height: Option<f64>) {
    use tauri::{LogicalPosition, LogicalSize, Manager};

    let Some(win) = app.get_webview_window(ONBOARDING_LABEL) else {
        eprintln!("ruoxi: resize_onboarding: onboarding window not found");
        return;
    };

    let scale_factor = win.scale_factor().unwrap_or(1.0);

    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten());
    let (monitor_x, monitor_w, monitor_h) = match monitor {
        Some(m) => {
            let m_scale = m.scale_factor();
            let size = m.size().to_logical::<f64>(m_scale);
            let pos = m.position().to_logical::<f64>(m_scale);
            (pos.x, size.width, size.height)
        }
        None => (0.0, 736.0, 982.0),
    };

    let max_height = (monitor_h - 56.0).max(420.0);
    let content = height.clamp(420.0, max_height);

    // On macOS `set_size` and `inner_size` report the window *frame*, not the
    // webview content area, so the titlebar inset must be added back or the
    // wizard sits ~28px too low. `content_height` is the live webview viewport
    // (window.innerHeight) sent by the frontend.
    let frame_h = win
        .outer_size()
        .map(|s| s.to_logical::<f64>(scale_factor).height)
        .unwrap_or(0.0);
    let viewport_h = content_height
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(frame_h);
    let chrome = (frame_h - viewport_h).max(0.0);

    let target = content + chrome;
    if let Err(e) = win.set_size(LogicalSize::new(640.0, target)) {
        eprintln!("ruoxi: resize_onboarding set_size failed: {e}");
    }

    // Uses `content`, not `target`, because at the `max_height` clamp the 28pt
    // top pin plus the ~28pt chrome lands the bottom edge exactly on-screen.
    let x = monitor_x + (monitor_w - 640.0) / 2.0;
    let y = ((monitor_h - content) / 2.0).max(28.0);
    if let Err(e) = win.set_position(LogicalPosition::new(x, y)) {
        eprintln!("ruoxi: resize_onboarding set_position failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stt_language::SttLanguage;

    /// R1 (RFC-0025 §4.2): saving a preference the running sidecar reads on
    /// use saves and announces without requesting a brain recycle, even after
    /// a silent `llm_save_config` wrote a spawn-read field.
    #[test]
    fn per_use_change_keeps_the_brain_running() {
        let _epoch = crate::supervisor::lock_brain_epoch_test();
        let base = Settings::default();
        let baseline = std::sync::Mutex::new(base.clone());

        let before = crate::supervisor::brain_epoch();
        let mut next = base.clone();
        next.answer_length = "normal".to_string();
        next.theme = "dark".to_string();
        next.read_aloud = !base.read_aloud;
        next.panel_placement = "custom".to_string();
        next.panel_open_as = "full".to_string();
        next.ptt_hotkey = "Alt+Shift+B".to_string();
        next.dismiss_hotkey = "Alt+Shift+X".to_string();
        next.default_scope = "fullscreen".to_string();
        next.pause_captures = !base.pause_captures;
        next.stt.language = "en".to_string();
        next.tts.rate = 1.25;
        next.retention_days = Some(7);
        next.quota_gb = 2.0;
        next.meeting_context_summary = !base.meeting_context_summary;
        next.launch_at_login = !base.launch_at_login;
        next.live_context.enabled = true;
        next.annotation.width = "l".to_string();
        next.watch.interval_ms = 1000;
        assert!(
            !crate::supervisor::note_settings_change(&baseline, &next),
            "a per-use preference save must not request a brain recycle"
        );
        assert_eq!(
            crate::supervisor::brain_epoch(),
            before,
            "a per-use preference save must leave the brain epoch untouched"
        );

        // `llm_save_config` writes spawn-read fields silently; refreshing the
        // baseline keeps the following per-use announcement from recycling.
        let mut saved = next.clone();
        saved.llm.model = "gpt-4.1-mini".to_string();
        crate::supervisor::sync_settings_baseline(&baseline, &saved);
        let mut after_silent = saved.clone();
        after_silent.answer_length = "short".to_string();
        assert!(
            !crate::supervisor::note_settings_change(&baseline, &after_silent),
            "a per-use save after a silent model-config write must not recycle"
        );
        assert_eq!(
            crate::supervisor::brain_epoch(),
            before,
            "the silent model-config write must not stale the baseline"
        );
    }

    /// R2 (RFC-0025 §4.1, §4.2): every spawn-read field change through an
    /// announced settings save requests exactly one brain recycle, while the
    /// silent LLM writers refresh the baseline without recycling and the
    /// explicit keychain restart path is untouched.
    #[test]
    fn spawn_read_change_recycles_the_brain() {
        let _epoch = crate::supervisor::lock_brain_epoch_test();
        let base = Settings::default();
        let changes: Vec<(&str, Box<dyn Fn(&mut Settings)>)> = vec![
            ("offline", Box::new(|s| s.offline = !s.offline)),
            (
                "llm.base_url",
                Box::new(|s| s.llm.base_url = "https://example.test/v1".to_string()),
            ),
            (
                "llm.model",
                Box::new(|s| s.llm.model = "gpt-4.1-mini".to_string()),
            ),
            (
                "llm.vision_model",
                Box::new(|s| s.llm.vision_model = "gpt-4.1".to_string()),
            ),
            (
                "vault_path",
                Box::new(|s| s.vault_path = Some(std::path::PathBuf::from("/tmp/vault"))),
            ),
            (
                "sidecar_command",
                Box::new(|s| s.sidecar_command = "python3.12".to_string()),
            ),
            (
                "sidecar_args",
                Box::new(|s| s.sidecar_args.push("--debug".to_string())),
            ),
            (
                "ping_interval_secs",
                Box::new(|s| s.ping_interval_secs += 1),
            ),
        ];

        for (name, change) in changes {
            let baseline = std::sync::Mutex::new(base.clone());
            let mut next = base.clone();
            change(&mut next);
            let before = crate::supervisor::brain_epoch();
            assert!(
                crate::supervisor::note_settings_change(&baseline, &next),
                "changing {name} must request a brain recycle"
            );
            assert_eq!(
                crate::supervisor::brain_epoch(),
                before + 1,
                "changing {name} must request exactly one brain recycle"
            );
            assert!(
                !crate::supervisor::note_settings_change(&baseline, &next),
                "re-announcing the same {name} must not recycle"
            );
            assert_eq!(
                crate::supervisor::brain_epoch(),
                before + 1,
                "re-announcing the same {name} must not bump the epoch"
            );
        }

        // Several spawn-read edits in one save still request one recycle.
        let baseline = std::sync::Mutex::new(base.clone());
        let mut combined = base.clone();
        combined.offline = !base.offline;
        combined.llm.model = "gpt-4.1-mini".to_string();
        combined.vault_path = Some(std::path::PathBuf::from("/tmp/vault"));
        let before = crate::supervisor::brain_epoch();
        assert!(crate::supervisor::note_settings_change(&baseline, &combined));
        assert_eq!(crate::supervisor::brain_epoch(), before + 1);

        // `llm_save_config` writes spawn-read fields silently and refreshes
        // the baseline; it must never recycle, and the next per-use save must
        // not recycle either.
        let baseline = std::sync::Mutex::new(base.clone());
        let mut saved = base.clone();
        crate::llm::apply_llm_config(
            &mut saved,
            " https://api.example.test/v1 ",
            " gpt-4.1-mini ",
            " gpt-4.1 ",
            true,
        );
        let before_save = crate::supervisor::brain_epoch();
        crate::supervisor::sync_settings_baseline(&baseline, &saved);
        assert_eq!(
            crate::supervisor::brain_epoch(),
            before_save,
            "llm_save_config must stay silent and non-recycling"
        );
        assert_eq!(saved.llm.base_url, "https://api.example.test/v1");
        assert_eq!(saved.llm.model, "gpt-4.1-mini");
        assert_eq!(saved.llm.vision_model, "gpt-4.1");
        let mut after_silent = saved.clone();
        after_silent.answer_length = "normal".to_string();
        assert!(!crate::supervisor::note_settings_change(&baseline, &after_silent));
        assert_eq!(crate::supervisor::brain_epoch(), before_save);

        // `llm_clear_api_key` is silent too.
        crate::llm::apply_llm_key_cleared(&mut saved);
        let before_clear = crate::supervisor::brain_epoch();
        crate::supervisor::sync_settings_baseline(&baseline, &saved);
        assert!(!saved.llm.api_key_set);
        assert_eq!(crate::supervisor::brain_epoch(), before_clear);

        // The explicit keychain path still calls `request_brain_restart`
        // directly; `search::tests::saving_or_clearing_a_search_key_recycles_the_brain`
        // proves that round trip.
    }

    /// Drives the persisted profile through the serialized `settings:changed`
    /// payload the listener consumes (PR #302 finding 4), so the real save path
    /// and the emitted serde shape — not hand-built values — decide the recycle.
    #[test]
    fn listener_parses_the_emitted_profile_and_recycles_conservatively() {
        let _epoch = crate::supervisor::lock_brain_epoch_test();
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let baseline = std::sync::Mutex::new(read_path(&path));
        let before = crate::supervisor::brain_epoch();

        let per_use = update_path(&path, |settings| {
            settings.answer_length = "normal".to_string();
            settings.clone()
        })
        .expect("save per-use preference");
        let payload = serde_json::to_string(&per_use).expect("serialize emitted payload");
        let parsed: Settings = serde_json::from_str(&payload).expect("parse emitted payload");
        assert_eq!(parsed, per_use, "the emitter's payload must round-trip every field");
        assert!(
            !crate::supervisor::handle_settings_changed(&baseline, &payload),
            "a real per-use save payload must not recycle"
        );
        assert_eq!(crate::supervisor::brain_epoch(), before);

        let spawn_read = update_path(&path, |settings| {
            settings.answer_length = "normal".to_string();
            settings.llm.base_url = "https://api.example.test/v1".to_string();
            settings.llm.model = "gpt-4.1-mini".to_string();
            settings.llm.vision_model = "gpt-4.1".to_string();
            settings.vault_path = Some(std::path::PathBuf::from("/tmp/vault"));
            settings.sidecar_command = "python3.12".to_string();
            settings.sidecar_args.push("--debug".to_string());
            settings.ping_interval_secs += 1;
            settings.clone()
        })
        .expect("save spawn-read preferences");
        let payload = serde_json::to_string(&spawn_read).expect("serialize emitted payload");
        let parsed: Settings = serde_json::from_str(&payload).expect("parse emitted payload");
        assert_eq!(parsed, spawn_read, "every spawn-read field must survive the payload");
        assert!(
            crate::supervisor::handle_settings_changed(&baseline, &payload),
            "a real spawn-read save payload must recycle"
        );
        assert_eq!(crate::supervisor::brain_epoch(), before + 1);

        assert!(
            crate::supervisor::handle_settings_changed(&baseline, "{not json"),
            "an unreadable payload must recycle conservatively"
        );
        assert_eq!(crate::supervisor::brain_epoch(), before + 2);
    }

    /// Northstar measurement fixture (PRD `keep-the-brain-running-on-setting-changes`):
    /// flip Answer length Short → Normal → Short through the real save and
    /// serialized `settings:changed` listener path, and print the number of
    /// brain recycles the shipping code requested. The northstar command
    /// reads this count and compares it with the target 0.
    #[test]
    fn northstar_answer_length_toggle_does_not_recycle() {
        let _epoch = crate::supervisor::lock_brain_epoch_test();
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let baseline = std::sync::Mutex::new(read_path(&path));
        let mut recycles = 0u64;
        for answer_length in ["normal", "short"] {
            let saved = update_path(&path, |settings| {
                settings.answer_length = answer_length.to_string();
                settings.clone()
            })
            .expect("save answer length");
            let payload = serde_json::to_string(&saved).expect("serialize emitted payload");
            let before = crate::supervisor::brain_epoch();
            crate::supervisor::handle_settings_changed(&baseline, &payload);
            recycles += crate::supervisor::brain_epoch() - before;
        }
        println!("NORTHSTAR_RECYCLES={recycles}");
        assert_eq!(
            recycles, 0,
            "toggling Answer length must not recycle the brain"
        );
    }

    #[test]
    fn partial_json_fills_defaults() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.sidecar_command, "python3");
        assert_eq!(
            settings.sidecar_args,
            vec!["-m".to_string(), "app.interfaces.sidecar".to_string()]
        );
        assert_eq!(settings.ping_interval_secs, 5);
        assert!(!settings.launch_at_login);
        assert!(!settings.pause_captures);
        assert!(settings.offline);
        assert!(!settings.read_aloud);
        assert_eq!(settings.answer_length, "short");
        assert_eq!(settings.theme, "system");
        assert_eq!(settings.default_scope, "window");
        assert_eq!(settings.panel_placement, "near");
        assert_eq!(settings.panel_anchor, "tr");
        assert_eq!(settings.panel_open_as, "mini");
        assert_eq!(settings.panel_custom_x, None);
        assert_eq!(settings.panel_custom_y, None);
        assert_eq!(settings.fullscreen_display_id, None);
        assert_eq!(settings.ptt_hotkey, "Alt+Shift+V");
        assert_eq!(
            settings.stt.backend, "auto",
            "a profile written before the backend setting existed runs the engine on auto"
        );
        assert_eq!(settings.tts.rate, 1.0);
        assert_eq!(
            settings.tts.backend, "metal",
            "a profile written before the device setting existed asks for the GPU, the RFC's default"
        );
        assert_eq!(
            settings.vault_path, None,
            "a fresh profile has no vault until the person picks one"
        );
        assert!(
            !settings.live_context.enabled,
            "live context is opt-in: a fresh profile keeps no recent context"
        );
        assert_eq!(
            settings.live_context.window_secs, 60,
            "the recent-context window is one minute until the person changes it"
        );
    }

    #[test]
    fn stt_language_round_trips_and_rejects_unknown() {
        // A profile written before the setting existed speaks `auto`.
        let fresh: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(fresh.stt.language, "auto");
        assert_eq!(fresh.stt.language(), SttLanguage::Auto);

        // A pinned language survives a save and a load unchanged, and the
        // engine-facing accessor hands back the closed variant.
        for (raw, expected) in [
            ("auto", SttLanguage::Auto),
            ("en", SttLanguage::En),
            ("id", SttLanguage::Id),
        ] {
            let settings = Settings {
                stt: SttSettings {
                    language: raw.to_string(),
                    ..Settings::default().stt
                },
                ..Settings::default()
            };
            let text = serde_json::to_string(&settings).unwrap();
            let back: Settings = serde_json::from_str(&text).unwrap();
            assert_eq!(back.stt.language, raw, "{raw} must survive the round trip");
            assert_eq!(back.stt.language(), expected);
        }

        // A typo never reaches the engine: the accessor answers `auto` even
        // when nothing normalised the file, and normalize rewrites it so the
        // next save is clean rather than carrying the typo forward.
        let mut typo: Settings =
            serde_json::from_str(r#"{"stt":{"language":"id-ID"}}"#).unwrap();
        assert_eq!(
            typo.stt.language(),
            SttLanguage::Auto,
            "an unknown language must resolve to auto, not pass through as a string"
        );
        typo.normalize();
        assert_eq!(typo.stt.language, "auto");

        // The alias spelling is not the served one: `from_setting` matches the
        // lowercase names the engine takes, so `EN` falls back to the same
        // default `normalize` used before the rewrite rather than becoming `en`
        // (review, PR #80 finding 3).
        let mut alias: Settings =
            serde_json::from_str(r#"{"stt":{"language":"EN"}}"#).unwrap();
        alias.normalize();
        assert_eq!(
            alias.stt.language,
            default_stt_language(),
            "a spelling the engine does not take normalises to the default"
        );
    }

    #[test]
    fn stt_save_language_stores_only_the_closed_names() {
        let mut settings = Settings::default();
        for (chosen, stored) in [("en", "en"), ("id", "id"), ("auto", "auto")] {
            save_stt_language(&mut settings, chosen).unwrap();
            assert_eq!(settings.stt.language, stored);
        }
        // Start from a pinned language so an implementation that ignored an
        // unknown value (instead of refusing it) cannot pass by already
        // holding the default `auto` (review, PR #231 finding 3).
        save_stt_language(&mut settings, "en").unwrap();
        let error = save_stt_language(&mut settings, "id-ID").unwrap_err();
        assert!(
            error.contains("id-ID"),
            "the refusal names the value it refused: {error}"
        );
        assert_eq!(
            settings.stt.language, "en",
            "a language the engine cannot serve must be refused, not stored"
        );
    }

    #[test]
    fn settings_roundtrip_preserves_values() {
        let settings = Settings {
            launch_at_login: true,
            pause_captures: true,
            offline: false,
            needs_onboarding: false,
            capture_region_hotkey: "Cmd+Shift+1".to_string(),
            capture_window_hotkey: "Cmd+Shift+2".to_string(),
            capture_fullscreen_hotkey: "Cmd+Shift+3".to_string(),
            dismiss_hotkey: "Alt+Shift+D".to_string(),
            read_aloud: true,
            answer_length: "normal".to_string(),
            theme: "night".to_string(),
            default_scope: "fullscreen".to_string(),
            panel_placement: "custom".to_string(),
            panel_anchor: "bl".to_string(),
            panel_open_as: "panel".to_string(),
            panel_custom_x: Some(120.5),
            panel_custom_y: Some(88.0),
            fullscreen_display_id: Some(7),
            ptt_hotkey: "Cmd+Shift+Space".to_string(),
            sidecar_command: "uv".to_string(),
            sidecar_args: vec!["run".to_string()],
            ping_interval_secs: 2,
            stt: SttSettings {
                model: "whisper-base-q5".to_string(),
                backend: "metal".to_string(),
                flash_attn: "on".to_string(),
                language: "id".to_string(),
            },
            tts: TtsSettings {
                voice: "Tingting".to_string(),
                model: "kokoro-onnx-int8".to_string(),
                rate: 1.2,
                backend: "cpu".to_string(),
                flash_attn: "off".to_string(),
                language: "en".to_string(),
            },
            llm: LlmSettings {
                base_url: "https://api.example.com/v1".to_string(),
                model: "gpt-test".to_string(),
                vision_model: "vision-test".to_string(),
                api_key_set: true,
            },
            live_context: crate::live_context::LiveContextSettings {
                enabled: true,
                window_secs: 90,
                off_list: vec!["1Password".to_string()],
            },
            annotation: crate::annotations::AnnotationSettings {
                color: "amber".to_string(),
                width: "thick".to_string(),
                ttl_ms: 9_000,
            },
            watch: crate::watcher::WatchSettings {
                interval_ms: 5_000,
                ..Default::default()
            },
            retention_days: Some(14),
            quota_gb: 2.5,
            vault_path: Some(PathBuf::from("/Users/me/Obsidian/Brain")),
            meeting_context_summary: false,
            search_key_set: true,
            live_conversation: crate::live_conversation::LiveConversationSettings {
                provider: "resemble".to_string(),
                voice: "91b49260".to_string(),
                key_set: true,
            },
        };
        let text = serde_json::to_string(&settings).unwrap();
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(back.sidecar_command, "uv");
        assert_eq!(back.ping_interval_secs, 2);
        assert!(back.launch_at_login && back.pause_captures);
        assert!(!back.offline);
        assert!(!back.meeting_context_summary);
        assert!(back.read_aloud);
        assert_eq!(back.answer_length, "normal");
        assert_eq!(back.theme, "night");
        assert_eq!(back.default_scope, "fullscreen");
        assert_eq!(back.panel_placement, "custom");
        assert_eq!(back.panel_anchor, "bl");
        assert_eq!(back.panel_open_as, "panel");
        assert_eq!(back.panel_custom_x, Some(120.5));
        assert_eq!(back.panel_custom_y, Some(88.0));
        assert_eq!(back.fullscreen_display_id, Some(7));
        assert_eq!(back.capture_region_hotkey, "Cmd+Shift+1");
        assert_eq!(back.capture_window_hotkey, "Cmd+Shift+2");
        assert_eq!(back.capture_fullscreen_hotkey, "Cmd+Shift+3");
        assert_eq!(back.ptt_hotkey, "Cmd+Shift+Space");
        assert_eq!(back.stt.model, "whisper-base-q5");
        assert_eq!(
            back.stt.backend, "metal",
            "the backend the engine resolves is the one the profile stored"
        );
        assert_eq!(back.tts.voice, "Tingting");
        assert_eq!(back.tts.model, "kokoro-onnx-int8");
        assert_eq!(back.tts.rate, 1.2);
        assert_eq!(back.llm.base_url, "https://api.example.com/v1");
        assert_eq!(back.llm.model, "gpt-test");
        assert!(back.llm.api_key_set);
        assert_eq!(
            back.watch.interval_ms, 5_000,
            "the configured frame budget survives the round-trip"
        );
        assert_eq!(
            back.live_context,
            crate::live_context::LiveContextSettings {
                enabled: true,
                window_secs: 90,
                off_list: vec!["1Password".to_string()],
            },
            "the live-context switch, window and off-list survive the round-trip"
        );
        assert_eq!(back.retention_days, Some(14));
        assert_eq!(back.quota_bytes(), 2_684_354_560);
        assert_eq!(
            back.vault_path.as_deref(),
            Some(Path::new("/Users/me/Obsidian/Brain")),
            "the vault row's path survives the round-trip as an absolute path"
        );
        // The store trims to these two keys, so the bridge has to carry both.
        assert_eq!(
            back.retention_policy(),
            crate::capture_store::RetentionPolicy {
                window_days: Some(14),
                quota_bytes: 2_684_354_560,
            }
        );
    }

    /// R4 of `docs/prd/coach-the-game.md`: the answer reaches the person in one
    /// of two modes, and which one is the person's setting — not a decision the
    /// render path makes again on every answer, which would lose the choice at
    /// the next launch.
    #[test]
    fn hud_mode_round_trips_through_settings() {
        use crate::watcher::{AnswerMode, Delivery, WatchSettings, WatchTarget, Watcher};

        let mut settings = Settings::default();
        assert_eq!(
            settings.watch.answer,
            AnswerMode::Hud,
            "a fresh profile draws the answer in the HUD above the watched window"
        );

        settings.watch.answer = AnswerMode::Voice;
        let text = serde_json::to_string(&settings).unwrap();
        assert!(
            text.contains(r#""answer":"voice""#),
            "the mode is written as the word the settings file carries: {text}"
        );
        let back: Settings = serde_json::from_str(&text).unwrap();
        assert_eq!(
            back.watch.answer,
            AnswerMode::Voice,
            "voice only survives a restart instead of reading back as the HUD"
        );

        // A `settings.json` written before this key existed configured a watch
        // whose answers were drawn; the upgraded profile draws them too.
        let legacy: Settings =
            serde_json::from_str(r#"{"watch":{"interval_ms":3000}}"#).unwrap();
        assert_eq!(legacy.watch.answer, AnswerMode::Hud);
        assert_eq!(
            legacy.watch.interval_ms, 3_000,
            "the rest of the watch settings are untouched by the missing key"
        );

        // The mode decides where the answer goes, and the two paths never fall
        // back to each other.
        assert_eq!(
            WatchSettings::default().delivery(" Vault the ledge "),
            Delivery::Hud {
                text: "Vault the ledge".to_string()
            }
        );
        assert_eq!(
            WatchSettings {
                answer: AnswerMode::Voice,
                ..WatchSettings::default()
            }
            .delivery("Vault the ledge"),
            Delivery::Voice {
                text: "Vault the ledge".to_string()
            },
            "voice only says it and paints nothing over the game"
        );

        // A running watch carries the mode it was opened with, so an answer is
        // delivered the way the person chose for this watch.
        let watched = Watcher::from_settings(
            WatchTarget {
                pid: 7,
                app: "Game".to_string(),
                title: "Match".to_string(),
            },
            &settings.watch,
        );
        assert_eq!(watched.answer_mode(), AnswerMode::Voice);
        assert_eq!(
            watched.delivery("Vault the ledge"),
            Delivery::Voice {
                text: "Vault the ledge".to_string()
            }
        );
        assert_eq!(AnswerMode::Hud.as_str(), "hud");
        assert_eq!(AnswerMode::Voice.as_str(), "voice");
    }

    #[test]
    fn set_settings_payload_carries_the_cap_and_a_null_window() {
        // The Settings window writes the whole profile through `set_settings`
        // (`SettingsWindow.tsx`, `setField`), and `Forever` goes over IPC as an
        // explicit `null` rather than an omitted key. `set_settings`
        // deserialises that payload into `Settings`, so this is the seam the
        // two store controls depend on: a `null` window has to read as `None`,
        // not fail the load, and a `0.5` cap has to reach `quota_bytes()`
        // unrounded (review, PR #110 finding 1).
        let mut payload: Settings = serde_json::from_str(
            r#"{"theme":"night","quota_gb":0.5,"retention_days":null}"#,
        )
        .expect("the UI's null window deserialises as Option::None");
        assert_eq!(payload.theme, "night");
        assert_eq!(payload.retention_days, None);
        assert_eq!(payload.quota_gb, 0.5);

        // `normalize` is what `load` runs on the way back in; it must leave a
        // valid cap and the absent window alone.
        payload.normalize();
        assert_eq!(payload.quota_gb, 0.5);
        assert_eq!(payload.retention_days, None);
        assert_eq!(payload.quota_bytes(), 536_870_912);
        assert_eq!(payload.retention_policy(), crate::capture_store::RetentionPolicy {
            window_days: None,
            quota_bytes: 536_870_912,
        });

        // And a `None` window is saved as the key's absence, which is what the
        // next `load` reads back as `Forever`.
        let saved = serde_json::to_string(&payload).unwrap();
        assert!(!saved.contains("retention_days"), "Forever stores no key: {saved}");
        let reloaded: Settings = serde_json::from_str(&saved).unwrap();
        assert_eq!(reloaded.retention_days, None);
        assert_eq!(reloaded.quota_gb, 0.5);
    }

    #[test]
    fn retention_defaults_keep_everything_under_a_five_gib_cap() {
        // A `settings.json` written before the retention keys existed has to
        // load with the RFC's defaults, not fail — an upgraded profile must
        // not turn into `Settings::default()` and lose every other choice.
        let legacy: Settings = serde_json::from_str(
            r#"{"theme":"night","pause_captures":true,"ping_interval_secs":2}"#,
        )
        .unwrap();
        assert_eq!(legacy.theme, "night");
        assert!(legacy.pause_captures);
        assert_eq!(legacy.retention_days, None);
        assert_eq!(
            legacy.retention_policy(),
            crate::capture_store::RetentionPolicy::default(),
            "an unconfigured profile trims to the RFC's defaults"
        );
        assert_eq!(legacy.quota_bytes(), 5_368_709_120);

        // Nothing configured at all behaves the same way.
        let fresh = Settings::default();
        assert_eq!(fresh.retention_days, None);
        assert_eq!(fresh.quota_bytes(), 5_368_709_120);

        // A nonsense cap is the default cap, never a zero-byte store that
        // trims every capture on the next insert.
        let mut nonsense = Settings {
            quota_gb: 0.0,
            ..Settings::default()
        };
        nonsense.normalize();
        assert_eq!(nonsense.quota_bytes(), 5_368_709_120);
        nonsense.quota_gb = f64::NAN;
        nonsense.normalize();
        assert_eq!(nonsense.quota_gb, 5.0);
    }

    #[test]
    fn normalize_resets_invalid_enums_and_keeps_valid() {
        let mut invalid = Settings {
            answer_length: "verbose".to_string(),
            theme: "noir".to_string(),
            default_scope: "display".to_string(),
            panel_placement: "beside".to_string(),
            panel_anchor: "top-right".to_string(),
            panel_open_as: "huge".to_string(),
            stt: SttSettings {
                backend: "gpu".to_string(),
                ..Settings::default().stt
            },
            tts: TtsSettings {
                rate: 9.0,
                backend: "gpu".to_string(),
                flash_attn: "maybe".to_string(),
                ..Settings::default().tts
            },
            ..Settings::default()
        };
        invalid.normalize();
        assert_eq!(invalid.answer_length, "short");
        assert_eq!(invalid.theme, "system");
        assert_eq!(invalid.default_scope, "window");
        assert_eq!(invalid.panel_placement, "near");
        assert_eq!(invalid.panel_anchor, "tr");
        assert_eq!(invalid.panel_open_as, "mini");
        assert_eq!(
            invalid.stt.backend, "auto",
            "an unreadable backend value falls back to the default, never to a fourth mode"
        );
        assert_eq!(invalid.tts.rate, 1.0);
        assert_eq!(
            invalid.tts.backend, "metal",
            "an unreadable device falls back to the RFC's default, never to a third mode"
        );
        assert_eq!(
            invalid.tts.flash_attn, "on",
            "an unreadable flash policy falls back to the RFC's default, so no third policy reaches the engine"
        );
        assert!(
            matches!(
                crate::tts_backend::resolve(&invalid.tts.backend, &invalid.tts.flash_attn),
                crate::tts_backend::Decision { backend: crate::tts_backend::TtsBackend::Metal, flash: crate::tts_backend::FlashAttn::On, .. }
            ),
            "normalize leaves the two keys in the state the engine resolves: metal + on"
        );

        let mut valid = Settings {
            answer_length: "normal".to_string(),
            theme: "dawn".to_string(),
            default_scope: "fullscreen".to_string(),
            panel_placement: "fixed".to_string(),
            panel_anchor: "mc".to_string(),
            stt: SttSettings {
                backend: "blas".to_string(),
                ..Settings::default().stt
            },
            tts: TtsSettings {
                rate: 1.4,
                backend: "cpu".to_string(),
                flash_attn: "off".to_string(),
                ..Settings::default().tts
            },
            ..Settings::default()
        };
        valid.normalize();
        assert_eq!(valid.answer_length, "normal");
        assert_eq!(valid.theme, "dawn");
        assert_eq!(valid.default_scope, "fullscreen");
        assert_eq!(valid.panel_placement, "fixed");
        assert_eq!(valid.panel_anchor, "mc");
        assert_eq!(
            valid.stt.backend, "blas",
            "a forced CPU path survives normalize — it is a choice, not a typo"
        );
        assert_eq!(valid.tts.rate, 1.4);
        assert_eq!(
            valid.tts.backend, "cpu",
            "the CPU escape hatch survives normalize — it is a choice, not a typo"
        );
        assert_eq!(
            valid.tts.flash_attn, "off",
            "the flash-attention rollback survives normalize — it is a choice, not a typo"
        );
        assert!(
            matches!(
                crate::tts_backend::resolve(&valid.tts.backend, &valid.tts.flash_attn),
                crate::tts_backend::Decision { backend: crate::tts_backend::TtsBackend::Cpu, flash: crate::tts_backend::FlashAttn::Off, .. }
            ),
            "a profile that chose cpu and off resolves to exactly that, with no rebuild"
        );

        // A dragged position is a first-class placement: normalize must keep
        // it (and its coordinates) verbatim.
        let mut dragged = Settings {
            panel_placement: "custom".to_string(),
            panel_open_as: "panel".to_string(),
            panel_custom_x: Some(120.5),
            panel_custom_y: Some(88.0),
            ..Settings::default()
        };
        dragged.normalize();
        assert_eq!(dragged.panel_placement, "custom");
        assert_eq!(dragged.panel_open_as, "panel");
        assert_eq!(dragged.panel_custom_x, Some(120.5));
        assert_eq!(dragged.panel_custom_y, Some(88.0));
    }

    /// RFC-0013 §9 R6: `stt_flash_attn` is a per-profile choice with a closed
    /// set, absent from an older profile reads as `auto`, and an unreadable
    /// value is rewritten instead of carried into the engine — the same
    /// contract `backend` has, so a typo can never pin a graph nobody asked
    /// for.
    #[test]
    fn flash_attn_is_a_closed_set_that_defaults_to_auto() {
        assert_eq!(
            Settings::default().stt.flash_attn,
            "auto",
            "a fresh profile takes the recorded graph"
        );
        assert_eq!(
            serde_json::from_str::<Settings>(r#"{"stt":{"model":"whisper-small-q5"}}"#)
                .unwrap()
                .stt
                .flash_attn,
            "auto",
            "a settings.json written before the key existed reads as auto"
        );

        for value in ["on", "off"] {
            let settings = Settings {
                stt: SttSettings {
                    flash_attn: value.to_string(),
                    ..Settings::default().stt
                },
                ..Settings::default()
            };
            let back: Settings =
                serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
            assert_eq!(
                back.stt.flash_attn, value,
                "{value} must survive the round trip"
            );
            let mut normalised = back.clone();
            normalised.normalize();
            assert_eq!(
                normalised.stt.flash_attn, value,
                "{value} is a choice, not a typo"
            );
        }

        let mut typo = Settings {
            stt: SttSettings {
                flash_attn: "yes".to_string(),
                ..Settings::default().stt
            },
            ..Settings::default()
        };
        typo.normalize();
        assert_eq!(
            typo.stt.flash_attn, "auto",
            "an unreadable value falls back to the recorded graph, never to a fourth mode"
        );
    }

    #[test]
    fn placement_changed_keys_only_off_placement_fields() {
        let base = Settings::default();
        assert!(!placement_changed(&base, &base));

        let mut placement = base.clone();
        placement.panel_placement = "fixed".to_string();
        assert!(placement_changed(&base, &placement));

        let mut anchor = base.clone();
        anchor.panel_anchor = "bl".to_string();
        assert!(placement_changed(&base, &anchor));

        let mut both = base.clone();
        both.panel_placement = "fixed".to_string();
        both.panel_anchor = "bl".to_string();
        assert!(placement_changed(&base, &both));

        let mut unrelated = base.clone();
        unrelated.theme = "night".to_string();
        unrelated.ptt_hotkey = "Cmd+Shift+Space".to_string();
        unrelated.tts.rate = 1.5;
        assert!(!placement_changed(&base, &unrelated));
    }

    /// R1 (kokoro-one-voice): there is one engine, so a profile that still
    /// carries an `engine` value reads without it and writes back without it.
    /// The key can never select a second engine again.
    #[test]
    fn a_legacy_tts_engine_key_is_dropped_on_load() {
        let legacy = r#"{"tts":{"engine":"system","voice":"af_heart","rate":1.0}}"#;
        let settings: Settings = serde_json::from_str(legacy).unwrap();
        assert_eq!(settings.tts.voice, "af_heart");
        let written = serde_json::to_string(&settings).unwrap();
        assert!(
            !written.contains("\"engine\""),
            "a stored engine key must not round-trip once there is one engine: {written}"
        );
    }

    /// R2 (kokoro-one-voice): a profile written with the old `engine` key and a
    /// macOS voice name loads as a working Kokoro profile instead of failing
    /// every read-aloud with `Voice not found: Tingting`. The engine key is
    /// dropped and the voice becomes the default English voice.
    ///
    /// The module is named `normalize` so the PRD's gate filter
    /// (`settings::tests::normalize`) runs it beside the other normalize tests.
    mod normalize {
        use super::*;

        #[test]
        fn a_system_engine_and_a_macos_voice_are_migrated() {
            let legacy = r#"{"tts":{"engine":"system","voice":"Tingting","model":"kokoro-onnx-int8","rate":1.0}}"#;
            let mut settings: Settings = serde_json::from_str(legacy).unwrap();
            settings.normalize();

            assert_eq!(
                settings.tts.voice, "af_heart",
                "a macOS voice name must become the default English voice"
            );
            assert_eq!(settings.tts.model, "kokoro-onnx-int8");
            assert_eq!(settings.tts.rate, 1.0);

            let written = serde_json::to_string(&settings).unwrap();
            assert!(
                !written.contains("\"engine\""),
                "the dropped engine key must not round-trip: {written}"
            );

            // A Kokoro id the catalogue does not offer is replaced on load
            // (R7): `af_sarah` is real, is not one of the ten, and would
            // otherwise sit in the file as a voice no picker can show.
            let mut unlisted = Settings::default();
            unlisted.tts.voice = "af_sarah".to_string();
            unlisted.tts.language = "zh".to_string();
            unlisted.normalize();
            assert_eq!(
                unlisted.tts.voice, "af_heart",
                "a voice outside the catalogue becomes the language default"
            );
            assert_eq!(
                unlisted.tts.language, "en",
                "a language this build does not serve reads as the only one it does"
            );

            // A mix the engine parses (`+` parts, `.` weights) is a voice the
            // app can speak, so the migration leaves it alone rather than
            // replacing it with the default.
            let mut mix = Settings::default();
            mix.tts.voice = "af_bella.5+af_sky.5".to_string();
            mix.normalize();
            assert_eq!(
                mix.tts.voice, "af_bella.5+af_sky.5",
                "a stored mix is a Kokoro voice string, not a macOS name"
            );

            // An empty voice already means the default at speak time, so the
            // migration leaves a fresh profile alone.
            let mut fresh = Settings::default();
            fresh.tts.voice = String::new();
            fresh.normalize();
            assert_eq!(fresh.tts.voice, "");
        }
    }

    #[test]
    fn capture_hotkeys_default_round_trip_and_normalize() {
        // Defaults, including an older profile that carries no capture keys.
        let fresh = Settings::default();
        assert_eq!(fresh.capture_region_hotkey, "Alt+Shift+R");
        assert_eq!(fresh.capture_window_hotkey, "Alt+Shift+W");
        assert_eq!(fresh.capture_fullscreen_hotkey, "Alt+Shift+F");
        let legacy: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.capture_region_hotkey, "Alt+Shift+R");
        assert_eq!(legacy.capture_window_hotkey, "Alt+Shift+W");
        assert_eq!(legacy.capture_fullscreen_hotkey, "Alt+Shift+F");

        // Round-trip through `update_path`/`read_path`, the seam that
        // `set_settings`/`get_settings` delegate to; normalization runs on read,
        // not on the saved payload.
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let saved = Settings {
            capture_region_hotkey: "Cmd+Shift+1".to_string(),
            capture_window_hotkey: "Cmd+Shift+2".to_string(),
            capture_fullscreen_hotkey: "Cmd+Shift+3".to_string(),
            ptt_hotkey: "Alt+Shift+V".to_string(),
            dismiss_hotkey: "Alt+Shift+D".to_string(),
            ..Settings::default()
        };
        update_path(&path, |current| *current = saved.clone()).expect("save settings");
        let back = read_path(&path);
        assert_eq!(back.capture_region_hotkey, "Cmd+Shift+1");
        assert_eq!(back.capture_window_hotkey, "Cmd+Shift+2");
        assert_eq!(back.capture_fullscreen_hotkey, "Cmd+Shift+3");
        assert_eq!(back.ptt_hotkey, "Alt+Shift+V");
        assert_eq!(back.dismiss_hotkey, "Alt+Shift+D");

        // Blank and unmappable values fall back to each slot's own default.
        let mut invalid = Settings {
            capture_region_hotkey: "   ".to_string(),
            capture_window_hotkey: "F13".to_string(),
            capture_fullscreen_hotkey: String::new(),
            ..Settings::default()
        };
        invalid.normalize();
        assert_eq!(invalid.capture_region_hotkey, "Alt+Shift+R");
        assert_eq!(invalid.capture_window_hotkey, "Alt+Shift+W");
        assert_eq!(invalid.capture_fullscreen_hotkey, "Alt+Shift+F");

        // Capture-vs-capture collision: the later slot moves to the first
        // free chord in its own-default-first order.
        let mut capture_collision = Settings {
            capture_region_hotkey: "Alt+Shift+W".to_string(),
            capture_window_hotkey: "Alt+Shift+W".to_string(),
            ..Settings::default()
        };
        capture_collision.normalize();
        assert_eq!(capture_collision.capture_region_hotkey, "Alt+Shift+W");
        assert_eq!(capture_collision.capture_window_hotkey, "Alt+Shift+R");
        assert_eq!(capture_collision.capture_fullscreen_hotkey, "Alt+Shift+F");

        // Capture-vs-PTT: PTT resets to its own default, capture stays.
        let mut ptt_collision = Settings {
            ptt_hotkey: "Alt+Shift+R".to_string(),
            ..Settings::default()
        };
        ptt_collision.normalize();
        assert_eq!(ptt_collision.capture_region_hotkey, "Alt+Shift+R");
        assert_eq!(ptt_collision.ptt_hotkey, "Alt+Shift+V");

        // Capture-vs-dismiss: dismiss resets to its own default, capture stays.
        let mut dismiss_collision = Settings {
            dismiss_hotkey: "Alt+Shift+W".to_string(),
            ..Settings::default()
        };
        dismiss_collision.normalize();
        assert_eq!(dismiss_collision.capture_window_hotkey, "Alt+Shift+W");
        assert_eq!(dismiss_collision.dismiss_hotkey, "Alt+Shift+D");

        // RFC-0024 §4.6 step 3 re-walk: region holds V, blank PTT normalizes
        // to V, so region yields to its default Alt+Shift+R and all five are
        // distinct.
        let mut step_three = Settings {
            capture_region_hotkey: "Alt+Shift+V".to_string(),
            ptt_hotkey: String::new(),
            ..Settings::default()
        };
        step_three.normalize();
        assert_eq!(step_three.capture_region_hotkey, "Alt+Shift+R");
        assert_eq!(step_three.capture_window_hotkey, "Alt+Shift+W");
        assert_eq!(step_three.capture_fullscreen_hotkey, "Alt+Shift+F");
        assert_eq!(step_three.ptt_hotkey, "Alt+Shift+V");
        assert_eq!(step_three.dismiss_hotkey, "Alt+Shift+D");
        let all = [
            &step_three.capture_region_hotkey,
            &step_three.capture_window_hotkey,
            &step_three.capture_fullscreen_hotkey,
            &step_three.ptt_hotkey,
            &step_three.dismiss_hotkey,
        ];
        for i in 0..all.len() {
            for j in (i + 1)..all.len() {
                assert!(!hotkeys_equal(all[i], all[j]), "{} == {}", all[i], all[j]);
            }
        }
    }

    #[test]
    fn five_default_hotkeys_are_pairwise_distinct() {
        let defaults = [
            default_capture_region_hotkey(),
            default_capture_window_hotkey(),
            default_capture_fullscreen_hotkey(),
            default_ptt_hotkey(),
            default_dismiss_hotkey(),
        ];
        for i in 0..defaults.len() {
            for j in (i + 1)..defaults.len() {
                assert!(
                    !hotkeys_equal(&defaults[i], &defaults[j]),
                    "default {} == {}",
                    defaults[i],
                    defaults[j]
                );
            }
        }
    }

    #[test]
    fn normalize_falls_back_for_unmappable_ptt_hotkey() {
        let mut unmappable = Settings {
            ptt_hotkey: "F13".to_string(),
            ..Settings::default()
        };
        unmappable.normalize();
        assert_eq!(unmappable.ptt_hotkey, "Alt+Shift+V");

        let mut blank = Settings {
            ptt_hotkey: String::new(),
            ..Settings::default()
        };
        blank.normalize();
        assert_eq!(blank.ptt_hotkey, "Alt+Shift+V");

        let mut valid = Settings {
            ptt_hotkey: "Cmd+Shift+Space".to_string(),
            ..Settings::default()
        };
        valid.normalize();
        assert_eq!(valid.ptt_hotkey, "Cmd+Shift+Space");
    }

    #[test]
    fn a_failed_login_item_apply_leaves_the_saved_switch_unchanged() {
        let home = tempfile::tempdir().expect("tempdir");
        let path = home.path().join("settings.json");
        let initial = Settings {
            launch_at_login: false,
            ..Settings::default()
        };
        update_path(&path, |current| {
            *current = initial.clone();
        })
        .expect("seed the profile");

        let attempted = Settings {
            launch_at_login: true,
            ..Settings::default()
        };
        let error = update_path(&path, |current| {
            apply_settings(current, &attempted, |_| {
                Err("login item com.ruoxi.shell: cannot write".to_string())
            })
        })
        .expect("write the profile")
        .expect_err("the apply error reaches the saver");

        assert!(
            error.contains("com.ruoxi.shell"),
            "the failure names the login item"
        );
        assert!(
            !read_path(&path).launch_at_login,
            "the saved switch stays off when the login item was not installed"
        );
    }

    #[test]
    fn an_unchanged_switch_save_never_touches_the_login_item() {
        let mut current = Settings {
            launch_at_login: true,
            theme: "dawn".to_string(),
            ..Settings::default()
        };
        let next = Settings {
            launch_at_login: true,
            theme: "night".to_string(),
            ..Settings::default()
        };

        let previous = apply_settings(&mut current, &next, |_| {
            panic!("an unrelated save must not re-apply the login item")
        })
        .expect("an unrelated save does not depend on LaunchAgents");

        assert!(previous.launch_at_login);
        assert_eq!(current.theme, "night");
    }

    #[test]
    fn a_failed_profile_write_rolls_back_the_applied_switch() {
        let mut rollbacks = Vec::new();
        let error = finish_settings_save(
            Err("write settings: disk full".to_string()),
            Some(false),
            &Settings::default(),
            |previous| {
                rollbacks.push(previous);
                Ok(())
            },
        )
        .expect_err("the write error still reaches the saver");

        assert!(error.contains("disk full"));
        assert_eq!(
            rollbacks,
            vec![false],
            "the login item is put back to the switch the profile kept"
        );
    }

    #[test]
    fn a_failed_login_item_apply_comes_back_to_the_saver() {
        let home = tempfile::tempdir().expect("tempdir");
        let agents = home.path().join("Library/LaunchAgents");
        let installed = Path::new("/Applications/Ruoxi.app/Contents/MacOS/ruoxi-shell");
        let agent = agents.join("com.ruoxi.shell.plist");

        // Saving the switch on installs the agent as part of the save, so the
        // setting takes effect without a relaunch.
        let on = Settings {
            launch_at_login: true,
            ..Settings::default()
        };
        assert_eq!(
            apply_login_item_at(&on, installed, &agents),
            Ok(()),
            "saving the switch on must install the login item"
        );
        assert!(agent.exists(), "the agent file must exist after the save");

        // Saving it off removes it.
        let off = Settings {
            launch_at_login: false,
            ..Settings::default()
        };
        assert_eq!(apply_login_item_at(&off, installed, &agents), Ok(()));
        assert!(!agent.exists(), "the switch off must remove the agent");

        // The failure reaches the caller instead of being logged and dropped,
        // and it names the login item that did not happen so the person can
        // act on the message rather than on a silent no-op.
        let blocker = home.path().join("blocker");
        std::fs::write(&blocker, b"not a directory").expect("write the blocking file");
        let error = apply_login_item_at(&on, installed, &blocker.join("LaunchAgents"))
            .expect_err("an apply that could not write must not report success");
        assert!(
            error.contains("com.ruoxi.shell"),
            "the error must name the login item, got {error:?}"
        );
    }

    /// R5: the vault a meeting note lands in. A picked folder has to survive
    /// `settings.json` as the absolute path it really is, and anything that is
    /// not a folder on this Mac has to be refused where it was picked — not at
    /// write time, when the meeting is over and the notes are already
    /// transcribed.
    #[test]
    fn vault_path_must_be_an_existing_directory() {
        let home = tempfile::tempdir().expect("tempdir");
        let vault = home.path().join("Obsidian/Brain");
        fs::create_dir_all(&vault).expect("create the vault");

        // A directory is a vault, stored as the absolute path it resolves to.
        let accepted = validate_vault_path(&vault).expect("a directory is a vault");
        assert!(accepted.is_absolute());
        assert_eq!(accepted, vault.canonicalize().expect("canonical vault"));

        // ...and it comes back out of `settings.json` exactly as it went in.
        let settings = Settings {
            vault_path: Some(accepted.clone()),
            ..Settings::default()
        };
        let text = serde_json::to_string(&settings).expect("serialize");
        let back: Settings = serde_json::from_str(&text).expect("deserialize");
        assert_eq!(back.vault_path.as_deref(), Some(accepted.as_path()));
        assert_eq!(
            serde_json::from_str::<Settings>("{}")
                .expect("an empty profile")
                .vault_path,
            None,
            "a profile written before the vault existed has no vault"
        );

        // A folder that is not there is refused, and the message says why.
        let missing = home.path().join("Obsidian/NotThere");
        let error = validate_vault_path(&missing).expect_err("a missing folder is not a vault");
        assert!(error.contains("does not exist"), "got {error:?}");

        // A file is not a folder — a notebook marked down as a vault would put
        // the note on top of the user's own file.
        let file = home.path().join("notes.md");
        fs::write(&file, b"# notes").expect("write the file");
        let error = validate_vault_path(&file).expect_err("a file is not a vault");
        assert!(error.contains("not a directory"), "got {error:?}");

        // A relative path is refused before the filesystem is consulted: it
        // would mean a different folder in every process that opened it.
        let error = validate_vault_path(Path::new("Obsidian/Brain"))
            .expect_err("a relative path is not a vault");
        assert!(error.contains("absolute"), "got {error:?}");
    }

    #[test]
    fn generic_settings_save_preserves_the_validated_sidecar_config() {
        let mut current = Settings::default();
        apply_sidecar_config(&mut current, "python3", &default_sidecar_args(), true)
            .expect("seed a validated sidecar config");
        let mut next = current.clone();
        next.theme = "night".to_string();
        next.sidecar_command = "/missing/python".to_string();
        next.sidecar_args = vec!["--bogus".to_string()];

        apply_settings(&mut current, &next, |_| Ok(())).expect("unrelated save succeeds");

        assert_eq!(current.theme, "night");
        assert_eq!(
            current.sidecar_command, "python3",
            "set_settings must not overwrite the validated sidecar command"
        );
        assert_eq!(current.sidecar_args, default_sidecar_args());
    }

    #[test]
    fn bundled_brain_layout_seam_detects_the_packaged_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(!bundled_brain_in_resource_dir(None));
        assert!(!bundled_brain_in_resource_dir(Some(dir.path())));

        let brain_dir = dir.path().join("brain");
        fs::create_dir_all(&brain_dir).expect("create brain resource dir");
        assert!(!bundled_brain_in_resource_dir(Some(dir.path())));

        fs::create_dir_all(brain_dir.join("brain")).expect("directory named brain is not a file");
        assert!(!bundled_brain_in_resource_dir(Some(dir.path())));

        fs::remove_dir(brain_dir.join("brain")).expect("clear directory slot");
        fs::write(brain_dir.join("brain"), b"frozen brain").expect("write brain file");
        assert!(bundled_brain_in_resource_dir(Some(dir.path())));
    }

    #[cfg(unix)]
    fn make_sidecar_executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path)
            .expect("executable metadata")
            .permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).expect("mark sidecar executable");
    }

    #[cfg(not(unix))]
    fn make_sidecar_executable(_path: &Path) {}

    /// R2 (RFC-0033 §4.2): `set_sidecar_config` validates before writing, so
    /// every bad command is refused with a plain sentence naming the reason
    /// and the path/name while the saved command and arguments stay untouched.
    /// A valid absolute executable or a bare name on PATH is stored with the
    /// typed spelling and cleaned arguments, and the exact default is accepted
    /// when a bundled brain exists even without `python3` on PATH.
    #[test]
    fn sidecar_config_validation_refuses_bad_commands_and_keeps_saved_profile() {
        let home = tempfile::tempdir().expect("tempdir");
        let profile = home.path().join("settings.json");
        update_path(&profile, |settings| {
            settings.sidecar_command = "/opt/original/bin/python".to_string();
            settings.sidecar_args =
                vec!["-m".to_string(), "app.interfaces.sidecar".to_string()];
        })
        .expect("seed saved profile");
        let saved_before = read_path(&profile);

        let refused = |command: &str, args: &[String], expected: &str| {
            let error = validate_sidecar_config(command, args, false)
                .expect_err(&format!("{command:?} must be refused"));
            assert!(
                error.contains(expected),
                "command {command:?}: expected {expected:?}, got {error:?}"
            );
        };

        refused("   ", &[], "sidecar command is empty");
        refused("", &[], "sidecar command is empty");
        refused(".venv/bin/python", &[], "must be an absolute path");
        refused("~/bin/python", &[], "must be an absolute path");

        let missing = home.path().join("missing/python");
        refused(&missing.display().to_string(), &[], "does not exist");

        let directory = home.path().join("a-directory");
        fs::create_dir_all(&directory).expect("create directory");
        refused(&directory.display().to_string(), &[], "is not a file");

        let not_executable = home.path().join("not-executable");
        fs::write(&not_executable, b"#!/bin/sh\n").expect("write plain file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(&not_executable)
                .expect("metadata")
                .permissions();
            permissions.set_mode(0o644);
            fs::set_permissions(&not_executable, permissions).expect("chmod plain file");
            refused(
                &not_executable.display().to_string(),
                &[],
                "is not executable",
            );
        }

        let empty_bin = home.path().join("empty-bin");
        fs::create_dir_all(&empty_bin).expect("create empty bin");
        let missing_bare = "ruoxi-sidecar-not-on-path";
        let error = validate_sidecar_config_with_path(
            missing_bare,
            &[],
            false,
            Some(empty_bin.as_os_str()),
        )
        .expect_err("a bare name not on PATH is refused");
        assert!(
            error.contains("not found on PATH"),
            "got {error:?}"
        );
        assert!(
            error.contains("use an absolute path"),
            "the bare-name refusal must point at an absolute path, got {error:?}"
        );
        assert!(error.contains(missing_bare), "got {error:?}");

        // The save seam must leave the saved profile byte-for-byte unchanged
        // when validation refuses the command.
        let refused_write = update_path(&profile, |settings| {
            apply_sidecar_config(settings, "~/bin/python", &[], false)
                .map(|_| settings.clone())
        });
        assert!(
            refused_write
                .expect("the locked update itself succeeds")
                .is_err(),
            "the update closure must propagate the refusal"
        );
        assert_eq!(
            read_path(&profile),
            saved_before,
            "a refused save must leave the saved command and arguments unchanged"
        );

        // A bare name that is a real executable on PATH is accepted, keeps the
        // typed spelling, trims each argument and drops empty tokens.
        let bin = home.path().join("bin");
        fs::create_dir_all(&bin).expect("create bin");
        let bare_path = bin.join("ruoxi-test-python");
        fs::write(&bare_path, b"#!/bin/sh\n").expect("write bare executable");
        make_sidecar_executable(&bare_path);
        let (stored_command, stored_args) = validate_sidecar_config_with_path(
            "  ruoxi-test-python  ",
            &[
                " -m ".to_string(),
                "".to_string(),
                "   ".to_string(),
                "  app.interfaces.sidecar  ".to_string(),
                "--debug".to_string(),
            ],
            false,
            Some(bin.as_os_str()),
        )
        .expect("a bare executable on PATH is accepted");
        assert_eq!(stored_command, "ruoxi-test-python");
        assert_eq!(
            stored_args,
            vec!["-m", "app.interfaces.sidecar", "--debug"]
        );

        // An absolute executable is accepted and stored through the same
        // validate-before-update seam with the trimmed typed spelling.
        let absolute = home.path().join("venv/bin/python");
        fs::create_dir_all(absolute.parent().expect("parent")).expect("create venv");
        fs::write(&absolute, b"#!/bin/sh\n").expect("write absolute executable");
        make_sidecar_executable(&absolute);
        let absolute_command = format!("  {}  ", absolute.display());
        let saved = update_path(&profile, |settings| {
            apply_sidecar_config(
                settings,
                &absolute_command,
                &[
                    " ".to_string(),
                    "-m".to_string(),
                    " app.interfaces.sidecar ".to_string(),
                ],
                false,
            )
            .map(|_| settings.clone())
        })
        .expect("the locked update itself succeeds")
        .expect("an existing absolute executable is accepted");
        assert_eq!(saved.sidecar_command, absolute.display().to_string());
        assert_eq!(
            saved.sidecar_args,
            vec!["-m".to_string(), "app.interfaces.sidecar".to_string()]
        );
        assert_eq!(read_path(&profile), saved);

        // The exact default stays savable on a Python-free Mac when a bundled
        // brain file exists, but a non-default command still needs an
        // executable and a missing bundled brain does not excuse the default.
        let (default_command, default_args) = validate_sidecar_config_with_path(
            " python3 ",
            &[
                "-m".to_string(),
                "app.interfaces.sidecar".to_string(),
            ],
            true,
            Some(empty_bin.as_os_str()),
        )
        .expect("bundled brain accepts the exact default without python3 on PATH");
        assert_eq!(default_command, "python3");
        assert_eq!(default_args, default_sidecar_args());

        let error = validate_sidecar_config_with_path(
            "python3",
            &default_sidecar_args(),
            false,
            Some(empty_bin.as_os_str()),
        )
        .expect_err("without a bundled brain python3 must resolve on PATH");
        assert!(error.contains("not found on PATH"), "got {error:?}");

        let error = validate_sidecar_config_with_path(
            "python3",
            &["--debug".to_string()],
            true,
            Some(empty_bin.as_os_str()),
        )
        .expect_err("the bundled-brain exception covers only the exact default");
        assert!(error.contains("not found on PATH"), "got {error:?}");
    }

    /// R3 (RFC-0033 §4.2, §5): a valid sidecar save that changes the command
    /// or arguments emits `settings:changed` and the existing listener path
    /// requests exactly one brain recycle; an unchanged save still emits the
    /// saved state without recycling, and a refused save emits nothing and
    /// leaves the profile untouched.
    #[test]
    fn sidecar_config_save_recycles_brain_only_on_change() {
        let _epoch = crate::supervisor::lock_brain_epoch_test();
        let home = tempfile::tempdir().expect("tempdir");
        let profile = home.path().join("settings.json");
        let bin = home.path().join("bin");
        fs::create_dir_all(&bin).expect("create bin");
        let first = bin.join("python-first");
        let second = bin.join("python-second");
        for executable in [&first, &second] {
            fs::write(executable, b"#!/bin/sh\n").expect("write executable");
            make_sidecar_executable(executable);
        }

        let seeded = update_path(&profile, |settings| {
            settings.sidecar_command = first.display().to_string();
            settings.sidecar_args = vec!["-m".to_string(), "app.interfaces.sidecar".to_string()];
            settings.clone()
        })
        .expect("seed sidecar profile");
        let baseline = std::sync::Mutex::new(seeded.clone());

        let run_save = |command: &str, args: &[String], bundled_brain: bool| {
            let mut emitted: Vec<Settings> = Vec::new();
            let result = update_path(&profile, |settings| {
                apply_sidecar_config(settings, command, args, bundled_brain)
                    .map(|_| settings.clone())
            })
            .and_then(|inner| inner);
            let result = finish_sidecar_config_save(result, |saved| emitted.push(saved.clone()));
            (result, emitted)
        };

        let before = crate::supervisor::brain_epoch();

        // Changing the arguments is a spawn-read change: one emit, one recycle.
        let changed_args = vec![
            "-m".to_string(),
            "app.interfaces.sidecar".to_string(),
            "--debug".to_string(),
        ];
        let (result, emitted) = run_save(&first.display().to_string(), &changed_args, false);
        let saved = result.expect("a valid changed save succeeds");
        assert_eq!(emitted.len(), 1, "a successful save emits settings:changed once");
        assert_eq!(emitted[0], saved, "the emitted state is the saved profile");
        let payload = serde_json::to_string(&emitted[0]).expect("serialize emitted payload");
        assert!(
            crate::supervisor::handle_settings_changed(&baseline, &payload),
            "a changed sidecar config must request a brain recycle through the listener"
        );
        assert_eq!(
            crate::supervisor::brain_epoch(),
            before + 1,
            "a changed sidecar save requests exactly one brain recycle"
        );

        // Saving the same command and arguments again still emits the saved
        // state, but requests no recycle.
        let (result, emitted) = run_save(&first.display().to_string(), &changed_args, false);
        let saved = result.expect("an unchanged save succeeds");
        assert_eq!(emitted.len(), 1, "an unchanged save still emits the saved state");
        assert_eq!(emitted[0], saved);
        let payload = serde_json::to_string(&emitted[0]).expect("serialize emitted payload");
        assert!(
            !crate::supervisor::handle_settings_changed(&baseline, &payload),
            "an unchanged sidecar save must not request a recycle"
        );
        assert_eq!(
            crate::supervisor::brain_epoch(),
            before + 1,
            "an unchanged sidecar save must not bump the brain epoch"
        );

        // A refused save emits nothing and leaves the profile byte-for-byte
        // unchanged (so the recycle count does not move either).
        let saved_before = fs::read(&profile).expect("read saved profile");
        let (result, emitted) = run_save("~/bin/python", &changed_args, false);
        let error = result.expect_err("a relative path is refused");
        assert!(error.contains("absolute path"), "got {error:?}");
        assert!(emitted.is_empty(), "a refused save must emit nothing");
        assert_eq!(
            fs::read(&profile).expect("read saved profile"),
            saved_before,
            "a refused save must leave the saved profile unchanged"
        );
        assert_eq!(
            crate::supervisor::brain_epoch(),
            before + 1,
            "a refused save must not request a recycle"
        );

        // Changing the command itself is also one emit and one recycle.
        let (result, emitted) = run_save(&second.display().to_string(), &changed_args, false);
        let saved = result.expect("a valid changed command succeeds");
        assert_eq!(saved.sidecar_command, second.display().to_string());
        assert_eq!(emitted.len(), 1, "a changed command save emits once");
        let payload = serde_json::to_string(&emitted[0]).expect("serialize emitted payload");
        assert!(
            crate::supervisor::handle_settings_changed(&baseline, &payload),
            "a changed command must request a brain recycle"
        );
        assert_eq!(
            crate::supervisor::brain_epoch(),
            before + 2,
            "a changed command requests exactly one more brain recycle"
        );
    }

    /// PR #120 review, finding 3: the lost-update fix in that pull request
    /// covered the two rebuild commands, so a short writer — a voice or a rate
    /// save — could still read the profile, lose the race to a rebuild's write,
    /// and put the old `backend` back. The read and the write are one step now,
    /// taken under one lock, so a value that landed after a reader's read
    /// survives that reader's write.
    #[test]
    fn a_write_that_lands_after_a_reader_read_is_kept() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let mut seed = Settings::default();
        seed.tts.backend = "cpu".to_string();
        write_path(&path, &seed).expect("seed the profile");

        // The shape the finding named: a short writer reads, a device rebuild
        // lands, and only then does the short writer write.
        let stale = read_path(&path);
        update_path(&path, |settings| settings.tts.backend = "metal".to_string())
            .expect("the rebuild lands");
        update_path(&path, |settings| settings.tts.rate = 1.25).expect("the rate save");

        let after = read_path(&path);
        assert_eq!(
            after.tts.backend, "metal",
            "the rebuild's backend survives the save that read the profile before it"
        );
        assert_eq!(after.tts.rate, 1.25, "and the rate save is written");
        assert_eq!(
            stale.tts.backend, "cpu",
            "the snapshot the old shape would have written is the lost update"
        );
    }

    /// PR #233 review, finding 2: write_path is the only profile writer, so it
    /// replaces the file atomically through a temp file and rename instead of
    /// truncating it in place, where a crash or a racing read could see a
    /// truncated file the parse fallback silently resets to defaults.
    #[test]
    fn a_profile_write_replaces_the_file_atomically() {
        use std::os::unix::fs::MetadataExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let seed = Settings::default();
        write_path(&path, &seed).expect("seed the profile");
        let before = fs::metadata(&path).expect("seed metadata").ino();

        let mut next = seed.clone();
        next.tts.rate = 1.25;
        write_path(&path, &next).expect("rewrite the profile");

        let after = fs::metadata(&path).expect("rewritten metadata").ino();
        assert_ne!(
            before, after,
            "the rewrite must replace the inode through rename, not truncate in place"
        );
        assert_eq!(read_path(&path).tts.rate, 1.25);
        let leftovers: Vec<String> = fs::read_dir(dir.path())
            .expect("read dir")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name != "settings.json")
            .collect();
        assert!(
            leftovers.is_empty(),
            "no temp file may remain after the rename: {leftovers:?}"
        );
    }

    /// PR #233 review, finding 5: an update that changes nothing must not
    /// write, so deleting a model that is not selected never touches the
    /// profile (and cannot fail after its files are already gone).
    #[test]
    fn an_unchanged_update_does_not_write_the_profile() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("settings.json");
        let original = "{\n  \"extra\": \"kept\"\n}\n";
        fs::write(&path, original).expect("seed the profile");

        let unchanged = update_path(&path, |settings| {
            if settings.stt.model == "unrelated" {
                settings.stt.model.clear();
            }
            "ok"
        });

        assert_eq!(
            unchanged.expect("an unchanged update is not an error"),
            "ok"
        );
        assert_eq!(
            fs::read_to_string(&path).expect("read the profile"),
            original,
            "an unchanged update must leave the profile file untouched"
        );
        update_path(&path, |settings| {
            settings.tts.rate = 1.5;
        })
        .expect("a real change still writes");
        assert_eq!(read_path(&path).tts.rate, 1.5);
    }

    /// The other half of finding 3: only one function may open the profile for
    /// writing, so a writer added later cannot carry the whole-struct snapshot
    /// back in. `fs::write` appears once, in `write_path`, and the whole-struct
    /// `save` that every writer used is gone.
    #[test]
    fn the_profile_is_written_through_one_locked_path() {
        let source = include_str!("settings.rs");
        // The tests below write files of their own; only the module's own body
        // is the profile writer.
        let production = &source[..source.find("#[cfg(test)]").expect("a tests module")];

        /// The offset of the one declaration of a top-level `fn`, found only
        /// after refusing to guess between two matches: `find` answers with the
        /// first occurrence, so a prose comment that spells the signature out
        /// could otherwise stand in for the declaration.
        fn declared_once(production: &str, decl: &str) -> usize {
            let found = production.matches(decl).count();
            assert_eq!(
                found, 1,
                "{decl} is declared exactly once in the production region (found {found})"
            );
            production.find(decl).expect("the declaration exists")
        }

        /// The byte span of a top-level `fn`, from its declaration line to the
        /// column-zero `}` that closes it — the same brace assumption the
        /// `write_path` body slice above already makes.
        fn function_span(production: &str, decl: &str) -> (usize, usize) {
            let start = declared_once(production, decl);
            let end = production[start..]
                .find("\n}\n")
                .map(|i| start + i + 1)
                .expect("a top-level fn closes with a column-zero brace");
            (start, end)
        }

        assert_eq!(
            production.matches("fs::write(").count(),
            1,
            "one write path, under the profile lock"
        );
        let write_path = declared_once(production, "fn write_path(");
        let body = &production[write_path..];
        let body = &body[..body.find("\n}\n").expect("write_path closes")];
        assert!(
            body.contains("fs::write("),
            "the only file write is write_path's, which every caller reaches under the lock"
        );
        // PR #125 review, finding 1: the comment on the search flag promises the
        // lock covers *any* other settings write, which is only true if no
        // module can bypass `update`. That holds by visibility rather than by the
        // list below: the profile's path and both halves of the seam are private,
        // so from outside this module `update` is the only write entry there is,
        // and it takes the lock. Pin the visibility, or the promise is a comment.
        for helper in [
            "fn settings_path(",
            "fn read_path(",
            "fn update_path<T>(",
            "fn write_path(",
        ] {
            let at = declared_once(production, helper);
            let start = production[..at].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let end = production[at..]
                .find('\n')
                .map(|i| at + i)
                .unwrap_or(production.len());
            let line = &production[start..end];
            assert!(
                !line.contains("pub"),
                "{helper} stays module-private, so no other module holds the profile path"
            );
        }
        declared_once(production, "pub fn update<T>(");
        // Privacy alone does not keep the lock on the write. Both halves of the
        // seam are private, but a `pub fn` added to this same module could call
        // `write_path` directly and skip the lock in `update_path`, and every
        // assertion above would still pass. Pin the reach instead: each half is
        // called from inside the body of the function that takes the lock, and
        // from nowhere else.
        //
        // The body span is what makes "nowhere else" true. Attributing a call to
        // the nearest preceding `fn ` line misses every other declaration form
        // (`pub(crate) fn`, `async fn`, an indented `fn`), so a bypass declared
        // below `update_path` would have been credited to it; requiring the call
        // to fall inside `update_path`'s own body catches that. The lock is part
        // of the pin, not of the message: `update_path` has to hold a write lock
        // guard for its callers to be writing under one.
        //
        // The scan is literal, deliberately. A comment or string that spells a
        // helper's name fails here rather than passing unnoticed, and a change of
        // call form — `update_path::<T>(`, `let w = write_path;`, a new
        // declaration form for the owner — trips the vacuity assert below with
        // the count it saw instead of rotting into a green pass.
        for (helper, owner, lock) in [
            ("write_path(", "fn update_path<T>(", Some("write_lock()")),
            // `update` holds no guard of its own: it is the public entry, and the
            // lock it promises is the one `update_path` takes for it.
            ("update_path(", "pub fn update<T>(", None),
        ] {
            let (owner_at, owner_end) = function_span(production, owner);
            let body = &production[owner_at..owner_end];
            if let Some(lock) = lock {
                assert!(
                    body.contains(lock),
                    "{owner} takes the profile lock ({lock}) before it writes"
                );
            }
            let mut calls = 0;
            for (at, _) in production.match_indices(helper) {
                if production[..at].trim_end().ends_with("fn") {
                    continue; // the declaration, not a call
                }
                calls += 1;
                assert!(
                    owner_at < at && at < owner_end,
                    "{helper} is called only from inside {owner}'s body, which holds the \
                     profile lock (call at byte {at}, body {owner_at}..{owner_end})"
                );
            }
            assert!(
                calls > 0,
                "{owner} still calls {helper}, so this pin can fail (found {calls} calls)"
            );
        }
        for (module, text) in [
            ("tts.rs", include_str!("tts.rs")),
            ("llm.rs", include_str!("llm.rs")),
            ("models.rs", include_str!("models.rs")),
            ("panel.rs", include_str!("panel.rs")),
            ("tray.rs", include_str!("tray.rs")),
            ("search.rs", include_str!("search.rs")),
        ] {
            assert!(
                !text.contains("settings::save("),
                "{module} writes the profile through update, never a snapshot of its own"
            );
            assert!(
                !text.contains("serde_json::to_string_pretty"),
                "{module} does not encode the profile itself"
            );
        }
    }

    /// PR #317 review finding 3: a successful save folds the profile into the
    /// shared live-context buffer through `sync_settings` before returning, so
    /// an off-list added in Settings purges held frames immediately instead of
    /// waiting for the next pump tick.
    #[test]
    fn finish_settings_save_syncs_live_context_on_success() {
        let _guard = crate::ask::WATCH_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        crate::live_context::clear_shared();
        let mut watching = Settings::default();
        watching.live_context.enabled = true;
        crate::live_context::sync_settings(&watching);
        let window = crate::live_context::LiveWindow {
            pid: 1,
            app: "1Password".to_string(),
            title: "Vault".to_string(),
        };
        let frame = crate::live_context::LiveFrame {
            png: vec![0x89, b'P', b'N', b'G'],
            w_px: 1,
            h_px: 1,
            at_ms: 0,
        };
        crate::live_context::admit_shared(&window, frame).expect("held before the off-list");
        assert!(matches!(
            crate::live_context::shared_mark(),
            crate::live_context::LiveMark::Watch { .. }
        ));

        let mut saved = watching.clone();
        saved.live_context.off_list = vec!["1password".to_string()];
        let outcome = finish_settings_save(
            Ok(Ok(watching.clone())),
            None,
            &saved,
            |_| panic!("a successful save has nothing to roll back"),
        )
        .expect("a successful save returns the previous profile");
        assert_eq!(outcome, watching);
        assert_eq!(
            crate::live_context::shared_mark(),
            crate::live_context::LiveMark::Waiting,
            "the saved off-list purges the shared buffer before the save returns"
        );

        crate::live_context::clear_shared();
        crate::live_context::sync_settings(&Settings::default());
    }

    /// PR #331 review finding 1: a save whose inner apply returned Err wrote
    /// nothing, so it must not fold the rejected profile into the shared
    /// live-context buffer and purge frames held under the persisted profile.
    #[test]
    fn finish_settings_save_leaves_live_context_alone_on_apply_error() {
        let _guard = crate::ask::WATCH_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        crate::live_context::clear_shared();
        let mut watching = Settings::default();
        watching.live_context.enabled = true;
        crate::live_context::sync_settings(&watching);
        let window = crate::live_context::LiveWindow {
            pid: 1,
            app: "1Password".to_string(),
            title: "Vault".to_string(),
        };
        let frame = crate::live_context::LiveFrame {
            png: vec![0x89, b'P', b'N', b'G'],
            w_px: 1,
            h_px: 1,
            at_ms: 0,
        };
        crate::live_context::admit_shared(&window, frame).expect("held before the rejected save");

        let mut rejected = watching.clone();
        rejected.live_context.off_list = vec!["1password".to_string()];
        let error = finish_settings_save(
            Ok(Err("login item com.ruoxi.shell: cannot write".to_string())),
            None,
            &rejected,
            |_| panic!("a rejected apply has nothing to roll back"),
        )
        .expect_err("the apply error reaches the saver");
        assert!(error.contains("cannot write"));
        assert!(
            matches!(
                crate::live_context::shared_mark(),
                crate::live_context::LiveMark::Watch { .. }
            ),
            "a rejected save must not purge frames held under the persisted profile"
        );
        let held = crate::live_context::ask_snapshot(true)
            .expect("the held frame survives a rejected save");
        assert_eq!(held.len(), 1);
        assert_eq!(held[0]["app"], "1Password");
        assert_eq!(held[0]["title"], "Vault");

        crate::live_context::clear_shared();
        crate::live_context::sync_settings(&Settings::default());
    }

    /// PR #331 review finding 1's atomicity question: the login-item apply
    /// runs inside `apply_settings` before `update_path` writes anything, so a
    /// rejected apply leaves the profile on disk untouched, skips the rollback
    /// branch, and keeps the live-context buffer on the persisted profile.
    #[test]
    fn a_failed_login_item_apply_writes_nothing_and_keeps_held_frames() {
        let _guard = crate::ask::WATCH_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let home = tempfile::tempdir().expect("tempdir");
        let path = home.path().join("settings.json");
        let mut watching = Settings::default();
        watching.live_context.enabled = true;
        update_path(&path, |current| {
            *current = watching.clone();
        })
        .expect("seed the persisted profile");

        crate::live_context::clear_shared();
        crate::live_context::sync_settings(&watching);
        let window = crate::live_context::LiveWindow {
            pid: 1,
            app: "1Password".to_string(),
            title: "Vault".to_string(),
        };
        let frame = crate::live_context::LiveFrame {
            png: vec![0x89, b'P', b'N', b'G'],
            w_px: 1,
            h_px: 1,
            at_ms: 0,
        };
        crate::live_context::admit_shared(&window, frame).expect("held before the rejected save");

        let mut rejected = watching.clone();
        rejected.launch_at_login = true;
        rejected.live_context.off_list = vec!["1password".to_string()];
        let mut applied_from: Option<bool> = None;
        let result = update_path(&path, |current| {
            let before = current.launch_at_login;
            let outcome = apply_settings(current, &rejected, |_| {
                Err("login item com.ruoxi.shell: cannot write".to_string())
            });
            if outcome.is_ok() && before != rejected.launch_at_login {
                applied_from = Some(before);
            }
            outcome
        });

        assert_eq!(
            read_path(&path),
            watching,
            "a rejected apply must leave settings.json untouched"
        );
        let error = finish_settings_save(result, applied_from, &rejected, |_| {
            panic!("a rejected apply wrote nothing to roll back")
        })
        .expect_err("the apply error reaches the saver");
        assert!(error.contains("cannot write"));
        let held = crate::live_context::ask_snapshot(true)
            .expect("the persisted profile's held frame survives the rejected save");
        assert_eq!(held.len(), 1);
        assert_eq!(held[0]["app"], "1Password");

        crate::live_context::clear_shared();
        crate::live_context::sync_settings(&Settings::default());
    }
}
