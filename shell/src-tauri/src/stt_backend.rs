//! Which ggml backend the speech engine runs on (PRD `gpu-speech-backend` R3,
//! RFC-0012 §4.2).
//!
//! The build decides whether a GPU path exists; this module decides whether it
//! is used. `stt_backend` is a setting with three values — `auto` (default),
//! `metal`, `blas` — resolved once when the engine initialises into the one
//! backend the process will run, from three inputs: what the build compiled
//! in, the verdict recorded in this repository, and Low Power Mode.
//!
//! The verdict is recorded **per engine family** (PRD `stt-flash-attention`
//! R1, RFC-0013 §4.3.5): the matrix that measured the GPU on Whisper says
//! Metal, the earlier one measured on Parakeet says the CPU. One global
//! constant could only carry one of those answers, and the same `auto` used to
//! hand it to both engines.

use crate::models::ModelFamily;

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
    resolve_backend(requested, inputs)
}

/// Resolves the `stt_flash_attn` setting to whisper.cpp's `flash_attn`
/// parameter (RFC-0013 §4.5, §9 R6).
///
/// - `on` asks for whisper.cpp's `ggml_flash_attn_ext` graph on whatever
///   backend the build resolved to. It is a whisper parameter: a request
///   against a Parakeet model is reported and then ignored (`voice.rs`).
/// - `off` is today's graph, the one every profile has decoded with.
/// - `auto` (and anything unreadable) reads `RECORDED_FLASH_ATTN`, so what a
///   fresh profile decodes with is one line of source rather than a wrapper
///   default nobody chose (RFC-0013 §2).
///
/// The closed set is deliberate: an unknown value falls back to the recorded
/// constant instead of guessing, and `settings::normalize` rewrites it to
/// `auto`, so a typo in a profile cannot pin a graph nobody asked for.
pub fn resolve_flash_attn(requested: &str) -> bool {
    match requested {
        "on" => true,
        "off" => false,
        _ => RECORDED_FLASH_ATTN,
    }
}

/// A backend and the reason it was chosen, travelling together (PRD R4): the
/// engine is handed the pair, so the line it logs cannot name a backend it is
/// not running on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decision {
    /// The engine family the model belongs to — the family whose recorded
    /// verdict `auto` read (PRD R1). It travels with the decision because the
    /// decision can no longer be read without it: two families, two verdicts.
    pub family: ModelFamily,
    /// The backend the engine will run on.
    pub backend: SttBackend,
    /// whisper.cpp's `flash_attn` for this load (RFC-0013 §5, §9 R5). It
    /// travels with the backend so the line ggml's device enumeration sits
    /// under names both halves of the graph it is about to build.
    pub flash_attn: bool,
    /// Which input decided it. A fixed set of sentences with no newline in
    /// them, so the log line is one line a reader can compare.
    pub reason: &'static str,
}

impl Decision {
    /// The single line the engine logs when it initialises (PRD R4, RFC-0013
    /// §9 R5), naming the family whose verdict was read (PRD `stt-flash-attention`
    /// R2, §4.3.5): one `family=` for the engine, one `backend=` and one
    /// `flash=` for the machine, one `reason=` for the person, so the device
    /// enumeration ggml prints on the next line has an answer above it that
    /// names the whole graph and the engine it was decided for.
    ///
    /// The family is named on every path — an explicit `stt_backend` reads no
    /// verdict, and still says which engine it overrode.
    pub fn line(self) -> String {
        format!(
            "ruoxi: stt family={} backend={} flash={} reason={}",
            self.family.name(),
            self.backend.name(),
            if self.flash_attn { "on" } else { "off" },
            self.reason
        )
    }
}

/// `resolve` plus the reason and the flash half, so the decision and its
/// explanation cannot be made separately and drift. Both settings and the
/// engine family the model belongs to travel in, and one `Decision` travels
/// out: the engine is handed the family, the pair and the sentence, never a
/// backend with a graph chosen somewhere else or a verdict read for the wrong
/// engine.
pub fn decide(
    requested: &str,
    flash_requested: &str,
    family: ModelFamily,
    inputs: BackendInputs,
) -> Decision {
    let backend = resolve_backend(requested, inputs);
    Decision {
        family,
        backend,
        flash_attn: resolve_flash_attn(flash_requested),
        reason: reason(requested, inputs, backend),
    }
}

