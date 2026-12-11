//! Which execution provider the voice engine runs on (PRD `kokoro-one-voice`
//! R3, RFC-0014 §4.2).
//!
//! `tts.backend` has two values — `metal` (ONNX Runtime's CoreML execution
//! provider, the default) and `cpu` (the escape hatch) — and it is resolved
//! **once**, when the engine loads, into the provider the process will
//! actually run on. One line says which one: a setting that names a device the
//! engine did not get is worse than no setting at all, because it makes every
//! later bug report about the wrong thing.

use kokoro_micro::device::CPU_PROVIDER;
use kokoro_micro::Device;

/// The provider a load asks for. Two values and no `auto`: RFC-0014 §4.2
/// rejected a third name for a state the engine already reaches on its own
/// (`fallback_to_cpu`), and there is one GPU provider on this platform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TtsBackend {
    /// ONNX Runtime's CoreML execution provider — the Apple GPU and Neural
    /// Engine, through the vendored `kokoro-micro`.
    Metal,
    /// The CPU path every earlier release shipped, and the escape hatch a
    /// profile takes when the GPU misbehaves on its machine.
    Cpu,
}

impl TtsBackend {
    /// The name the setting, the log line and the benchmark all use, so one
    /// word cannot mean two devices in two places.
    pub fn name(self) -> &'static str {
        match self {
            TtsBackend::Metal => "metal",
            TtsBackend::Cpu => "cpu",
        }
    }

    /// The device the vendored engine is asked for. `metal` asks for the GPU
    /// **by name** (`Device::Gpu`) rather than `Device::Auto`: the request is
    /// a decision, and a provider that will not come up is reported at load
    /// instead of being absorbed by an `auto` that quietly runs on the CPU.
    pub fn device(self) -> Device {
        match self {
            TtsBackend::Metal => Device::Gpu,
            TtsBackend::Cpu => Device::Cpu,
        }
    }
}

/// The default device, and the owner's product decision (RFC-0014 §4.2): the
/// accelerator is already in the binary, so the profile asks for it unless
/// someone says otherwise.
pub const DEFAULT_TTS_BACKEND: TtsBackend = TtsBackend::Metal;

/// ONNX Runtime's fused-attention policy (RFC-0014 §4.4, §5).
///
/// One process-wide switch, read by the CPU `MultiHeadAttention` kernel while a
/// session is built: `off` asks for the unfused graph, `on` asks for the fused
/// one. It is a policy, not a promise — whether the loaded graph carries a
/// fused attention node at all is a property of the model, which
/// [`crate::tts_flash`] counts and the load line reports beside this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashAttn {
    On,
    Off,
}

impl FlashAttn {
    /// The name the setting, the log line and the benchmark all use, so one
    /// word cannot mean two policies in two places.
    pub fn name(self) -> &'static str {
        match self {
            FlashAttn::On => "on",
            FlashAttn::Off => "off",
        }
    }

    /// Whether this policy turns ONNX Runtime's fused attention off, which is
    /// the one thing the environment variable can say.
    pub fn disabled(self) -> bool {
        matches!(self, FlashAttn::Off)
    }
}

/// The default policy, and the owner's product decision (RFC-0014 §4.2): ask
/// for the fused graph unless someone says otherwise. A model without a fused
/// node does not answer the switch — [`crate::tts_flash`] is what says so.
pub const DEFAULT_FLASH_ATTN: FlashAttn = FlashAttn::On;

/// The lever ONNX Runtime's CPU `MultiHeadAttention` kernel reads in its own
/// constructor, so it has to be set before the session that kernel belongs to
/// is created (RFC-0014 §4.4, §6).
pub const ORT_FLASH_ATTENTION_ENV: &str = "ORT_DISABLE_FLASH_ATTENTION";

/// The reason a load landed where it did, in words a person reading the log
/// should not have to work out — the same shape `stt_backend::Decision` uses.
const REASON_REQUESTED_METAL: &str = "requested metal";
const REASON_REQUESTED_CPU: &str = "requested cpu";
const REASON_UNREADABLE: &str = "unrecognised tts.backend, treated as the default";
const REASON_METAL_UNAVAILABLE: &str = "requested metal, but the provider would not load";

