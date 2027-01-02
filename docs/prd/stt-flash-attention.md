---
feature: stt-flash-attention
branch: feat/stt-flash-attention
base: stage
rfc: docs/rfc/RFC-0013-stt-flash-attention.md
surface: shell
visual: false
order: 93
depends: []
---

# The speech graph each engine gets

- **Owner:** Maxxoto
- **Status:** Complete — R1–R3 implemented
  ([R1](../evidence/2026-12-11/stt-flash-attention/R1.md),
  [R2](../evidence/2026-12-11/stt-flash-attention/R2.md),
  [R3](../evidence/2026-12-11/stt-flash-attention/R4.md))
- **Refs:** [RFC-0013](../rfc/RFC-0013-stt-flash-attention.md) §4.3.4, §4.3.5,
  §5, §7 q1, §9 R3/R4 · `shell/src-tauri/src/stt_backend.rs:198` (one global
  verdict) and `:214` (one global flash constant) ·
  `shell/src-tauri/src/voice.rs:236` (the decision is taken before the model is
  known) and `:506` (the family is computed after it) ·
  `docs/evidence/2026-12-11/stt-flash-attention/matrix.md` (the Whisper matrix) ·
  `docs/evidence/2026-12-10/gpu-speech-backend/R5.md` (the Parakeet matrix)

## 1. Problem

The app has two speech engines and **one** recorded verdict, so the same
decision is handed to both, and it was measured on only one of them.

The constant the engine reads:

```
$ grep -n 'RECORDED_VERDICT: Verdict' shell/src-tauri/src/stt_backend.rs
198:pub const RECORDED_VERDICT: Verdict = Verdict::CpuFaster;
```

Its own doc comment says where that number came from — Parakeet, declined for a
transcript that was one character off:

```
$ sed -n '191,193p' shell/src-tauri/src/stt_backend.rs
/// lines per pass (2 against 4) — so it is neither slower nor noisier. It is
/// **not transcript-identical**: one of eleven runs differs, stably, by one
/// trailing character on `chunk01`. R7's rule is a disjunction, so that is
```

and the evidence it cites confirms which artifact was measured:

```
$ grep -n '| Model |' docs/evidence/2026-12-10/gpu-speech-backend/R5.md
56:| Model | `~/Library/Application Support/com.ruoxi.shell/models/ggml-parakeet-tdt-0.6b-v2-q5_0.bin`, 407.7 MB, the shipping Parakeet artifact |
```

The measurement RFC-0013 ran on the model the app loads by default says the
opposite about the GPU:

```
$ sed -n '155p;243p' docs/evidence/2026-12-11/stt-flash-attention/matrix.md
| C vs A (GPU, no flash) | 3.97× | 2.29× | 1.74× | **2.29×** |
| 2 — transcript byte-identical on every pass | **pass** (`ae118830e90b` on all 12 off-runs) | **fail** — one character's case (`Capture` → `capture`) |
```

So on the Whisper path the GPU is 2.29× faster at p50 and byte-identical on all
twelve runs, and the app does not use it; the shipping transcription is still
the BLAS arm. Meanwhile the one constant cannot simply be flipped, because the
same `Decision` is given to the Parakeet path: `voice.rs:236` takes it before a
model is chosen, and `voice.rs:506` is where the family is first computed. A
global flip would ship Metal to an engine whose own recorded measurement
refused it for a changed transcript — the failure `gpu-speech-backend` R7
exists to prevent.

The cost is a wrong number in both directions at once. A user transcribing into
the default Whisper model pays roughly twice the latency the repository has
already measured, and a user on Parakeet would pay a sentence that is not the
one the CPU produced, if the single constant were flipped without a family
split.

RFC-0013 §9 names the document that is supposed to carry this decision — and it
does not exist:

```
$ grep -n 'that PRD is' docs/rfc/RFC-0013-stt-flash-attention.md
11: carry; that PRD is `docs/prd/stt-flash-attention.md`, written from §9 before
$ ls docs/prd/stt-flash-attention.md
ls: docs/prd/stt-flash-attention.md: No such file or directory
```

## 2. Solution

