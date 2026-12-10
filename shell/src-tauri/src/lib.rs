//! Ruoxi desktop companion shell — M0 scaffold (W1).
//!
//! - Tray-resident; the frameless result panel window (W4) stays hidden until shown.
//! - Accessory activation policy on macOS (no Dock icon) — AC-01.
//! - Single instance lock.
//! - Settings persisted as JSON in the app data dir.
//! - Brain sidecar supervised per RFC-0002 §4.7 (W5 counterpart).

pub mod ask;
pub mod brain;
pub mod brief;
pub mod capture;
pub mod capture_store;
pub mod memory;
pub mod displays;
pub mod hotkeys;
pub mod insert;
pub mod llm;
pub mod login_item;
pub mod meeting;
pub mod meeting_capture;
pub mod meeting_note;
pub mod meeting_notice;
pub mod meeting_recorder;
pub mod meeting_session;
pub mod meeting_audio;
mod mixer;
mod system_audio;
pub mod models;
pub mod overlay;
pub mod reflect;
pub mod panel;
pub mod permissions;
pub mod settings;
pub mod stt_backend;
pub mod stt_bench;
pub mod stt_language;
pub mod supervisor;
pub mod timeline;
pub mod tts;
pub mod voice;

#[cfg(target_os = "macos")]
pub mod ptt;

mod tray;

use serde_json::Value;

/// Routes upstream JSON-RPC methods issued by the Python brain (Rust-backed
/// tools per RFC-0008): `capture.lookup`, `timeline.query`, …
pub trait RequestRouter: Send + Sync {
    /// Whether this router owns `method`; chains use it to dispatch without
    /// mistaking a domain error for an unknown method.
    fn handles(&self, method: &str) -> bool {
        let _ = method;
        true
    }
    fn route(&self, method: &str, params: &Value) -> Result<Value, String>;
}