/// A backend and the reason it was chosen, travelling together: the engine is
/// handed the pair, so the line it logs cannot name a device it is not on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    /// The device the engine will run on.
    pub backend: TtsBackend,
    /// The fused-attention policy the process is set to when the session is
    /// created.
    pub flash: FlashAttn,
    /// Which input decided it: a fixed sentence with no newline in it, so the
    /// log line stays one line a reader can compare across machines.
    pub reason: &'static str,
}

impl Decision {
    pub fn device(self) -> Device {
        self.backend.device()
    }

    /// The single line the engine logs when it loads (RFC-0014 §5): the
    /// backend the profile asked for, the provider the session actually got,
    /// the fused-attention policy it was built under, and the reason it got
    /// that device. `provider=` is read back from the engine, not repeated from
    /// the request, so the line cannot claim a device the session is not on.
    pub fn line(self, provider: &str) -> String {
        format!(
            "ruoxi: tts backend={} provider={} flash={} reason={}",
            self.backend.name(),
            provider,
            self.flash.name(),
            self.reason
        )
    }

    /// The decision a load actually carried out.
    ///
    /// `metal` is requested by name, so a provider that cannot register comes
    /// back as an error. This is where that error becomes what the product
    /// promises: the engine still speaks, on the CPU, and the line says the
    /// provider would not load. A failed CoreML registration must not cost the
    /// answer its voice.
    pub fn landed(self, failure: Option<String>) -> Decision {
        match failure {
            None => self,
            Some(_) => Decision {
                backend: TtsBackend::Cpu,
                flash: self.flash,
                reason: REASON_METAL_UNAVAILABLE,
            },
        }
    }

    /// Writes what this decision landed on into the profile it came from, so
    /// the file names the device and the policy the live session is on rather
    /// than the ones the settings asked for.
    ///
    /// Both fields travel together because a session is built under both at
    /// once: a `metal` move that falls back to the CPU has to record `cpu` even
    /// when the command only switched the policy, and a policy the session was
    /// rebuilt under has to be recorded even when the command only switched the
    /// device (PR #118 review, findings 1 and 2). Every other field is left as
    /// the caller read it, so a voice or rate saved while the session was
    /// rebuilding is not overwritten by an older copy of the profile.
    pub fn record(self, tts: &mut crate::settings::TtsSettings) {
        tts.backend = self.backend.name().to_string();
        tts.flash_attn = self.flash.name().to_string();
    }
}

/// Runs a device move and answers the decision the profile should record.
///
/// The load path resolves `tts.backend` once and calls [`Decision::landed`]
/// when the provider it asked for by name will not register; moving a live
/// engine has the same failure and needs the same answer, which is why the
/// rule lives here instead of in the command. `move_to` is the engine's own
/// `reload_on_device`, injected so the fallback is provable without a model:
///
/// - the move works → the request is what gets saved;
/// - a `metal` move fails → the CPU is tried, and *its* decision is what gets
///   saved, so the setting cannot name a device the engine is not on;
/// - nothing lands (a `cpu` move failed, or the fallback failed too) → the
///   error comes back and the caller saves nothing, because there is nothing
///   true to write.
///
/// A failed `reload_on_device` leaves the engine without a session — upstream
/// drops the old one before building the new one — so the caller must not
/// treat this as a setting-only failure.
pub fn settle_after_move(
    requested: Decision,
    mut move_to: impl FnMut(Device) -> Result<(), String>,
) -> Result<Decision, String> {
    match move_to(requested.device()) {
        Ok(()) => Ok(requested),
        Err(e) => {
            let fallback = requested.landed(Some(e.clone()));
            if fallback.backend == requested.backend {
                return Err(e);
            }
            match move_to(fallback.device()) {
                Ok(()) => Ok(fallback),
                Err(second) => Err(format!("{e} (CPU fallback also failed: {second})")),
            }
        }
    }
}

/// Runs a flash-attention switch: apply the requested policy, move the live
/// engine, and put the recorded policy back when nothing lands.
///
/// `ORT_DISABLE_FLASH_ATTENTION` is process-global and the profile is not, so
/// an error path that returned after [`apply_flash_policy`] would leave the
/// process on a policy the file does not name — and every later session
/// rebuild, including a device move, would inherit a setting nobody chose. The
/// switch is only half applied when the move fails, so it is undone here
/// instead of being left for the next load to trip over (PR #118 review,
/// finding 5).
pub fn settle_flash_switch(
    requested: Decision,
    recorded: FlashAttn,
    move_to: impl FnMut(Device) -> Result<(), String>,
) -> Result<Decision, String> {
    apply_flash_policy(requested.flash);
    let outcome = settle_after_move(requested, move_to);
    if outcome.is_err() {
        apply_flash_policy(recorded);
    }
    outcome
}