Resolve `auto` from the verdict recorded for the engine family that will
actually run, not from one constant that describes one of them: the Whisper
family reads the 2.29× byte-identical verdict from `matrix.md`, and the
Parakeet family keeps the verdict measured on its own artifact. State the
transcript bar flash attention would have to meet **on the Whisper family** — a
condition about words, written before the ten-chunk number is known — and
re-measure it on the ten-chunk meeting fixture before its constant is allowed to
change. Parakeet is not re-measured under that bar: it keeps the byte-identical
rule its Metal arm was declined under, because a trailing full stop would clear
a case-or-punctuation condition.

| Rejected | Reason |
| --- | --- |
| Flip `RECORDED_VERDICT` to `MetalFaster` exactly as RFC-0013 §4.3.4 writes it | The constant is global. It would give Parakeet the GPU too, and Parakeet's own recorded measurement declined the GPU because its transcript changed by one character. One line of source, two engines, two different answers. |
| Leave the constant at `CpuFaster` until a per-family decision is reviewed | It ships the slower default on the model the app actually loads, after the measurement that says otherwise has already been merged. Ignoring a number is also a decision, and a worse documented one. |
| Decide the family from the model's file name at settings load and store it | The model can change without the profile changing, and the file name is already resolved from the catalog at transcribe time. A stored decision would outlive the choice that produced it. |
| Ship Metal default and flash attention on in one change | Flash attention fails the byte-identical bar by a capital letter on every run; the GPU without it does not. Two graphs, two bars, two decisions — at most one of them is ready. |
| Ask the user which engine family to favour | A person cannot answer a question about ggml backends, and both answers are already recorded in `docs/evidence/` by the runs that measured them. |

## Northstar

- **Metric:** Count of the feature's six guarantees that hold: `auto` resolves each family from the verdict recorded for that family, the init line names the family from the recorded verdict, the init line names the family on an explicit backend, an explicit `blas` never takes the GPU, Low Power Mode declines Metal, and the shipped flash-attention constant agrees with the single verdict in `R4.md`
- **Command:** `out=$(cd shell/src-tauri && cargo test --lib -- --exact stt_backend::tests::auto_resolves_each_family_from_its_own_verdict stt_backend::tests::the_line_names_the_family_from_the_recorded_verdict stt_backend::tests::the_line_names_the_family_on_an_explicit_backend stt_backend::tests::stt_backend_blas_never_uses_the_gpu stt_backend::tests::stt_backend_auto_declines_metal_in_low_power_mode stt_backend::tests::the_flash_constant_matches_the_recorded_verdict 2>/dev/null); st=$?; n=$(printf '%s\n' "$out" | grep -oE '[0-9]+ passed' | grep -oE '[0-9]+' | head -n1); n="${n:-0}"; echo "$n"; test "$st" -eq 0 && test "$n" -eq 6` → one number on stdout, exit 0 only at the target (run from the repository root; `--exact` makes each of the six names count once and nothing else run)
- **Target:** 6
- **Last measured:** 6 — 2026-12-30

## 3. Requirements

- [x] R1 — When `auto` resolves on a build that compiled the Metal feature, the
  engine shall choose the backend from the verdict recorded for the family the
  model belongs to: the Whisper family resolves to Metal, and the Parakeet
  family keeps the verdict recorded for the Parakeet artifact. An explicit
  `stt_backend` value shall still win for both, and Low Power Mode shall still
  decline the GPU.
  - Serves: "the app is 2.29× slower than its own measurement, and flipping the
    one constant would change Parakeet's transcript".
  - Gate: `cd shell/src-tauri && cargo test --lib stt_backend` → every test
    passes, including
    `auto_resolves_each_family_from_its_own_verdict`,
    `stt_backend_blas_never_uses_the_gpu` and
    `stt_backend_auto_declines_metal_in_low_power_mode`
- [x] R2 — When the engine initialises, the one log line it prints before ggml's
  device enumeration shall name the engine family the model belongs to and the
  backend that decision produced, so a user's own log answers which decision
  applied instead of only which backend ran. The family is named on every path,
  including an explicit `stt_backend` value, where no verdict is read; the
  existing `reason=` field already carries whether the value came from the
  recorded verdict or overrode it — `Decision::line()` prints
  `backend= flash= reason=` (`shell/src-tauri/src/stt_backend.rs:119`), and
  `reason()` reads `auto, and the recorded measurement prefers metal` on the
  verdict path (`:155`) against `requested metal` on an override (`:146`) — so
  naming the family adds a field to a line that exists rather than a second
  mechanism.
  - Serves: a shared constant nobody can audit from a log.
  - Gate: `cd shell/src-tauri && cargo test --lib stt_backend::tests::the_line_names_the_family`
    → `2 passed`, and the two names it counts are
    `the_line_names_the_family_from_the_recorded_verdict` (the `auto` path) and
    `the_line_names_the_family_on_an_explicit_backend` (the override path), so
    the count is auditable from the gate line rather than from a filter that
    happens to match two tests
  - evidence: docs/evidence/2026-12-11/stt-flash-attention/R2.md