pub fn run() {
    #[cfg(target_os = "macos")]
    let (intent_tx, intent_rx) = std::sync::mpsc::channel::<hotkeys::CaptureIntent>();
    #[cfg(target_os = "macos")]
    let tray_intents = Some(intent_tx.clone());
    #[cfg(not(target_os = "macos"))]
    let tray_intents = None;
    let brain = brain::BrainLink::new();
    let supervisor_brain = brain.clone();

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _args, _cwd| {
            // M0: there is no window to focus; a second launch is a no-op.
        }))
        .manage(brain)
        .manage(overlay::OverlayState::new());
    #[cfg(target_os = "macos")]
    let builder = builder.plugin(capture_shortcut_plugin(intent_tx));
    builder
        .invoke_handler(tauri::generate_handler![
            settings::get_settings,
            settings::set_settings,
            settings::set_vault_path,
            settings::show_settings,
            settings::show_onboarding,
            settings::hide_onboarding,
            settings::resize_onboarding,
            hotkeys::validate_hotkey,
            hotkeys::validate_dismiss_hotkey,
            panel::show_panel,
            panel::hide_panel,
            panel::set_panel_mode,
            panel::begin_panel_drag,
            ask::voice_ask_start,
            ask::voice_ask_stop,
            ask::voice_ask_cancel,
            insert::insert_answer,
            insert::undo_insertion,
            insert::panel_write_affordance,
            insert::copy_answer,
            memory::memory_save_semantic,
            memory::memory_list,
            memory::memory_archive,
            memory::memory_archived_list,
            memory::memory_restore,
            brain::session_ask,
            brain::session_abort,
            models::stt_catalog,
            models::stt_download,
            models::download_cancel,
            models::stt_select,
            models::stt_delete,
            tts::tts_list_voices,
            tts::tts_test_voice,
            tts::tts_save_voice,
            tts::tts_save_engine,
            tts::tts_save_rate,
            tts::tts_kokoro_voices,
            tts::tts_download_kokoro,
            tts::tts_bundle_bytes,
            tts::tts_synthesize,
            tts::tts_speak_text,
            tts::tts_stop,
            models::tts_model_catalog,
            models::tts_model_select,
            llm::llm_save_config,
            llm::llm_clear_api_key,
            llm::llm_test,
            permissions::permissions_status,
            permissions::permissions_request,
            permissions::open_privacy_pane,
            capture_store::capture_store_stats,
            capture_store::capture_delete_all,
            capture_store::capture_set_pinned,
            timeline::show_timeline,
            timeline::timeline_list,
            timeline::capture_thumbnail,
            timeline::capture_original,
            displays::list_displays,
            overlay::overlay_cancel,
            overlay::start_region_capture,
            overlay::capture_region_commit,
            meeting_recorder::meeting_indicator,
            meeting_notice::meeting_prompt_state,
            meeting_notice::meeting_prompt_answer,
            meeting_notice::meeting_indicator_state,
            meeting_notice::meeting_indicator_stop,
            meeting_capture::meeting_start,
            meeting_capture::meeting_stop
        ])
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            tray::install(app.handle(), tray_intents)?;
            tray::refresh_icon(app.handle());

            // Apply the saved launch-at-login switch once, so a person who
            // turned it on in an earlier session still has an agent after an
            // upgrade moved the app. Nothing is reported here — there is no
            // caller to report to, and RFC-0009 keeps the shell quiet — while
            // a switch flipped now reports through `set_settings`.
            let _ = login_item::sync(settings::load(app.handle()).launch_at_login);

            #[cfg(target_os = "macos")]
            {
                let (tx, rx) = std::sync::mpsc::channel::<bool>();
                // The tap keycode is read once here and the listener runs for
                // the life of the process: a rebind applies on the next app
                // start, not to an already-running event tap.
                let configured = settings::load(app.handle()).ptt_hotkey;
                let keycode = match hotkeys::ptt_keycode(&configured) {
                    Some(code) => {
                        eprintln!("ruoxi: ptt hotkey {configured:?} -> keycode {code}");
                        code
                    }
                    None => {
                        eprintln!(
                            "ruoxi: ptt hotkey {configured:?} cannot be mapped; falling back \
                             to F8 (keycode {})",
                            ptt::DEFAULT_PTT_KEYCODE
                        );
                        ptt::DEFAULT_PTT_KEYCODE
                    }
                };
                let mods = hotkeys::ptt_modifiers(&configured);
                eprintln!("ruoxi: ptt modifiers bitmask {mods:#x}");
                let voice_handle = app.handle().clone();
                match ptt::spawn_listener(keycode, mods, tx) {
                    Ok(_) => {
                        eprintln!("ruoxi: ptt listener active (keycode {keycode})");
                        let handle = app.handle().clone();
                        std::thread::spawn(move || {
                            while let Ok(pressed) = rx.recv() {
                                eprintln!(
                                    "ruoxi: ptt {}",
                                    if pressed { "pressed" } else { "released" }
                                );
                                let app = handle.clone();
                                if pressed {
                                    // Starting a new voice ask cuts any
                                    // read-aloud still speaking (user rule:
                                    // PTT, like Esc, stops the voice).
                                    crate::tts::stop_speaking();
                                    if panel::is_visible() {
                                        if let Err(e) = ask::begin_ask(&app) {
                                            eprintln!("ruoxi: ask recording: {e}");
                                        }
                                    } else if let Err(e) = ask::start_recording() {
                                        eprintln!("ruoxi: microphone: {e}");
                                    }
                                    tray::show_listening(&app);
                                    let runner = app.clone();
                                    let _ = runner.run_on_main_thread(move || {
                                        if let Some(tray) = app.tray_by_id("main") {
                                            let _ = tray.set_tooltip(Some("Ruoxi — listening"));
                                        }
                                    });
                                } else {
                                    tray::refresh_icon(&app);
                                    let runner = app.clone();
                                    let tooltip_app = app.clone();
                                    let _ = runner.run_on_main_thread(move || {
                                        if let Some(tray) = tooltip_app.tray_by_id("main") {
                                            let _ =
                                                tray.set_tooltip(Some("Ruoxi — brain connected"));
                                        }
                                    });
                                    if ask::is_active() {
                                        if let Err(e) = ask::finish_ask(&app) {
                                            eprintln!("ruoxi: voice ask: {e}");
                                        }
                                    } else if let Some(session) = ask::take_recording() {
                                        let samples = session.stop();
                                        eprintln!(
                                            "ruoxi: captured {} samples ({:.1}s)",
                                            samples.len(),
                                            samples.len() as f64 / voice::TARGET_RATE as f64
                                        );
                                        if !samples.is_empty() {
                                            if let Ok(dir) = std::env::var("RUOXI_S5_RECORD") {
                                                match voice::write_corpus_wav(&dir, &samples) {
                                                    Ok(path) => {
                                                        eprintln!(
                                                            "ruoxi: s5 corpus wrote {}",
                                                            path.display()
                                                        );
                                                    }
                                                    Err(e) => eprintln!(
                                                        "ruoxi: s5 corpus write failed: {e}"
                                                    ),
                                                }
                                            }
                                            let voice_handle = voice_handle.clone();
                                            std::thread::spawn(move || {
                                                run_ptt_transcription(voice_handle, samples);
                                            });
                                        }
                                    }
                                }
                            }
                        });
                    }
                    Err(ptt::PttError::PermissionDenied) => {
                        eprintln!(
                            "ruoxi: ptt unavailable — grant Accessibility to the launching app                              (e.g. Terminal) in Privacy & Security, then restart"
                        );
                        if let Some(tray) = app.tray_by_id("main") {
                            let _ = tray.set_tooltip(Some(
                                "Ruoxi — grant Accessibility (Privacy & Security) for push-to-talk",
                            ));
                        }
                    }
                    Err(e) => eprintln!("ruoxi: ptt listener failed: {e:?}"),
                }
            }

            #[cfg(target_os = "macos")]
            {
                let handle = app.handle().clone();
                let rx = intent_rx;
                std::thread::spawn(move || capture_worker(handle, rx));
            }

            #[cfg(target_os = "macos")]
            {
                // Built here rather than in tauri.conf.json: macOS only honors
                // canJoinAllSpaces (the panel floating over another app's
                // fullscreen Space) for windows created under the accessory
                // activation policy set above, and a configured window would
                // already exist under the regular policy by now.
                if let Err(e) = tauri::WebviewWindowBuilder::new(
                    app,
                    panel::PANEL_LABEL,
                    tauri::WebviewUrl::App("index.html?view=panel".into()),
                )
                .title("Ruoxi")
                .inner_size(panel::PANEL_W, panel::PANEL_H)
                .resizable(false)
                .decorations(false)
                .transparent(true)
                .focused(false)
                .visible(false)
                .shadow(false)
                .accept_first_mouse(true)
                .build()
                {
                    eprintln!("ruoxi: panel window build failed: {e}");
                }
                panel::apply_macos_panel_style(app.handle());
                panel::install_drag_watcher(app.handle());
                if let Err(e) = panel::spawn_esc_dismiss(app.handle().clone()) {
                    eprintln!("ruoxi: esc dismiss unavailable: {e}");
                }
                // The panel is part of the desktop from launch: open it in the
                // configured mode (mini by default) once the webview has had a
                // moment to load, so the first paint is not a blank flash.
                let launch = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(700));
                    panel::show(&launch);
                });

                // A window rule matching is the app's chance to ask before a
                // meeting is recorded; the prompt never starts one itself.
                meeting_notice::watch(app.handle().clone());
            }

            // Settings changes recycle the brain: offline/model/key are read
            // from the environment at spawn, so a flip must respawn to apply.
            tauri::Listener::listen(app, "settings:changed", |_event| {
                supervisor::request_brain_restart();
            });

            // The dismiss hotkey is a setting, so it registers here rather
            // than with the static capture accelerators; changes apply on the
            // next start (same contract as push-to-talk).
            {
                use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
                let dismiss = settings::load(app.handle()).dismiss_hotkey;
                match dismiss.parse::<Shortcut>() {
                    Ok(shortcut) => {
                        if let Err(e) =
                            app.global_shortcut().on_shortcut(shortcut, |app, s, event| {
                                if event.state == ShortcutState::Pressed {
                                    eprintln!("ruoxi: hotkey {s} -> dismiss panel");
                                    panel::hide(app);
                                }
                            })
                        {
                            eprintln!("ruoxi: dismiss hotkey {dismiss:?} register failed: {e}");
                        }
                    }
                    Err(e) => eprintln!("ruoxi: dismiss hotkey {dismiss:?} invalid: {e}"),
                }
            }

            // Clean install: the setup ritual runs first — permissions have
            // not been granted and the model is unconfigured until it does.
            // Completing the ritual clears the flag; a reinstall keeps the
            // app data and skips straight to the desktop.
            if settings::load(app.handle()).needs_onboarding {
                settings::show_onboarding_window(app.handle());
            }

            let handle = app.handle().clone();
            let brain = supervisor_brain.clone();
            tauri::async_runtime::spawn(async move {
                supervisor::run(handle, brain).await;
            });

            // Nightly reflection (RFC-0011 D7): distil yesterday's diary into
            // semantic facts off the interactive path.
            reflect::spawn(app.handle().clone(), supervisor_brain.clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("ruoxi: failed to start nova shell");
}