/// The queue the two settings commands take before they rebuild the session.
///
/// `ORT_DISABLE_FLASH_ATTENTION` is process-global and ONNX Runtime reads it
/// while it builds a session, and `reload_on_device` releases the session slot
/// for the whole multi-second load, so two rebuilds running at once would let
/// one session be built under a policy the other applied mid-load, and the
/// second answer from a backend the first had already replaced. Nothing above
/// this serialises them: each `#[tauri::command]` is its own task and the
/// settings page can send two, which is why the queue is here and not in the
/// frontend or the engine (PR #118 review, finding 1).
static REBUILD: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Waits for a rebuild already in flight before the caller starts its own.
///
/// The guard is the whole contract: hold it from before the profile is read
/// until after what the move landed on is saved, so a queued switch resolves
/// and records against the profile the rebuild before it left behind.
pub async fn rebuild_gate() -> tokio::sync::MutexGuard<'static, ()> {
    REBUILD.lock().await
}

/// Resolves the `tts.backend` setting to the device the engine is asked for and
/// `tts.flash_attn` to the fused-attention policy it is built under.
///
/// - `metal` asks for the CoreML provider (the default).
/// - `cpu` is the escape hatch, and is honourable whatever the build has.
/// - anything else — an empty string from an older profile, a typo, a value a
///   newer build wrote — reads as [`DEFAULT_TTS_BACKEND`]. `settings::normalize`
///   rewrites it on the next load, so a typo cannot pin a device, and the
///   `reason=` half of the line names the substitution instead of hiding it.
pub fn resolve(backend: &str, flash: &str) -> Decision {
    let (backend, reason) = match backend {
        "metal" => (TtsBackend::Metal, REASON_REQUESTED_METAL),
        "cpu" => (TtsBackend::Cpu, REASON_REQUESTED_CPU),
        _ => (DEFAULT_TTS_BACKEND, REASON_UNREADABLE),
    };
    Decision {
        backend,
        flash: resolve_flash_attn(flash),
        reason,
    }
}

/// Resolves `tts.flash_attn` to the policy the session is built under.
///
/// `off` asks ONNX Runtime for the unfused graph; `on` (the default) leaves the
/// variable alone, which is the state every profile ran in before the key
/// existed. An unreadable value reads as the default, the way an unreadable
/// `tts.backend` does.
pub fn resolve_flash_attn(requested: &str) -> FlashAttn {
    match requested {
        "off" => FlashAttn::Off,
        "on" => FlashAttn::On,
        _ => DEFAULT_FLASH_ATTN,
    }
}

/// Sets ONNX Runtime's fused-attention policy where the session reads it: the
/// process environment, before the session is created. `on` removes the
/// variable rather than writing `"0"`, because an unset variable is the state
/// the engine already treats as `on` and the one a person inheriting the app's
/// environment can see.
///
/// Process-global by ONNX Runtime's own design (RFC-0014 §6), which is why this
/// is called under the engine lock and there is one engine, and the three places
/// that build or rebuild a session are serialised by [`rebuild_gate`]: the first
/// load ([`crate::tts::kokoro_engine`], which takes the queue before it reads the
/// profile) and the two commands that switch the device or the policy.
///
/// `std::env::set_var`/`remove_var` are safe in this crate's edition (2021) and
/// become `unsafe` in edition 2024, where a concurrent reader of the environment
/// is a data race the compiler can no longer ignore. There is one writer at a
/// time — the load path, which runs once per process, and the two commands that
/// rebuild the session, all three of them through [`rebuild_gate`] — but the
/// marker is here so the edition bump is a decision about this function rather
/// than a surprise in a dependency upgrade (PR #118 review, findings 1 and 7).
pub fn apply_flash_policy(flash: FlashAttn) {
    if flash.disabled() {
        std::env::set_var(ORT_FLASH_ATTENTION_ENV, "1");
    } else {
        std::env::remove_var(ORT_FLASH_ATTENTION_ENV);
    }
}