/// Which input decided `backend`, in words a person reading the log should
/// not have to work out. Each variant is a distinct sentence: an `auto` that
/// lands on the CPU for four different reasons must say which one, or the
/// line repeats the enumeration instead of explaining it.
fn reason(requested: &str, inputs: BackendInputs, backend: SttBackend) -> &'static str {
    match requested {
        "metal" if backend == SttBackend::Metal => "requested metal",
        "metal" => "requested metal, but this build has no metal",
        "blas" => "requested blas",
        "auto" => match (inputs.metal_compiled, inputs.verdict, inputs.low_power) {
            (false, _, _) => "auto, but this build has no metal",
            (true, Verdict::Unmeasured, _) => "auto, and no measurement is recorded",
            (true, Verdict::CpuFaster, _) => "auto, and the recorded measurement prefers the CPU",
            (true, Verdict::MetalFaster, true) => "auto, but low power mode is on",
            (true, Verdict::MetalFaster, false) => {
                "auto, and the recorded measurement prefers metal"
            }
        },
        // An unreadable value is resolved as `auto`; saying so is the only
        // way a person can find out their settings file carries a typo.
        _ => "unrecognised stt_backend, treated as auto",
    }
}

fn resolve_backend(requested: &str, inputs: BackendInputs) -> SttBackend {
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

/// The verdict recorded for the **Whisper** family (PRD R1, RFC-0013
/// §4.3.4/§4.3.5).
///
/// One line of source, read by the engine and by nothing else: flipping `auto`
/// between the two backends is an edit here, not a rebuild of the product, and
/// not a setting a person has to discover (RFC-0013 §4.5).
///
/// It is `MetalFaster`, decided by RFC-0013 §4.3 on the model the app loads by
/// default: `ggml-small-q5_1.bin`, 30 s meeting chunk, 2.29× faster at p50
/// with the transcript byte-identical on all twelve flash-off runs across four
/// builds (`ae118830e90b`, `docs/evidence/2026-12-11/stt-flash-attention/matrix.md`).
/// RFC-0012's `CpuFaster` was measured on Parakeet, not on this model, so it is
/// not this family's verdict — see [`RECORDED_VERDICT_PARAKEET`].
pub const RECORDED_VERDICT_WHISPER: Verdict = Verdict::MetalFaster;

/// The verdict recorded for the **Parakeet** family (PRD R1, RFC-0013
/// §4.3.5), unchanged from RFC-0012.
///
/// It is `CpuFaster`, decided by RFC-0012 R7 from
/// `docs/evidence/2026-12-10/gpu-speech-backend/R5.md`. Metal measured 2.3×
/// faster at p50 on the meeting workload (591 ms against 1383 ms), within
/// RFC-0004 §4.7's resident envelope (116 MB peak), and with fewer fallback
/// lines per pass (2 against 4) — so it is neither slower nor noisier. It is
/// **not transcript-identical**: one of eleven runs differs, stably, by one
/// trailing character on `chunk01`. R7's rule is a disjunction, so that is
/// enough, and a faster transcript that is not the same transcript is not a
/// shipping path (RFC-0012 §4.3: "a faster wrong transcript is worthless").
/// The `metal` feature stays compiled and stays usable for measurement; only
/// `auto` declines it.
pub const RECORDED_VERDICT_PARAKEET: Verdict = Verdict::CpuFaster;

/// The verdict recorded for one engine family — the answer `auto` reads, and
/// the reason the constant is no longer global (PRD R1, RFC-0013 §4.3.5).
///
/// Kokoro is a text-to-speech family and never reaches the engine: the voice
/// path refuses it before a model is loaded (`voice::ensure_family_language_served`).
/// It is `Unmeasured`, not `CpuFaster`: no `stt_backend` measurement was ever
/// taken on a TTS family, and this file's own rule is that `Unmeasured` is the
/// honest value for a family nobody measured (review, PR #113 finding 4).
/// `auto` resolves it to BLAS all the same, so the match stays total and a file
/// the catalog cannot classify — which falls back to Whisper, and is therefore
/// not this arm — is never the only thing keeping the function compiling.
pub fn recorded_verdict(family: ModelFamily) -> Verdict {
    match family {
        ModelFamily::Whisper => RECORDED_VERDICT_WHISPER,
        ModelFamily::Parakeet => RECORDED_VERDICT_PARAKEET,
        ModelFamily::Kokoro => Verdict::Unmeasured,
    }
}

/// The flash-attention graph this repository has recorded from the measurement
/// (RFC-0013 §4.3.4, §9 R6; PRD R3).
///
/// It is `false`, and the record it reads is
/// `docs/evidence/2026-12-11/stt-flash-attention/R4.md`: RFC-0013 §4.3.4
/// refused flash attention on the byte-identical condition by one capital
/// letter, the PRD then wrote a word-level condition before the next run —
/// "same words, same order, differences only in case or punctuation" — and the
/// ten-chunk meeting fixture was re-measured under it. Nine chunks meet the
/// condition; `chunk_03` does not, because the graph joins `engine start` into
/// `EngineStart`, which is a word-boundary difference and not a case or
/// punctuation one. So the constant stays off, and a profile that wants the
/// faster graph says `stt_flash_attn = "on"` — the setting is per profile, the
/// constant is what a profile that says nothing gets.
///
/// Flipping this is one line here, not a rebuild of the product (RFC-0013
/// §4.5), but it is not free: `the_flash_constant_matches_the_recorded_verdict`
/// reads the record's single `verdict: pass|fail` line and goes red when this
/// constant and that line disagree, so the number and the code move together.
pub const RECORDED_FLASH_ATTN: bool = false;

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

/// What this process is allowed to consider: what the build compiled, the
/// verdict the repository recorded **for this family**, and this Mac's power
/// state. The family is an argument, not an assumption: a caller that does not
/// know which engine it is about to load cannot take this decision.
pub fn engine_inputs(family: ModelFamily) -> BackendInputs {
    BackendInputs {
        metal_compiled: cfg!(feature = "metal"),
        verdict: recorded_verdict(family),
        low_power: low_power_mode(),
    }
}

/// `decide` against this process for one engine family. Called once per engine
/// load, so an engine is never half on one backend.
pub fn decide_for_engine(requested: &str, family: ModelFamily) -> Decision {
    decide_for_engine_with_flash(requested, "auto", family)
}

/// The same decision when a profile chooses both halves — `stt_backend` and
/// `stt_flash_attn` — or when a measurement forces one arm of both (RFC-0013
/// §4.3). One entry point so a caller cannot pick a backend without also
/// stating which graph runs on it, or read the verdict of an engine it is not
/// about to load.
pub fn decide_for_engine_with_flash(backend: &str, flash: &str, family: ModelFamily) -> Decision {
    decide(backend, flash, family, engine_inputs(family))
}

/// `decide_for_engine` when only the backend matters.
pub fn resolve_for_engine(requested: &str, family: ModelFamily) -> SttBackend {
    decide_for_engine(requested, family).backend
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

    /// R4: the line the engine logs when it initialises names the backend it
    /// runs and the reason it runs there. `backend=blas` on its own cannot
    /// tell the person reading their log whether they asked for CPU, the
    /// build has no GPU path, nothing was measured, or the Mac was throttled.
    #[test]
    fn the_backend_line_names_the_reason() {
        let line_for = |requested: &str, metal: bool, verdict: Verdict, low_power: bool| {
            decide(requested, "auto", ModelFamily::Whisper, inputs(metal, verdict, low_power))
                .line()
        };

        let not_compiled = line_for("auto", false, Verdict::MetalFaster, false);
        let unmeasured = line_for("auto", true, Verdict::Unmeasured, false);
        let cpu_faster = line_for("auto", true, Verdict::CpuFaster, false);
        let low_power = line_for("auto", true, Verdict::MetalFaster, true);
        let metal = line_for("auto", true, Verdict::MetalFaster, false);
        let forced_blas = line_for("blas", true, Verdict::MetalFaster, false);

        for line in [
            &not_compiled,
            &unmeasured,
            &cpu_faster,
            &low_power,
            &metal,
            &forced_blas,
        ] {
            assert_eq!(
                line.lines().count(),
                1,
                "the backend line is one line, got {line:?}"
            );
            assert!(
                line.contains("backend="),
                "the line names the chosen backend: {line:?}"
            );
            assert!(
                line.contains("reason="),
                "the line names the reason, not only the backend: {line:?}"
            );
        }

        assert!(
            metal.contains("backend=metal"),
            "a Metal verdict logs metal, got {metal:?}"
        );
        assert!(
            not_compiled.contains("backend=blas") && not_compiled.contains("build has no metal"),
            "auto declines the GPU because this build has none, got {not_compiled:?}"
        );
        assert!(
            unmeasured.contains("measure"),
            "auto with no verdict says nothing was measured, got {unmeasured:?}"
        );
        assert!(
            cpu_faster.contains("CPU") || cpu_faster.contains("cpu"),
            "a CPU verdict names the measurement, got {cpu_faster:?}"
        );
        assert!(
            low_power.contains("low power") || low_power.contains("Low Power"),
            "a throttled Mac names the throttle, got {low_power:?}"
        );
        assert!(
            forced_blas.contains("requested"),
            "a forced value says it was requested, got {forced_blas:?}"
        );

        // The four ways `auto` can end up on the CPU are four different
        // sentences: a log that says the same thing every time explains nothing.
        let reasons: Vec<&str> = [&not_compiled, &unmeasured, &cpu_faster, &low_power]
            .into_iter()
            .map(|line| &line[line.find("reason=").expect("reason=") + "reason=".len()..])
            .collect();
        for (index, left) in reasons.iter().enumerate() {
            for right in reasons.iter().skip(index + 1) {
                assert_ne!(left, right, "two different declines logged the same reason");
            }
        }
    }

    /// R6: `auto` reads the recorded verdict — a constant in this source, not a
    /// second opinion assembled while the engine loads — so changing what
    /// `auto` prefers is one line here and not a rebuild of the product
    /// (RFC-0013 §4.5).
    ///
    /// Since PRD `stt-flash-attention` R1 the constant is read per engine
    /// family, so this test reads a family's constant on each side.
    #[test]
    fn auto_reads_the_recorded_verdict() {
        // The engine's inputs carry the family's own constant. If the verdict
        // were assembled anywhere else, this is where the two answers would
        // part.
        assert_eq!(
            engine_inputs(ModelFamily::Whisper).verdict,
            RECORDED_VERDICT_WHISPER,
            "the engine must read the Whisper verdict, not a verdict of its own"
        );
        assert_eq!(
            engine_inputs(ModelFamily::Parakeet).verdict,
            RECORDED_VERDICT_PARAKEET,
            "and the Parakeet verdict for a Parakeet model"
        );

        // The two families were measured separately and disagree: one shared
        // number is the bug this split removes (RFC-0013 §4.3.5).
        assert_ne!(
            RECORDED_VERDICT_WHISPER, RECORDED_VERDICT_PARAKEET,
            "one global verdict cannot describe two engines measured apart"
        );

        // And the constant is what decides `auto`: same build, same power
        // state, only the verdict differs, so this is the whole rule.
        let decided = |verdict: Verdict| resolve("auto", inputs(true, verdict, false));
        assert_eq!(
            decided(RECORDED_VERDICT_WHISPER),
            SttBackend::Metal,
            "auto follows the Whisper verdict"
        );
        assert_eq!(
            decided(RECORDED_VERDICT_PARAKEET),
            SttBackend::Blas,
            "auto follows the Parakeet verdict"
        );
    }

    /// R1 of PRD `stt-flash-attention` (RFC-0013 §4.3.5): on a build that
    /// compiled the Metal feature, `auto` chooses the backend from the verdict
    /// recorded for the family the model belongs to. Whisper's matrix measured
    /// Metal 2.29× faster and byte-identical
    /// (`docs/evidence/2026-12-11/stt-flash-attention/matrix.md`); Parakeet's
    /// measured one changed character on one of eleven runs
    /// (`docs/evidence/2026-12-10/gpu-speech-backend/R5.md`) and keeps its
    /// verdict. One answer for both engines is wrong in one direction
    /// whichever way it is set, which is why a global constant could not just
    /// be flipped.
    ///
    /// An explicit `stt_backend` still wins for both families, and Low Power
    /// Mode still declines the GPU, so the split changes only what `auto`
    /// reads — nothing a profile wrote down.
    #[test]
    fn auto_resolves_each_family_from_its_own_verdict() {
        // A build with the GPU path, the family's own recorded verdict and no
        // throttle: the two families must part here, or the constant is global
        // again in everything but its name.
        let decide_auto = |family: ModelFamily| {
            decide_for_engine_with_flash("auto", "auto", family)
        };
        assert_eq!(
            resolve("auto", inputs(true, recorded_verdict(ModelFamily::Whisper), false)),
            SttBackend::Metal,
            "the Whisper verdict is Metal: 2.29× and byte-identical on the shipped model"
        );
        assert_eq!(
            resolve("auto", inputs(true, recorded_verdict(ModelFamily::Parakeet), false)),
            SttBackend::Blas,
            "the Parakeet verdict is the CPU: Metal changed one character of eleven runs"
        );

        // The decision carries the family it was taken for, so the answer
        // cannot be read without knowing which engine asked — the reason
        // `Decision` grew a `family` field instead of a second lookup.
        assert_eq!(
            decide_auto(ModelFamily::Whisper).family,
            ModelFamily::Whisper
        );
        assert_eq!(
            decide_auto(ModelFamily::Parakeet).family,
            ModelFamily::Parakeet
        );
        assert_eq!(
            engine_inputs(ModelFamily::Parakeet).verdict,
            recorded_verdict(ModelFamily::Parakeet),
            "the engine's inputs are the family's verdict, not a shared constant"
        );

        // Kokoro is a TTS family that never reaches the engine, and nobody
        // measured a backend for it, so its recorded verdict is `Unmeasured`
        // rather than a claim about a measurement that never happened. `auto`
        // resolves that value to the CPU all the same — the arm a file the
        // catalog cannot classify never takes, because it falls back to
        // Whisper — so the match stays total and the honest value is pinned
        // (review, PR #113 finding 2 of the second round).
        assert_eq!(
            recorded_verdict(ModelFamily::Kokoro),
            Verdict::Unmeasured,
            "no stt_backend measurement was ever taken on a TTS family"
        );
        assert_eq!(
            resolve("auto", inputs(true, Verdict::Unmeasured, false)),
            SttBackend::Blas,
            "an unmeasured family resolves to the CPU on a metal build"
        );

        // An explicit value still wins for both families: it is the escape
        // hatch and the measurement path, and the split must not touch it.
        for family in [ModelFamily::Whisper, ModelFamily::Parakeet] {
            assert_eq!(
                resolve("metal", inputs(true, recorded_verdict(family), false)),
                SttBackend::Metal,
                "an explicit metal is honoured for {family:?}"
            );
            assert_eq!(
                resolve("blas", inputs(true, recorded_verdict(family), false)),
                SttBackend::Blas,
                "an explicit blas is honoured for {family:?}"
            );
        }

        // Low Power Mode still declines the GPU on the family whose verdict
        // prefers it.
        assert_eq!(
            resolve(
                "auto",
                inputs(true, recorded_verdict(ModelFamily::Whisper), true)
            ),
            SttBackend::Blas,
            "a throttled Mac keeps the CPU even on the Whisper verdict"
        );
    }

    /// R7: the measurement's own numbers decide the verdict, and a faster
    /// path that fails any other condition does not ship.
    ///
    /// `docs/evidence/2026-12-10/gpu-speech-backend/R5.md` recorded Metal 2.3×
    /// faster at p50 on the meeting workload (591 ms against 1383 ms), with
    /// fewer fallback lines per pass (2 against 4) — so not slower and not
    /// noisier — and **one of eleven runs not transcript-identical**: Metal's
    /// `chunk01` transcript closes a sentence the CPU run leaves open, stably,
    /// on every repeat. R7 is a disjunction, so that one differing character is
    /// enough: the verdict ships as CPU and the Metal build stays compiled.
    #[test]
    fn a_failed_verdict_keeps_the_cpu_path() {
        // The verdict is a CPU verdict, not "unmeasured": a measurement exists
        // and it failed a condition, which is a different state from never
        // having measured. `Unmeasured` here would say nobody looked.
        assert_eq!(
            RECORDED_VERDICT_PARAKEET,
            Verdict::CpuFaster,
            "R5 measured a stable transcript difference on one of eleven runs, \
             so the Parakeet verdict ships the CPU path"
        );

        // "compiled but unused": a build that has the GPU path still runs the
        // CPU when the verdict says so. This is the whole second clause of R7.
        assert_eq!(
            resolve("auto", inputs(true, Verdict::CpuFaster, false)),
            SttBackend::Blas,
            "a metal build with a CPU verdict must not use the GPU"
        );

        // The shipping answer, whatever feature set this test binary carries:
        // default build because there is no Metal, metal build because the
        // verdict declines it.
        assert_eq!(
            resolve_for_engine("auto", ModelFamily::Parakeet),
            SttBackend::Blas,
            "the Parakeet engine's own answer is the CPU path, in every build"
        );

        // The build is kept, not deleted: the same Metal build would run the
        // GPU if the verdict were the other one. A reader flipping the
        // constant has to be able to see that answer change.
        assert_eq!(
            resolve("auto", inputs(true, Verdict::MetalFaster, false)),
            SttBackend::Metal,
            "the metal path is still compiled and still usable; only the verdict declines it"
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
        assert_eq!(
            resolve_for_engine("auto", ModelFamily::Whisper),
            SttBackend::Blas
        );
        assert_eq!(
            resolve_for_engine("auto", ModelFamily::Parakeet),
            SttBackend::Blas,
            "a build without the GPU path stays on the CPU whatever the family's verdict says"
        );
    }

    /// RFC-0013 §9 R6: the setting names the graph, and `auto` reads one
    /// recorded constant rather than a second opinion assembled while the
    /// engine loads — so changing what a silent profile decodes is one line
    /// here and not a rebuild of the product (RFC-0013 §4.5).
    #[test]
    fn flash_attn_setting_resolves_to_the_graph_it_names() {
        assert!(resolve_flash_attn("on"), "`on` asks for whisper's faster graph");
        assert!(!resolve_flash_attn("off"), "`off` is today's graph");
        assert_eq!(
            resolve_flash_attn("auto"),
            RECORDED_FLASH_ATTN,
            "`auto` is the recorded constant, not a third opinion"
        );
        assert_eq!(
            resolve_flash_attn("yes"),
            RECORDED_FLASH_ATTN,
            "an unreadable value takes the recorded graph; `normalize` rewrites it to auto"
        );
    }

    /// R3: the flash constant is a *reading* of the recorded verdict, not a
    /// memory of it. The measurement record carries exactly one
    /// `verdict: pass`/`verdict: fail` line, and the constant is `true` exactly
    /// when that line reads `pass`.
    ///
    /// Both halves of that "exactly when" live here rather than in a reader's
    /// memory: a missing or unreadable record is a red test and never a skip, a
    /// second verdict line goes red instead of leaving the read ambiguous, and
    /// a constant that drifted from the record goes red. The PRD's own gate
    /// counts the same lines once; this is what keeps counting them after the
    /// gate has run.
    #[test]
    fn the_flash_constant_matches_the_recorded_verdict() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/evidence/2026-12-11/stt-flash-attention/R4.md"
        );
        let record = std::fs::read_to_string(path).unwrap_or_else(|error| {
            panic!("the R4 measurement record must be readable at {path}: {error}")
        });
        let verdicts: Vec<&str> = record
            .lines()
            .map(str::trim_end)
            .filter(|line| matches!(*line, "verdict: pass" | "verdict: fail"))
            .collect();
        assert_eq!(
            verdicts.len(),
            1,
            "the record carries exactly one `verdict: pass|fail` line, so a re-run \
             replaces the verdict instead of appending a second and leaving `exactly when` \
             ambiguous; found {verdicts:?}"
        );
        let recorded = verdicts[0] == "verdict: pass";
        assert_eq!(
            recorded, RECORDED_FLASH_ATTN,
            "`RECORDED_FLASH_ATTN` is {}, and `{}` says {}",
            RECORDED_FLASH_ATTN, path, verdicts[0]
        );
    }

    /// R5: one line carries both halves of the graph, so a run that is slower
    /// or different can be attributed to the graph rather than guessed at —
    /// `backend=metal` alone cannot say which of whisper's two graphs ran.
    #[test]
    fn the_line_names_both_halves_of_the_graph() {
        let on = decide("metal", "on", ModelFamily::Whisper, inputs(true, Verdict::CpuFaster, false));
        let off = decide("metal", "off", ModelFamily::Whisper, inputs(true, Verdict::CpuFaster, false));
        let auto = decide(
            "auto",
            "auto",
            ModelFamily::Whisper,
            inputs(false, Verdict::Unmeasured, false),
        );

        assert_eq!(on.backend, SttBackend::Metal);
        assert!(on.flash_attn, "the decision carries the graph, not only the device");
        assert!(on.line().contains("backend=metal"), "got {:?}", on.line());
        assert!(on.line().contains("flash=on"), "got {:?}", on.line());
        assert!(off.line().contains("flash=off"), "got {:?}", off.line());
        assert!(
            auto.line().contains(&format!(
                "flash={}",
                if RECORDED_FLASH_ATTN { "on" } else { "off" }
            )),
            "`auto` logs the graph the constant records, got {:?}",
            auto.line()
        );
        for line in [on.line(), off.line(), auto.line()] {
            assert_eq!(line.lines().count(), 1, "still one line, got {line:?}");
        }
    }

    /// R2 of PRD `stt-flash-attention`: the init line names the family whose
    /// verdict `auto` read, not only the backend that verdict bought. The two
    /// families were measured apart and disagree (R1), so `backend=blas` alone
    /// cannot tell a person reading their log whether they are looking at
    /// Whisper's answer or Parakeet's. RFC-0013 §4.3.5 fixes the spelling and
    /// the position: `ruoxi: stt family=… backend=… flash=… reason=…`.
    #[test]
    fn the_line_names_the_family_from_the_recorded_verdict() {
        let whisper = decide(
            "auto",
            "auto",
            ModelFamily::Whisper,
            inputs(true, recorded_verdict(ModelFamily::Whisper), false),
        );
        let parakeet = decide(
            "auto",
            "auto",
            ModelFamily::Parakeet,
            inputs(true, recorded_verdict(ModelFamily::Parakeet), false),
        );

        for (decision, family) in [(whisper, "whisper"), (parakeet, "parakeet")] {
            let line = decision.line();
            let named = line
                .find(&format!("family={family}"))
                .unwrap_or_else(|| panic!("the auto path must name family={family}, got {line:?}"));
            let backend = line
                .find("backend=")
                .unwrap_or_else(|| panic!("the line still names its backend, got {line:?}"));
            assert!(
                named < backend,
                "the family is named before the backend it produced, got {line:?}"
            );
            assert!(
                line.contains("reason=auto,"),
                "the verdict path still names its reason, got {line:?}"
            );
            assert_eq!(line.lines().count(), 1, "still one line, got {line:?}");
        }

        // The whole reason the family had to be named: the same `auto` buys a
        // different backend for each, and now the line says which.
        assert_ne!(
            whisper.backend, parakeet.backend,
            "two families, two recorded verdicts"
        );
    }

    /// R2 on the other path: an explicit `stt_backend` reads no verdict, and
    /// the family is still named. An override that logged only
    /// `reason=requested metal` would hide which engine was handed that line,
    /// which is exactly what the per-family split made worth knowing.
    #[test]
    fn the_line_names_the_family_on_an_explicit_backend() {
        for (family, name) in [
            (ModelFamily::Whisper, "whisper"),
            (ModelFamily::Parakeet, "parakeet"),
        ] {
            for requested in ["metal", "blas"] {
                let decision = decide(
                    requested,
                    "off",
                    family,
                    inputs(true, recorded_verdict(family), false),
                );
                let line = decision.line();
                assert!(
                    line.contains(&format!("family={name}")),
                    "an explicit {requested} still names family={name}, got {line:?}"
                );
                assert!(
                    line.contains("reason=requested"),
                    "the override still says the value was requested, got {line:?}"
                );
                assert_eq!(line.lines().count(), 1, "still one line, got {line:?}");
            }
        }
    }
}
