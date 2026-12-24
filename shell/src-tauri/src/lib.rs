//! Ruoxi desktop companion shell — M0 scaffold (W1).
//!
//! - Tray-resident; the frameless result panel window (W4) stays hidden until shown.
//! - Accessory activation policy on macOS (no Dock icon) — AC-01.
//! - Single instance lock.
//! - Settings persisted as JSON in the app data dir.
//! - Brain sidecar supervised per RFC-0002 §4.7 (W5 counterpart).

pub mod annotations;
pub mod ask;
pub mod brain;
pub mod capture;
pub mod capture_gate;
pub mod capture_note;
pub mod capture_store;
pub mod capture_text;
pub mod memory;
pub mod displays;
pub mod hotkeys;
pub mod insert;
pub mod live_context;
pub mod llm;
pub mod login_item;
pub mod meeting;
pub mod meeting_capture;
pub mod meeting_note;
pub mod meeting_notice;
pub mod meeting_recorder;
pub mod meeting_session;
pub mod meeting_audio;
pub mod mcp;
mod mixer;
mod system_audio;
pub mod models;
pub mod overlay;
pub mod reflect;
pub mod search;
pub mod panel;
pub mod permissions;
pub mod settings;
pub mod stt_backend;
pub mod stt_bench;
pub mod stt_language;
pub mod supervisor;
pub mod timeline;
pub mod tts;
pub mod tts_backend;
pub mod tts_flash;
pub mod tts_voice;
pub mod voice;
pub mod watcher;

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
    // RFC-0016: the restart counter and the panel's revive signal, one per
    // process — the command and the pump must see the same one.
    let revive = std::sync::Arc::new(supervisor::Revive::new());

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _args, _cwd| {
            // M0: there is no window to focus; a second launch is a no-op.
        }))
        .manage(brain)
        .manage(revive.clone())
        .manage(overlay::OverlayState::new());
    #[cfg(target_os = "macos")]
    let builder = builder
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(capture_shortcut_plugin(intent_tx));
    builder
        .invoke_handler(tauri::generate_handler![
            settings::get_settings,
            watcher::open_guide_link,
            settings::set_settings,
            settings::set_vault_path,
            settings::stt_save_language,
            settings::show_settings,
            settings::show_onboarding,
            settings::hide_onboarding,
            settings::resize_onboarding,
            hotkeys::validate_hotkey,
            hotkeys::validate_dismiss_hotkey,
            hotkeys::validate_capture_hotkey_command,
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
            brain::research_start,
            brain::session_abort,
            supervisor::brain_restart,
            models::stt_catalog,
            models::stt_download,
            models::download_cancel,
            models::stt_select,
            models::stt_delete,
            tts::tts_save_backend,
            tts::tts_save_flash_attn,
            tts::tts_save_voice,
            tts::tts_save_language,
            tts::tts_default_voice,
            tts::tts_flash,
            annotations::show_annotation_layer,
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
            search::search_save_key,
            search::search_clear_key,
            search::search_key_set,
            llm::llm_clear_api_key,
            llm::llm_test,
            permissions::permissions_status,
            permissions::permissions_request,
            permissions::open_privacy_pane,
            capture_note::capture_note_state,
            capture_store::capture_store_stats,
            capture_store::capture_delete_all,
            capture_store::capture_delete,
            capture_store::capture_set_pinned,
            timeline::show_timeline,
            timeline::timeline_list,
            timeline::capture_thumbnail,
            timeline::capture_original,
            timeline::capture_reveal,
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
            // Keep the forget line on today's count across midnight: the
            // tray runs for weeks, and yesterday's number is a lie about the
            // day a click would remove.
            tray::spawn_day_rollover_refresh(app.handle().clone());
            // R1–R4 of `docs/prd/live-companion.md`: the pump that fills the
            // live buffer and keeps the tray row truthful, for the life of the
            // process. Off until the person turns the switch on in Settings.
            live_context::spawn(app.handle().clone());
            // RFC-0021 R3: existing captures get screen text once in the
            // background, never blocking launch and never resurrecting a
            // capture deleted while extraction ran.
            {
                let backfill_handle = app.handle().clone();
                std::thread::spawn(move || {
                    use tauri::Manager;
                    let Ok(data_dir) = backfill_handle.path().app_data_dir() else {
                        return;
                    };
                    let Ok(store) = capture_store::CaptureStore::open(&data_dir) else {
                        return;
                    };
                    let _ = capture_text::backfill_missing(&store, &|bytes| {
                        capture_text::extract_text(bytes)
                    });
                });
            }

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
                                            if let Some(dir) = voice::corpus_dir() {
                                                match voice::write_corpus_wav(&dir, &samples) {
                                                    Ok(path) => {
                                                        eprintln!(
                                                            "ruoxi: corpus wrote {}",
                                                            path.display()
                                                        );
                                                    }
                                                    Err(e) => eprintln!(
                                                        "ruoxi: corpus write failed: {e}"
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
                        match app.global_shortcut().on_shortcut(shortcut, |app, s, event| {
                                if event.state == ShortcutState::Pressed {
                                    // `on_shortcut` is registered for the one
                                    // configured dismiss shortcut (default ⌥⇧D)
                                    // and no other key, so this callback has no
                                    // second binding to tell `s` apart from.
                                    if let Some(state) =
                                        crate::meeting_capture::dismiss_shortcut_notified(
                                            app,
                                            crate::capture_store::now_ms(),
                                            |record| crate::meeting_capture::file_note(app, record),
                                        )
                                    {
                                        eprintln!("ruoxi: hotkey {s} -> stop meeting");
                                        crate::meeting_notice::settle(
                                            app,
                                            &crate::meeting_notice::MeetingNotice::Idle,
                                            &state.indicator,
                                        );
                                        crate::tray::refresh_meeting_line(app);
                                    } else {
                                        eprintln!(
                                            "ruoxi: hotkey {s} -> dismiss panel and clear annotations"
                                        );
                                        panel::hide(app);
                                        if let Err(e) = annotations::clear_layer(app) {
                                            eprintln!("ruoxi: clear annotations: {e}");
                                        }
                                    }
                                }
                            })
                        {
                            Ok(()) => crate::hotkeys::set_active_dismiss_hotkey(&dismiss),
                            Err(e) => {
                                eprintln!("ruoxi: dismiss hotkey {dismiss:?} register failed: {e}")
                            }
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
            let revive = revive.clone();
            tauri::async_runtime::spawn(async move {
                supervisor::run(handle, brain, revive).await;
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
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
    tauri::plugin::Builder::new("ruoxi-capture-shortcuts")
        .setup(move |app, _api| {
            // Startup registers the saved chords, not the shipped defaults, so
            // a rebind applies on the next start. Each slot registers on its
            // own so one refused key does not abort the other two.
            let configured =
                hotkeys::configured_capture_accelerators(&settings::load(app));
            let refused = hotkeys::register_capture_accelerators(&configured, |accel| {
                let shortcut = accel
                    .parse::<Shortcut>()
                    .map_err(|e| format!("invalid shortcut: {e}"))?;
                let intents = intents.clone();
                let configured = configured.clone();
                app.global_shortcut()
                    .on_shortcut(shortcut, move |_app, s, event| {
                        if event.state != ShortcutState::Pressed {
                            return;
                        }
                        if let Some(intent) = hotkeys::intent_for_configured_accelerator(
                            &s.to_string(),
                            &configured,
                        ) {
                            eprintln!("ruoxi: hotkey {s} -> {intent:?}");
                            let _ = intents.send(intent);
                        }
                    })
                    .map_err(|e| e.to_string())
            });
            if !refused.is_empty() {
                let chords: Vec<&str> = refused.iter().map(|(accel, _)| accel.as_str()).collect();
                eprintln!(
                    "ruoxi: {} capture hotkey(s) refused: {}",
                    refused.len(),
                    chords.join(", ")
                );
            }
            Ok(())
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
        // The switch, the settings and the store's policy are read per intent,
        // not once at start: a capture paused or a cap tightened a second ago
        // has to bound this gesture, not the next launch.
        let current = settings::load(&handle);

        // RFC-0017 R2: the worker's body is `capture_gate::handle_intent`, and
        // these are the three doors it may open. A refused gesture reaches
        // neither the bitmap nor the panel — the note is the only thing it
        // raises.
        let take_handle = handle.clone();
        let take = |admitted: &capture::Admitted, intent: hotkeys::CaptureIntent| {
            match intent {
                hotkeys::CaptureIntent::Fullscreen => capture_gate::Taken::from_result(
                    capture::capture_fullscreen(admitted, current.fullscreen_display_id),
                ),
                hotkeys::CaptureIntent::Window => capture_gate::Taken::from_result(
                    capture::capture_window(admitted, std::process::id()),
                ),
                hotkeys::CaptureIntent::Region => {
                    match overlay::start(&take_handle, admitted) {
                        Ok(()) => capture_gate::Taken::OverlayOpened,
                        Err(e) => {
                            eprintln!("ruoxi: overlay start failed, using system picker: {e}");
                            capture_gate::Taken::from_result(
                                capture::capture_region_interactive(admitted),
                            )
                        }
                    }
                }
            }
        };
        let publish_handle = handle.clone();
        let publish = |record: &capture_store::CaptureRecord, origin: (f64, f64)| {
            // Scope the panel to this capture before the raise reads it (the
            // raise is async; show-before-set raced the placement).
            ask::set_current_capture(record, origin);
            panel::show(&publish_handle);
            emit_capture(&publish_handle, record, origin);
        };
        let note_handle = handle.clone();
        let note = |refusal: capture::CaptureRefusal| {
            capture_note::show(&note_handle, refusal);
        };
        let seams = capture_gate::Seams {
            take: &take,
            publish: &publish,
            note: &note,
        };

        let outcome = capture_gate::handle_intent(&store, &current, intent, &seams);
        let mut trimmed = capture_store::Trimmed::default();
        let message = match outcome {
            capture_gate::GestureOutcome::Stored {
                record,
                created,
                trimmed: removed,
                ..
            } => {
                trimmed = removed;
                format!(
                    "Ruoxi — saved {} ({})",
                    record.capture_id,
                    if created { "new" } else { "duplicate" }
                )
            }
            // The region drag's own window is on screen; its commit owns the
            // rest of that gesture.
            capture_gate::GestureOutcome::OverlayOpened => continue,
            // The note already said why, in the switch's words. The tray line
            // is left as it was: a paused gesture costs the person nothing.
            capture_gate::GestureOutcome::Refused(_) => continue,
            capture_gate::GestureOutcome::Cancelled => "Ruoxi — capture cancelled".to_string(),
            capture_gate::GestureOutcome::Failed(e) => {
                eprintln!("ruoxi: {e}");
                format!("Ruoxi — {e}")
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
///
/// No `#[cfg(target_os = "macos")]`, though it carried one until
/// [`unboxed_ask_for`] moved beside it: `ask::finish_ask` is compiled on every
/// platform and reaches it through that function, and `capture` already falls
/// back to its own non-macOS stubs for the grabs.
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

/// The `session.ask` a voiced utterance sends, from settings read now — the one
/// entry point both PTT routes use (the tray recording with the panel hidden,
/// and the in-panel recording while the mini panel sits on screen).
///
/// R3: the settings are loaded here, immediately before planning, so a scope
/// saved in Settings applies to this ask and not to a snapshot taken at
/// startup. R2: the planned capture goes through the same `capture_window` /
/// `capture_fullscreen` pair the capture hotkeys call, into the same store the
/// capture worker uses, and its row is what `panel:capture` carries. R4: a
/// store that cannot open removes the capture, never the answer — and a
/// capture the ask already holds is never retaken, because it needs no store
/// to be named. R5: a refused grab returns no capture and the ask is still
/// sent, unscoped.
///
/// Having one function is the fix for the panel route skipping all of the
/// above: it built its payload straight from `ask_params` and answered blind.
///
/// It is deliberately not macOS-gated: its panel-visible caller,
/// `ask::finish_ask`, is compiled on every platform, so a `cfg` here would
/// break the other three builds at link time rather than at the grab.
fn unboxed_ask_for(handle: &tauri::AppHandle, transcript: &str) -> ask::UnboxedAsk {
    use tauri::Emitter;
    let current = settings::load(handle);
    // RFC-0017: the switch gates the picture, not the question. The gate is
    // read at the ask's own gesture, not at app start; `unboxed_ask` refuses
    // the capture before this source is ever called.
    let store = match capture::admit(&current) {
        Ok(_) => unboxed_ask_store(handle),
        Err(_) => None,
    };
    // The two capture hotkeys' own calls, chosen by the plan.
    let source = |scope: capture_store::Scope| {
        let admitted =
            capture::admit(&current).map_err(capture::CaptureError::from)?;
        match scope {
            capture_store::Scope::Fullscreen => {
                capture::capture_fullscreen(&admitted, current.fullscreen_display_id)
            }
            // The planner names these two; anything else is the window grab the
            // capture worker would make.
            _ => capture::capture_window(&admitted, std::process::id()),
        }
    };
    let asked = ask::voiced_ask(&current, transcript, &source, store.as_ref());
    if let Some(refusal) = asked.skipped {
        eprintln!("ruoxi: unboxed ask capture skipped — {}", refusal.words());
        if let Err(e) = handle.emit(
            "panel:capture_skipped",
            serde_json::json!({ "reason": refusal.words() }),
        ) {
            eprintln!("ruoxi: panel:capture_skipped emit failed: {e}");
        }
    } else if let Some(record) = &asked.capture {
        // `emit_capture` would re-open the mic (`begin_ask_auto`); this ask
        // already has its recording, so only the row.
        if let Err(e) = handle.emit("panel:capture", ask::capture_event(record)) {
            eprintln!("ruoxi: panel:capture emit failed: {e}");
        }
    } else if ask::panel_capture_cleared(&asked) {
        // A refused retake dropped the old capture; tell the panel so the stale
        // context row and citation do not stay on an answer that had no image.
        if let Err(e) = handle.emit("panel:capture_cleared", serde_json::json!({})) {
            eprintln!("ruoxi: panel:capture_cleared emit failed: {e}");
        }
    }
    asked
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
            let asked = unboxed_ask_for(&handle, &transcript);
            if let Err(e) = brain.send("session.ask", asked.params) {
                /* R4 of `bring-the-brain-back`: the panel must hear the link's
                   own refusal and leave its transcribing state instead of
                   being dropped in silence. */
                eprintln!("ruoxi: ask send failed: {e}");
                let (event, payload) = ask::refused_ask_event(&e);
                if let Err(emit_err) = handle.emit(event, payload) {
                    eprintln!("ruoxi: {event} emit failed: {emit_err}");
                }
            }
            panel::show(&handle);
        }
        Ok(_) => eprintln!("ruoxi: no speech detected"),
        Err(e) => eprintln!("ruoxi: transcription: {e}"),
    }
}