#[cfg(target_os = "macos")]
fn capture_shortcut_plugin(
    intents: std::sync::mpsc::Sender<hotkeys::CaptureIntent>,
) -> tauri::plugin::TauriPlugin<tauri::Wry> {
    use tauri_plugin_global_shortcut::ShortcutState;
    tauri_plugin_global_shortcut::Builder::new()
        .with_shortcuts(hotkeys::ALL_ACCELERATORS)
        .expect("register capture shortcuts")
        .with_handler(move |_app, shortcut, event| {
            if event.state != ShortcutState::Pressed {
                return;
            }
            if let Some(intent) = hotkeys::intent_from_accelerator(&shortcut.to_string()) {
                eprintln!("ruoxi: hotkey {shortcut} -> {intent:?}");
                let _ = intents.send(intent);
            }
        })
        .build()
}

#[cfg(target_os = "macos")]
fn capture_worker(
    handle: tauri::AppHandle,
    intents: std::sync::mpsc::Receiver<hotkeys::CaptureIntent>,
) {
    use tauri::Manager;
    let data_dir = match handle.path().app_data_dir() {
        Ok(dir) => dir,
        Err(e) => {
            eprintln!("ruoxi: app data dir unavailable: {e}");
            return;
        }
    };
    let store = match capture_store::CaptureStore::open(&data_dir) {
        Ok(store) => store,
        Err(e) => {
            eprintln!("ruoxi: capture store failed to open: {e}");
            return;
        }
    };
    while let Ok(intent) = intents.recv() {
        // The policy is read per intent, not once at start: a tighter cap saved
        // in Settings has to bound the very next capture, and the store only
        // trims through the policy it holds.
        let current = settings::load(&handle);
        store.set_policy(current.retention_policy());
        let result = match intent {
            hotkeys::CaptureIntent::Fullscreen => {
                capture::capture_fullscreen(current.fullscreen_display_id)
            }
            hotkeys::CaptureIntent::Window => capture::capture_window(std::process::id()),
            hotkeys::CaptureIntent::Region => match overlay::start(&handle) {
                Ok(()) => continue,
                Err(e) => {
                    eprintln!("ruoxi: overlay start failed, using system picker: {e}");
                    capture::capture_region_interactive()
                }
            },
        };
        // What the insert's trim removed, if anything: raised as the tray's
        // last-trim line so a capture that cost the store older images says so.
        let mut trimmed = capture_store::Trimmed::default();
        let message = match result {
            Ok(cap) => {
                // The capture's screen origin travels beside the record (the
                // store schema has no x/y): CG top-left points for placement.
                let origin = (cap.origin_x, cap.origin_y);
                // A trim runs inside this insert and reports what it took; the
                // report travels out to the tray's last-trim line below.
                match store.insert(&capture::to_new_capture(cap)) {
                    Ok(capture_store::InsertOutcome {
                        record,
                        created,
                        trimmed: removed,
                    }) => {
                        trimmed = removed;
                        // Scope the panel to this capture before the raise reads it
                        // (the raise is async; show-before-set raced the placement).
                        ask::set_current_capture(&record, origin);
                        panel::show(&handle);
                        emit_capture(&handle, &record, origin);
                        format!(
                            "Ruoxi — saved {} ({})",
                            record.capture_id,
                            if created { "new" } else { "duplicate" }
                        )
                    }
                    Err(e) => {
                        eprintln!("ruoxi: capture store error: {e}");
                        format!("Ruoxi — capture store error: {e}")
                    }
                }
            }
            Err(capture::CaptureError::Cancelled) => "Ruoxi — capture cancelled".to_string(),
            Err(e) => {
                eprintln!("ruoxi: capture failed: {e}");
                format!("Ruoxi — capture failed: {e}")
            }
        };
        let app = handle.clone();
        let runner = app.clone();
        let _ = runner.run_on_main_thread(move || {
            tray::note_trim(&app, &trimmed);
            // Today grew (or the capture failed and left it where it was): the
            // forget line re-reads the count so its title is the day as it
            // stands, not as it stood at install.
            tray::refresh_forget_line(&app);
            if let Some(tray) = app.tray_by_id("main") {
                let _ = tray.set_tooltip(Some(&message));
            }
        });
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn emit_capture(
    handle: &tauri::AppHandle,
    record: &capture_store::CaptureRecord,
    origin: (f64, f64),
) {
    use tauri::Emitter;
    ask::set_current_capture(record, origin);
    if let Err(e) = handle.emit("panel:capture", ask::capture_event(record)) {
        eprintln!("ruoxi: panel:capture emit failed: {e}");
    }
    // Capture flow is hands-free from here: the mic opens by itself and the
    // trailing-silence rule ends the take (PTT hotkey stays available).
    if let Err(e) = ask::begin_ask_auto(handle) {
        eprintln!("ruoxi: hands-free ask after capture: {e}");
    }
}

/// The capture store the unboxed ask inserts through — the same app-data
/// store `capture_worker` opens. `None` (no data dir, unopenable store)
/// disables the capture and never the ask: the person's question is still
/// sent, unscoped.
#[cfg(target_os = "macos")]
fn unboxed_ask_store(handle: &tauri::AppHandle) -> Option<capture_store::CaptureStore> {
    use tauri::Manager;
    let data_dir = match handle.path().app_data_dir() {
        Ok(dir) => dir,
        Err(e) => {
            eprintln!("ruoxi: unboxed ask capture skipped, no data dir: {e}");
            return None;
        }
    };
    match capture_store::CaptureStore::open(&data_dir) {
        Ok(store) => Some(store),
        Err(e) => {
            eprintln!("ruoxi: unboxed ask capture skipped, store: {e}");
            None
        }
    }
}

#[cfg(target_os = "macos")]
fn run_ptt_transcription(handle: tauri::AppHandle, samples: Vec<f32>) {
    use tauri::Emitter;
    let _ = handle.emit("panel:transcribing", serde_json::json!({}));
    let started = std::time::Instant::now();
    let audio_secs = samples.len() as f64 / voice::TARGET_RATE as f64;
    match voice::transcribe_utterance(&handle, &samples) {
        // The same gate as the ask path: a decode whisper gave up on is a
        // guess, and a guess becomes a search query, a paid completion and
        // something read aloud. The hotkey route is not a lower bar.
        Ok(utterance) if !utterance.text.is_empty() && utterance.gave_up => {
            eprintln!(
                "ruoxi: stt gave up on this take ({}); not sending it as a question",
                utterance.line()
            );
            if let Err(e) = handle.emit("panel:error", serde_json::json!({ "message": ask::GAVE_UP })) {
                eprintln!("ruoxi: panel:error emit failed: {e}");
            }
        }
        Ok(utterance) if utterance.usable() => {
            let transcript = utterance.text;
            eprintln!(
                "ruoxi: stt latency: {}ms for {:.1}s audio",
                started.elapsed().as_millis(),
                audio_secs
            );
            eprintln!("ruoxi: transcript: {transcript}");
            use tauri::Manager;
            let brain = handle.state::<brain::BrainLink>();
            // R3: the settings are read here, inside the non-empty arm and
            // immediately before planning, so a scope saved in Settings applies
            // to this ask and not to a snapshot taken at startup.
            let current = settings::load(&handle);
            // The two capture hotkeys' own calls, chosen by the plan.
            let source = |scope: capture_store::Scope| match scope {
                capture_store::Scope::Fullscreen => {
                    capture::capture_fullscreen(current.fullscreen_display_id)
                }
                // The planner names these two; anything else is the
                // window grab the capture worker would make.
                _ => capture::capture_window(std::process::id()),
            };
            // R4: a store that cannot open removes the capture, never the
            // answer — and never a capture the ask already holds, which needs
            // no store to be named.
            let asked = ask::unboxed_ask(
                &current,
                &transcript,
                &source,
                unboxed_ask_store(&handle).as_ref(),
            );
            if let Some(record) = &asked.capture {
                // `emit_capture` would re-open the mic (`begin_ask_auto`);
                // this ask already has its recording, so only the row.
                if let Err(e) = handle.emit("panel:capture", ask::capture_event(record)) {
                    eprintln!("ruoxi: panel:capture emit failed: {e}");
                }
            }
            let params = asked.params;
            let _ = brain.send("session.ask", params);
            panel::show(&handle);
        }
        Ok(_) => eprintln!("ruoxi: no speech detected"),
        Err(e) => eprintln!("ruoxi: transcription: {e}"),
    }
}

/// R1 (`offer-whisper-large-v3-turbo`): the catalogue carries a fourth
/// speech-to-text row — the largest multilingual one — so an Indonesian or
/// mixed meeting is not transcribed by Small for want of anything better to
/// pick. The row names the published ggml file and its real byte count, and it
/// serves what a Whisper model serves: detection, English, Indonesian.
///
/// It sits at the crate root rather than in `models::tests` because the PRD's
/// gate filters with `-- --exact`, and libtest matches the whole
/// `module::name` path under `--exact`: the bare name only selects a test the
/// crate root owns. The assertion is the requirement; its address is the gate.
#[cfg(test)]
#[test]
fn catalog_carries_the_large_turbo_row() {
    use crate::models::{catalog_entry, ModelFamily, ModelKind};
    let row = catalog_entry("whisper-large-v3-turbo-q5")
        .expect("the large-v3-turbo row is in the catalogue");
    assert_eq!(row.kind, ModelKind::Stt);
    assert_eq!(row.family, ModelFamily::Whisper);
    assert_eq!(row.file, "ggml-large-v3-turbo-q5_0.bin");
    assert_eq!(row.size_bytes, 574_041_195);
    assert_eq!(row.info(false, false).languages, vec!["auto", "en", "id"]);
}

/// R2 (`offer-whisper-large-v3-turbo`): the row adds a 574 MB download to a
/// list whose other rows are 60–190 MB, and on this engine it costs ~102 MB of
/// RAM and ~7 s per 3.2 s clip. A row that does not say that is a trap: the
/// price is discovered after the download, in a slow transcript. The row
/// therefore carries the download size and the resident bytes R5 measured,
/// and an empty `stt.model` still marks nothing as selected — the base model
/// is applied when a recording resolves a file, not by ticking a row.
///
/// Read through the serialized row because that is what the screen receives:
/// a value the JSON does not carry is a value the screen cannot state.
#[cfg(test)]
#[test]
fn large_turbo_row_states_its_cost() {
    use crate::models::{catalog_entry, row_selected};
    let entry = catalog_entry("whisper-large-v3-turbo-q5")
        .expect("the large-v3-turbo row is in the catalogue");
    let json = serde_json::to_value(entry.info(false, row_selected("", entry.id)))
        .expect("a catalog row serialises for the screen");
    assert_eq!(json["size_bytes"], 574_041_195, "the row states its download");
    assert_eq!(
        json["resident_mb"], 101.5,
        "the row states the resident cost R5 measured"
    );
    assert_eq!(
        json["selected"], false,
        "an empty setting marks no row selected"
    );
}

/// R3 (`offer-whisper-large-v3-turbo`): a better row is not a default. With no
/// `stt.model` chosen, a recording still resolves the RFC-0004 §4.2 bring-up
/// model — `whisper-base-q5` — so the catalogue can grow a 574 MB row without
/// the app quietly loading it on a Mac whose person never picked it.
///
/// Every speech file the catalogue names is present in the directory, so the
/// only thing that can choose the base row is the rule and not what happens to
/// be downloaded: a resolution that followed the catalogue's best row would
/// answer with `ggml-large-v3-turbo-q5_0.bin` here.
///
/// At the crate root for the same `-- --exact` reason R1 and R2 are (see
/// `catalog_carries_the_large_turbo_row`).
#[cfg(test)]
#[test]
fn empty_selection_still_resolves_the_base_model() {
    use crate::models::{ModelKind, CATALOG};

    let dir = tempfile::tempdir().expect("a temp models directory");
    for entry in CATALOG.iter().filter(|m| m.kind == ModelKind::Stt) {
        std::fs::write(dir.path().join(entry.file), b"placeholder")
            .expect("a placeholder for every catalogued speech model");
    }

    let resolved = crate::voice::resolve_model_path_in(dir.path(), "")
        .expect("an empty stt.model resolves the base model");

    assert_eq!(
        resolved,
        dir.path().join("ggml-base-q5_1.bin"),
        "an empty setting resolves whisper-base-q5, not the row this PRD adds"
    );
}

/// R4 (`offer-whisper-large-v3-turbo`): a row a person selected is the file a
/// recording runs, and a row they selected but never downloaded refuses before
/// the engine is opened — with the message Settings already shows, not an
/// unknown-model error. The rule itself is `voice::resolve_model_path_in`,
/// which R3 split out of the app handle so it is a unit test; this is the leg
/// the PRD's own row needs proved, because a resolution that quietly fell back
/// to the base model would transcribe with a model nobody chose.
///
/// Only the large row is on disk, so a fallback to `whisper-base-q5` or a
/// lookup of Small's file refuses here instead of passing by accident.
///
/// At the crate root for the same `-- --exact` reason as the three tests above
/// (see `catalog_carries_the_large_turbo_row`).
#[cfg(test)]
#[test]
fn resolve_model_path_finds_the_large_turbo_file() {
    const LARGE: &str = "ggml-large-v3-turbo-q5_0.bin";
    let dir = tempfile::tempdir().expect("a temp models directory");
    let on_disk = dir.path().join(LARGE);
    std::fs::write(&on_disk, b"placeholder").expect("a placeholder for the large row");

    let resolved = crate::voice::resolve_model_path_in(dir.path(), "whisper-large-v3-turbo-q5")
        .expect("the selected large row resolves its own file under the models directory");
    assert_eq!(
        resolved, on_disk,
        "the selected row resolves the file the catalogue names for it"
    );

    std::fs::remove_file(&on_disk).expect("remove the placeholder");
    let refused = crate::voice::resolve_model_path_in(dir.path(), "whisper-large-v3-turbo-q5")
        .expect_err("a selected row with no file on disk refuses");
    assert_eq!(
        refused, "no voice model downloaded — Settings → Voice input",
        "the refusal is the message Settings shows, not an unknown-model error"
    );
}