/// What to say when the engine moved off the GPU during synthesis.
///
/// The vendored engine already rebuilds the session on the CPU and re-speaks
/// the sentence that failed (`synthesize_with_options` → `fallback_to_cpu`),
/// so the answer is not lost; what would be lost is the fact that it happened,
/// and the next bug report would have no cause in it. Returns `None` when
/// nothing moved, so a caller can log this once per transition, not per
/// sentence.
pub fn demotion_line(was: &str, now: &str) -> Option<String> {
    if was == now || now != CPU_PROVIDER {
        return None;
    }
    Some(format!(
        "ruoxi: tts fell back to the cpu (was {was}); the sentence is re-spoken there"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The two tests below mutate the same process-global variable, and Rust
    /// runs tests in parallel threads inside one process: without this lock one
    /// test's `on` can erase the other's `off` mid-assertion (PR #118 review,
    /// finding 7).
    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn env_lock() -> std::sync::MutexGuard<'static, ()> {
        ENV_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[test]
    fn the_setting_resolves_to_the_device_it_names() {
        let metal = resolve("metal", "on");
        assert_eq!(metal.backend, TtsBackend::Metal);
        assert_eq!(metal.reason, "requested metal");
        assert_eq!(
            metal.device(),
            kokoro_micro::Device::Gpu,
            "`metal` asks for the graph on the CoreML execution provider, not for whatever `auto` picks"
        );

        let cpu = resolve("cpu", "on");
        assert_eq!(cpu.backend, TtsBackend::Cpu);
        assert_eq!(cpu.device(), kokoro_micro::Device::Cpu);

        assert_eq!(
            resolve("gpu", "on").backend,
            DEFAULT_TTS_BACKEND,
            "an unreadable value never reaches the engine as a third mode"
        );
        assert_eq!(resolve("", "").backend, DEFAULT_TTS_BACKEND);
        assert_eq!(DEFAULT_TTS_BACKEND, TtsBackend::Metal);
    }

    #[test]
    fn the_load_line_names_the_backend_and_the_provider_it_got() {
        let line = resolve("metal", "on").line("CoreMLExecutionProvider");
        assert_eq!(
            line,
            "ruoxi: tts backend=metal provider=CoreMLExecutionProvider flash=on \
             reason=requested metal"
        );
        let line = resolve("cpu", "off").line("CPU");
        assert_eq!(
            line,
            "ruoxi: tts backend=cpu provider=CPU flash=off reason=requested cpu"
        );
    }

    /// R4: the policy is resolved once, from two names, and a profile that says
    /// neither — an older file, a typo, a value a newer build wrote — runs the
    /// default policy instead of a third state.
    #[test]
    fn the_flash_setting_resolves_to_the_policy_it_names() {
        assert_eq!(resolve_flash_attn("off"), FlashAttn::Off);
        assert_eq!(resolve_flash_attn("on"), FlashAttn::On);
        assert_eq!(resolve_flash_attn(""), DEFAULT_FLASH_ATTN);
        assert_eq!(resolve_flash_attn("yes"), DEFAULT_FLASH_ATTN);
        assert_eq!(
            DEFAULT_FLASH_ATTN,
            FlashAttn::On,
            "RFC-0014 §4.2 asks for the fused graph unless someone says otherwise"
        );
        assert!(
            resolve("metal", "off").flash.disabled(),
            "the policy travels with the device in one decision"
        );
    }

    /// R4: `off` is the variable ONNX Runtime's CPU `MultiHeadAttention` kernel
    /// reads while it builds a session, and `on` is the state a profile that
    /// never heard of the key already runs in — not a second value written into
    /// the same variable.
    #[test]
    fn the_policy_is_the_variable_onnxruntime_reads_before_a_session() {
        let _guard = env_lock();
        apply_flash_policy(FlashAttn::Off);
        assert_eq!(
            std::env::var(ORT_FLASH_ATTENTION_ENV).as_deref(),
            Ok("1"),
            "`off` has to reach ONNX Runtime through the variable, not through a session option"
        );
        apply_flash_policy(FlashAttn::On);
        assert!(
            std::env::var(ORT_FLASH_ATTENTION_ENV).is_err(),
            "`on` leaves the variable unset, the state every earlier profile ran in"
        );
    }

    #[test]
    fn a_metal_load_that_fails_falls_back_to_the_cpu_and_says_so() {
        let landed = resolve("metal", "on").landed(Some(
            "register CoreMLExecutionProvider: no such provider".to_string(),
        ));
        assert_eq!(landed.backend, TtsBackend::Cpu);
        assert_eq!(
            landed.reason,
            "requested metal, but the provider would not load"
        );
        assert_eq!(landed.device(), kokoro_micro::Device::Cpu);
        assert_eq!(
            landed.line("CPU"),
            "ruoxi: tts backend=cpu provider=CPU flash=on \
             reason=requested metal, but the provider would not load"
        );
    }

    /// The half of R3 that lives in the vendored crate: the engine names
    /// CoreML and accepts `metal` for it, so `Device::Gpu` can mean the
    /// accelerator this platform has instead of a CUDA provider that is not
    /// compiled in.
    #[test]
    fn the_vendored_engine_names_coreml_and_accepts_metal() {
        assert_eq!(
            kokoro_micro::Device::parse("metal").unwrap(),
            kokoro_micro::Device::Gpu
        );
        assert!(
            kokoro_micro::device::compiled_gpu_providers().contains(&"CoreMLExecutionProvider"),
            "the `metal` feature must register CoreML, or `Device::Gpu` fails on macOS"
        );
    }

    /// The crate is redistributed inside this app, so Apache-2.0 §4(b) wants
    /// the file we edited to say that it was edited. `src/device.rs` is the only
    /// source file that differs from 1.3.0 — `src/lib.rs` is byte-identical —
    /// and a vendor bump that reverts the delta without the notice is caught
    /// here rather than at a licence review or an App Store submission.
    #[test]
    fn the_changed_vendor_file_carries_the_changed_file_notice() {
        let source = include_str!("../vendor/kokoro-micro/src/device.rs");
        assert!(
            source.contains("## Vendored modification"),
            "vendor/kokoro-micro/src/device.rs is modified from the published 1.3.0 and has to \
             say so: Apache-2.0 §4(b) requires a prominent notice in every changed file"
        );
    }

    /// R3, moving a live engine from Settings: the profile records the device
    /// the move actually landed on, not the one it asked for — a `metal` move
    /// that fails must not leave the setting claiming a device the engine is
    /// not on.
    #[test]
    fn a_metal_move_that_fails_lands_on_the_cpu_and_is_what_gets_saved() {
        let mut asked = Vec::new();
        let landed = settle_after_move(resolve("metal", "on"), |device| {
            asked.push(device);
            if device == kokoro_micro::Device::Gpu {
                return Err("register CoreMLExecutionProvider: no such provider".to_string());
            }
            Ok(())
        })
        .expect("the CPU still answers when the GPU does not");
        assert_eq!(
            asked,
            vec![kokoro_micro::Device::Gpu, kokoro_micro::Device::Cpu],
            "the request was tried, and the fallback after it"
        );
        assert_eq!(
            landed.backend, TtsBackend::Cpu,
            "what gets saved is the device the engine landed on"
        );
        assert_eq!(
            landed.reason,
            "requested metal, but the provider would not load"
        );
    }

    #[test]
    fn a_move_that_nowhere_lands_answers_the_error_and_nothing_is_saved() {
        let mut asked = Vec::new();
        let both_failed = settle_after_move(resolve("metal", "on"), |device| {
            asked.push(device);
            Err(format!("cannot move to {device:?}"))
        });
        let message = both_failed.expect_err("with no session the move has not happened");
        assert!(
            message.contains("cannot move to Gpu") && message.contains("CPU fallback also failed"),
            "the error names both attempts, so the log explains the silence: {message}"
        );
        assert_eq!(asked.len(), 2, "both attempts were made");

        let mut asked = Vec::new();
        let cpu_failed = settle_after_move(resolve("cpu", "on"), |device| {
            asked.push(device);
            Err("cpu session would not build".to_string())
        });
        assert!(cpu_failed.is_err());
        assert_eq!(
            asked,
            vec![kokoro_micro::Device::Cpu],
            "there is nothing below the CPU to fall back to"
        );
    }

    #[test]
    fn a_move_that_works_saves_the_backend_that_was_asked_for() {
        let landed = settle_after_move(resolve("metal", "on"), |_| Ok(())).expect("metal answered");
        assert_eq!(landed, resolve("metal", "on"));
    }

    /// R4, from Settings: a switch that moved the engine records what the
    /// session is actually on — both halves of the decision — and leaves the
    /// rest of the profile alone. A `metal` profile whose rebuild fell back to
    /// the CPU must save `cpu`, not keep the `metal` it asked for.
    #[test]
    fn what_a_move_landed_on_is_what_the_profile_records() {
        let mut profile = crate::settings::Settings::default();
        profile.tts.voice = "af_heart".to_string();
        profile.tts.rate = 1.25;
        profile.tts.backend = "metal".to_string();
        profile.tts.flash_attn = "on".to_string();

        let landed = resolve("metal", "off").landed(Some(
            "register CoreMLExecutionProvider: no such provider".to_string(),
        ));
        landed.record(&mut profile.tts);

        assert_eq!(
            profile.tts.backend, "cpu",
            "a rebuild that fell back records the device it is on, even when the command only \
             switched the policy"
        );
        assert_eq!(
            profile.tts.flash_attn, "off",
            "the policy the session was built under is recorded, not the one the file asked for"
        );
        assert_eq!(
            profile.tts.voice, "af_heart",
            "an unrelated field is untouched"
        );
        assert_eq!(profile.tts.rate, 1.25, "an unrelated field is untouched");
    }

    /// R4, the success path: a switch that lands leaves the process on the
    /// policy it applied — the restore above is an error path only, and the move
    /// is asked for the device the profile names (PR #118 review, finding 3).
    #[test]
    fn a_flash_switch_that_lands_keeps_the_policy_it_applied() {
        let _guard = env_lock();
        apply_flash_policy(FlashAttn::On);

        let mut asked = Vec::new();
        let landed = settle_flash_switch(resolve("cpu", "off"), FlashAttn::On, |device| {
            asked.push(device);
            Ok(())
        })
        .expect("the cpu accepts the rebuild");

        assert_eq!(
            landed.flash,
            FlashAttn::Off,
            "what gets recorded is the switch that was applied"
        );
        assert_eq!(
            asked,
            vec![kokoro_micro::Device::Cpu],
            "the move is asked once, for the device the switching profile names"
        );
        assert_eq!(
            std::env::var(ORT_FLASH_ATTENTION_ENV).as_deref(),
            Ok("1"),
            "a landed switch keeps the policy it applied, so the session it just built and the \
             next one are built the same way"
        );
        apply_flash_policy(FlashAttn::On);
    }

    /// Two commands that rebuild the same session under the same process-global
    /// policy cannot overlap: without the queue the second one builds a session
    /// while the first is still loading (PR #118 review, finding 1).
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_two_rebuilds_are_serialised() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let in_flight = std::sync::Arc::new(AtomicUsize::new(0));
        let peak = std::sync::Arc::new(AtomicUsize::new(0));
        let mut tasks = Vec::new();
        for _ in 0..2 {
            let in_flight = in_flight.clone();
            let peak = peak.clone();
            tasks.push(tokio::spawn(async move {
                let _rebuilding = rebuild_gate().await;
                let now = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                // The rebuild a real command runs here is a multi-second load.
                tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                in_flight.fetch_sub(1, Ordering::SeqCst);
            }));
        }
        for task in tasks {
            task.await.expect("a rebuild task");
        }
        assert_eq!(
            peak.load(Ordering::SeqCst),
            1,
            "a rebuild started while another was still building a session"
        );
    }

    /// R4, the failure path: when no device accepts the rebuild, the process is
    /// left on the policy the profile still records instead of the one nobody
    /// managed to apply.
    #[test]
    fn a_flash_switch_that_lands_nowhere_puts_the_recorded_policy_back() {
        let _guard = env_lock();
        apply_flash_policy(FlashAttn::On);

        let outcome = settle_flash_switch(resolve("cpu", "off"), FlashAttn::On, |_| {
            Err("cpu session would not build".to_string())
        });

        assert!(
            outcome.is_err(),
            "with no session the switch has not happened"
        );
        assert!(
            std::env::var(ORT_FLASH_ATTENTION_ENV).is_err(),
            "the variable is back to the unset state the profile records, so no later rebuild \
             inherits a policy nobody chose"
        );
    }

    #[test]
    fn a_mid_inference_demotion_is_reported_once() {
        assert_eq!(
            demotion_line("CoreMLExecutionProvider", "CPU"),
            Some(
                "ruoxi: tts fell back to the cpu (was CoreMLExecutionProvider); the sentence is re-spoken there"
                    .to_string()
            )
        );
        assert_eq!(demotion_line("CPU", "CPU"), None);
        assert_eq!(
            demotion_line("CPU", "CoreMLExecutionProvider"),
            None,
            "a promotion is not a demotion and has nothing to report"
        );
    }
}