- [x] R3 — The transcript condition **flash attention** must meet on the Whisper
  family shall be written down before it is applied — "same words, same order,
  differences only in case or punctuation" — and flash attention shall be
  re-measured on the ten-chunk meeting fixture under that condition, with the
  numbers recorded in `docs/evidence/2026-12-11/stt-flash-attention/R4.md` and
  the outcome stated there as a `verdict: pass` or `verdict: fail` line. That
  file carries exactly one such line, so a re-run replaces the verdict instead
  of appending a second and leaving "exactly when" ambiguous.
  `RECORDED_FLASH_ATTN` shall be `true` exactly when that line reads
  `verdict: pass`, and shall stay `false` when it reads `verdict: fail`. Both
  halves of that "exactly when" live in the test, not in a reader's memory:
  `the_flash_constant_matches_the_recorded_verdict` reads `R4.md`, fails when
  the file is missing or unreadable — a read error is a red test, never a
  skip — fails when it does not hold exactly one `verdict: (pass|fail)` line,
  and asserts the constant agrees with the line it found — so a `verdict: fail`
  cannot ship `true`, an appended second verdict goes red instead of leaving
  the read ambiguous, and a later edit that moves the constant away from the
  record goes red. The gate below counts the same lines in one shot; the test is
  what keeps counting them after the gate has run, and it lands in the same
  change as `R4.md`, so the implementation and the measurement the constant
  rests on travel together instead of the test arriving after the number.

  What this bar does and does not decide, so neither is left to the reader. It
  is written before the ten-chunk number exists. The matrix's own flash arm —
  `Capture` → `capture`, one character's case — **meets it**, and the matrix
  says so in two checkable places
  (`docs/evidence/2026-12-11/stt-flash-attention/matrix.md:175`,
  `words differing: [('Capture', 'capture')]`; `:243`, the byte-identical
  condition recorded as **fail** for that arm). So the matrix no longer refuses
  flash by itself; the ten-chunk fixture is what the constant waits on. It runs
  RFC-0013 §4.3's model, not Parakeet's: `ggml-small-q5_1.bin`
  (`docs/rfc/RFC-0013-stt-flash-attention.md:204`, and `:206` — "the Whisper
  model the log in §1 came from, not Parakeet"), so the fixture is the family
  the bar is written for rather than the one it excludes.
  The bar also stops at the Whisper family. Parakeet's Metal arm differs by a
  trailing full stop
  (`docs/evidence/2026-12-10/gpu-speech-backend/R5.md` §"Transcript equality"),
  which a case-or-punctuation condition would wave through, so R1's Parakeet
  rationale stays the byte-identical rule it was declined under and this bar
  does not reopen it.

  The evidence directory is dated by the campaign, not by the run:
  `docs/evidence/2026-12-11/stt-flash-attention/` already holds this campaign's
  `matrix.md`, `R5.md` and `R6.md`, so the re-measurement writes beside them
  regardless of which day it runs.
  - Serves: a bar invented after the number is known, which is not a bar.
  - Gate: `test "$(grep -cxE 'verdict: (pass|fail)' docs/evidence/2026-12-11/stt-flash-attention/R4.md)" = 1 && grep -q 'same words, same order' docs/prd/stt-flash-attention.md && cd shell/src-tauri && cargo test --lib stt_backend::tests::the_flash_constant_matches_the_recorded_verdict`
    → `1 passed`
  - Evidence: `docs/evidence/2026-12-11/stt-flash-attention/R4.md` —
    `verdict: fail` on the ten-chunk fixture: nine chunks meet the bar, and
    `chunk_03` joins `engine start` into `EngineStart`, a word-boundary
    difference the bar does not permit. So `RECORDED_FLASH_ATTN` stays `false`.

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R1 and R2
touch Rust and name their own `cargo test --lib` command; R1 also requires the
default gate's `cargo test --lib` run, because a per-family verdict that only
exists behind the `metal` feature is not shipped.

## 4. Visual

Nothing the user sees moves: no window, no panel, no settings row changes. The
change is which ggml backend a transcription runs on and what its init line
says. `visual: false`.

## 5. Out of scope

- The settings UI. `stt_backend` and `stt_flash_attn` stay values with `auto` as
  their default; a row for either is a separate PRD, and RFC-0013 §3 says no.
- A per-workload verdict (push-to-talk against a 30 s meeting chunk), which
  RFC-0013 §7 question 4 still leaves open.
- RFC-0013 §9 R1, R2, R5, R6 and R7: they already landed — the bench flag,
  the `stt_flash_attn` setting, the matrix and its evidence in
  [#94](https://github.com/Maxxoto/nova-ai/pull/94), the fixture script in the
  earlier `gpu-speech-backend` measurement. This PRD carries only the decision
  those rows left open.
- Changing `parakeet_init`'s own log line, which still says
  `using BLAS backend` on a Metal run
  (`docs/evidence/2026-12-10/gpu-speech-backend/R5.md` §"Fallback lines per
  chunk"): that string comes from the vendored library.
- Any engine work for the Kokoro TTS path, which `kokoro-one-voice` owns.

## 6. History

- 2026-12-11 — R1 implemented on `feat/stt-flash-attention`.
  `RECORDED_VERDICT` split into `RECORDED_VERDICT_WHISPER = MetalFaster` and
  `RECORDED_VERDICT_PARAKEET = CpuFaster`, read through `recorded_verdict(family)`;
  the family is resolved from the catalog before the decision and travels on
  `Decision`, so the loader and the verdict describe the same engine. Red: the
  new test could not compile against the old tree (E0061, E0425 ×3, E0609).
  Green: `cargo test --lib stt_backend` → 11 passed including
  `auto_resolves_each_family_from_its_own_verdict`; `cargo test --lib` → 273
  passed; `gate.sh` → `GATE: PASS`. Evidence:
  [R1.md](../evidence/2026-12-11/stt-flash-attention/R1.md).
- 2026-12-11 — PRD written from RFC-0013 §9, carrying the two rows §9 left open
  (R3, R4 there) and the per-family split neither RFC-0012 nor RFC-0013 records.
- 2026-12-11 — review asked what the R3 bar actually decides. It now names its
  family, says plainly that the matrix's flash arm meets it so the ten-chunk
  fixture is what the constant waits on, requires a recorded verdict line, and
  fixes the evidence path to the campaign. R2 no longer assumes a verdict was
  read on every path.
- 2026-12-11 — second review, six findings, all answered in the document rather
  than in a reply alone: R2's "the backend that produced it" regained its
  antecedent (the decision produces the backend), the every-path clause stopped
  leaning on a single test name and now names two, and R2 cites the existing
  `reason=` sentences that already carry recorded-versus-override. R3 stopped
  contradicting itself — the matrix arm meets the bar, so the ten-chunk fixture
  is what the constant waits on, not the first thing the bar touches — cited the
  two `matrix.md` lines the `Capture` → `capture` claim rests on, limited
  `R4.md` to one verdict line the way `grep -cx` now enforces, and closed the
  constant-to-record link with a test instead of leaving it to the reviewer.
- 2026-12-11 — fourth review, six findings, all closed in the document. Every
  citation the review could not see from the diff was re-read at `16c4f63`,
  this branch's head, and all six hold unchanged: `matrix.md:175` and `:243`,
  `stt_backend.rs:119`, `:146`, `:155`, `:198` and `:214`, `voice.rs:236` and
  `:506`, `R5.md:156` §"Transcript equality", and the evidence directory's own
  `matrix.md`, `R5.md` and `R6.md`. R3 names the model the re-measurement runs —
  RFC-0013 §4.3's `ggml-small-q5_1.bin`, the Whisper artifact, so the fixture is
  the family the bar is written for and not the one it excludes. R3 also says
  the test fails on a missing or unreadable `R4.md` rather than skipping, and
  that it lands with the evidence. The R2 gate lost its substring-shaped count:
  it names `the_line_names_the_family_from_the_recorded_verdict` and
  `the_line_names_the_family_on_an_explicit_backend`. R3's "not stricter than it
  says" is gone; the `Capture` → `capture` citation already carries that point.
- 2026-12-11 — third review, two edits and a checked list. Every citation the
  review could not see from the diff was re-read in the tree at `14d02dc`: five
  held exactly, and `Decision::line()`'s format string was at `:119`, not
  `:117`, which the document now says. `R4.md`'s exactly-one-verdict rule moved
  from the one-shot gate into `the_flash_constant_matches_the_recorded_verdict`,
  so the durable guard enforces both halves of "exactly when" and an appended
  verdict goes red without a human re-running the gate.
- 2026-12-11 — R2 implemented on `feat/stt-flash-attention`. `Decision::line()`
  now prints `ruoxi: stt family=… backend=… flash=… reason=…`, the spelling and
  order RFC-0013 §4.3.5 fixes, from a `ModelFamily::name()` that uses the
  catalog's lowercase field; `reason=` is unchanged, so the line still says
  whether the backend came from the recorded verdict or a request. Red: the two
  named tests failed on the old line ("the auto path must name family=whisper",
  "an explicit metal still names family=whisper"). Green: the R2 gate → 2
  passed; `cargo test --lib` → 276 passed; `gate.sh` → `GATE: PASS`. Evidence:
  [R2.md](../evidence/2026-12-11/stt-flash-attention/R2.md).
- 2026-12-11 — R3 implemented on `feat/stt-flash-attention`. The bar the PRD
  wrote before the run ("same words, same order, differences only in case or
  punctuation") was applied to the ten-chunk meeting fixture on the Whisper
  model, `--backend metal --flash-attn off|on`, 5 passes per arm per chunk. It
  reads `verdict: fail`: nine of ten chunks meet it, `chunk_03` does not, because
  flash attention joins `engine start` into `EngineStart` — a word-boundary
  difference, not a case or punctuation one, and carving out a camel-case rule
  after seeing the number is the move R3 exists to prevent.
  `RECORDED_FLASH_ATTN` therefore stays `false`, and the link between it and the
  record is now a test rather than a comment:
  `the_flash_constant_matches_the_recorded_verdict` reads
  `docs/evidence/2026-12-11/stt-flash-attention/R4.md`, goes red on a missing or
  unreadable file (never a skip), red on a second `verdict:` line, and red on a
  constant that disagrees with the single line it found. Red: the new test
  panicked "the R4 measurement record must be readable … No such file or
  directory"; and with `RECORDED_FLASH_ATTN` flipped to `true` it failed on
  "`RECORDED_FLASH_ATTN` is true, and … R4.md says verdict: fail". Green: the R3
  gate → `1 passed`; `cargo test --lib` → 277 passed; `gate.sh` → `GATE: PASS`.
  Evidence: [R4.md](../evidence/2026-12-11/stt-flash-attention/R4.md).
- 2026-12-11 — review (PR #119 finding 1) asked for the comparator behind the
  verdict to live in the tree, since `verdict: fail` was recorded as prose and a
  `/tmp` script. `shell/src-tauri/fixtures/stt/compare-transcripts.py` now
  carries the same rule next to the fixture generator, the twenty transcripts it
  read are committed beside the record (`transcripts/off|on`, 5.4 KB per arm,
  synthetic `say` speech), and `tests/unit/test_stt_transcript_bar.py` pins both
  the rule (case and edge punctuation pass, `engine start` against `EngineStart`
  fails) and the outcome (exactly `chunk_03` fails, exit 1), so the verdict is
  re-derivable offline instead of re-implemented from the description. R4.md
  names the committed path and now states what the family verdict extrapolates:
  the catalog carries three Whisper artifacts and one was measured. Red: the
  test's import fails without the script (`FileNotFoundError`); green: `6
  passed`; `gate.sh` → `GATE: PASS`.
- 2026-12-15 — northstar job: defined the metric as the six per-family
decision and audit guarantees (the R1–R3 behaviour tests), ran the command on
this Mac and measured `6` against the target `6`.
- 2026-12-20 — northstar re-measured 6 against target 6; audit found no
  dead control or friction (both transcription entry paths use the settings
  decision and the settings UI is out of scope per §5).
- 2026-12-23 — northstar re-measured 6 against target 6; audit confirmed the
  settings round-trip preserves `stt.backend` and `stt.flash_attn` and found no
  dead control or friction (no Settings row is owned by this PRD per §5).
- 2026-12-30 — northstar re-measured 6 against target 6; audit of both
  transcription paths, the init line and the settings round-trip found no dead
  control or friction (no Settings row is owned by this PRD per §5). Evidence:
  [northstar.md](../evidence/2026-12-30/stt-flash-attention/northstar.md).
