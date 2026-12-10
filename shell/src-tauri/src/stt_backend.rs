//! Which ggml backend the speech engine runs on (PRD `gpu-speech-backend` R3,
//! RFC-0012 §4.2).
//!
//! The build decides whether a GPU path exists; this module decides whether it
//! is used. `stt_backend` is a setting with three values — `auto` (default),
//! `metal`, `blas` — resolved once when the engine initialises into the one
//! backend the process will run, from three inputs: what the build compiled
//! in, the verdict recorded in this repository, and Low Power Mode.

/// A concrete ggml backend. The engine is handed one of these, never a
/// preference, so what runs and what a reader believes is running agree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SttBackend {
    /// ggml-metal: the GPU path, only present in a `--features metal` build.
    Metal,
    /// The CPU path through BLAS: what the app has always shipped.
    Blas,
}

impl SttBackend {
    /// The name a report or a log line uses for this backend — the same
    /// spelling the setting accepts, so `backend=blas` in a benchmark and
    /// `stt_backend = "blas"` in a profile name one thing.
    pub fn name(self) -> &'static str {
        match self {
            SttBackend::Metal => "metal",
            SttBackend::Blas => "blas",
        }
    }
}

/// The decision recorded from the measurement (PRD R5). Until a measurement
/// exists, `auto` has nothing to prefer and stays on the CPU path: the cheap
/// backend is the one that already works, and turning Metal on without a
/// number would ship a belief.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Metal measured faster and transcript-identical on the reference machine.
    MetalFaster,
    /// CPU measured faster, or Metal was noisier or not transcript-identical.
    CpuFaster,
    /// Nothing has been measured yet, so `auto` may not choose Metal.
    Unmeasured,
}

/// Everything `auto` is allowed to consider. Passed in, never read from the
/// environment, so the decision is the same in a test and in the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendInputs {
    /// `cfg!(feature = "metal")`: whether a GPU path exists in this build.
    pub metal_compiled: bool,
    /// The verdict recorded from the measurement (PRD R5/R6).
    pub verdict: Verdict,
    /// macOS Low Power Mode: the GPU path is the first thing the OS throttles.
    pub low_power: bool,
}

/// Resolves the `stt_backend` setting to the backend the engine will run on.
///
/// - `metal` forces the GPU path, and is only honourable when it is compiled
///   in; a build without it falls back rather than failing a recording.
/// - `blas` forces the CPU path: the escape hatch.
/// - `auto` chooses Metal only when the build has it **and** the recorded
///   verdict says it is faster **and** the Mac is not in Low Power Mode.
///   Otherwise it chooses BLAS.
///
/// An unrecognised value is treated as `auto`: a settings file written by a
/// newer build must not crash a recording, and the app's own `normalize`
/// rewrites it to the default on the next load.
pub fn resolve(requested: &str, inputs: BackendInputs) -> SttBackend {
    match requested {
        "metal" if inputs.metal_compiled => SttBackend::Metal,
        "metal" => SttBackend::Blas,
        "blas" => SttBackend::Blas,
        _ => {
            if !inputs.metal_compiled {
                return SttBackend::Blas;
            }
            match inputs.verdict {
                Verdict::MetalFaster if !inputs.low_power => SttBackend::Metal,
                Verdict::MetalFaster | Verdict::CpuFaster | Verdict::Unmeasured => SttBackend::Blas,
            }
        }
    }
}

/// The verdict this repository has recorded from the measurement.
///
/// R3 resolves against the verdict as an input; the constant that feeds it is
/// the one line PRD R6 makes the engine read, so flipping `auto` between the
/// two backends is a source edit and not a new build shape.
pub fn recorded_verdict() -> Verdict {
    Verdict::Unmeasured
}

/// Whether this Mac is in Low Power Mode. The GPU path is the first thing the
/// OS throttles there, so `auto` declines it — the feature is a battery story
/// on an hour-long meeting as much as a latency story.
#[cfg(target_os = "macos")]
pub fn low_power_mode() -> bool {
    use objc2_foundation::NSProcessInfo;
    NSProcessInfo::processInfo().isLowPowerModeEnabled()
}

/// Not a Mac: the backend this PRD decides does not exist here, and the
/// setting resolves to BLAS through `metal_compiled` being false anyway.
#[cfg(not(target_os = "macos"))]
pub fn low_power_mode() -> bool {
    false
}

/// `resolve` against this process: what the build compiled, the verdict the
/// repository recorded, and this Mac's power state. Called once per engine
/// load, so an engine is never half on one backend.
pub fn resolve_for_engine(requested: &str) -> SttBackend {
    resolve(
        requested,
        BackendInputs {
            metal_compiled: cfg!(feature = "metal"),
            verdict: recorded_verdict(),
            low_power: low_power_mode(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(metal_compiled: bool, verdict: Verdict, low_power: bool) -> BackendInputs {
        BackendInputs {
            metal_compiled,
            verdict,
            low_power,
        }
    }

    /// R3: a build without the GPU path cannot run on it. `auto` says so by
    /// resolving to BLAS — and it must do that whatever the verdict says,
    /// because a verdict about Metal is not a build of Metal.
    #[test]
    fn stt_backend_auto_falls_back_when_metal_is_not_compiled() {
        assert_eq!(
            resolve(
                "auto",
                inputs(false, Verdict::MetalFaster, false)
            ),
            SttBackend::Blas,
            "auto must not choose a backend this build did not compile in"
        );
    }

    /// The escape hatch: `blas` is BLAS in every build.
    #[test]
    fn stt_backend_blas_never_uses_the_gpu() {
        assert_eq!(
            resolve("blas", inputs(true, Verdict::MetalFaster, false)),
            SttBackend::Blas
        );
        assert_eq!(
            resolve("blas", inputs(false, Verdict::Unmeasured, false)),
            SttBackend::Blas
        );
    }

    /// A forced `metal` is honoured only by a build that has it.
    #[test]
    fn stt_backend_forced_metal_falls_back_when_not_compiled() {
        assert_eq!(
            resolve("metal", inputs(false, Verdict::Unmeasured, false)),
            SttBackend::Blas
        );
        assert_eq!(
            resolve("metal", inputs(true, Verdict::CpuFaster, false)),
            SttBackend::Metal,
            "a forced backend is the measurement path, not the recorded one"
        );
    }

    /// R3: `auto` reads Low Power Mode. A Mac under the OS's own throttle must
    /// not be handed the GPU path even when the verdict prefers it.
    #[test]
    fn stt_backend_auto_declines_metal_in_low_power_mode() {
        assert_eq!(
            resolve("auto", inputs(true, Verdict::MetalFaster, true)),
            SttBackend::Blas
        );
        assert_eq!(
            resolve("auto", inputs(true, Verdict::MetalFaster, false)),
            SttBackend::Metal,
            "with the GPU compiled in, a Metal verdict and no throttle, auto is Metal"
        );
    }

    /// The shipping build: `cargo test` and the app's default build have no
    /// `metal` feature, so the setting resolves to the CPU path the app has
    /// always run — the answer a person's log should agree with.
    #[test]
    fn stt_backend_default_build_resolves_auto_to_blas() {
        if cfg!(feature = "metal") {
            return;
        }
        assert_eq!(resolve_for_engine("auto"), SttBackend::Blas);
    }
}
