---
feature: honour-the-default-scope
branch: feat/honour-the-default-scope
base: stage
surface: shell
visual: true
order: 175
depends: []
rfc: docs/rfc/RFC-0002-platform-shell.md
---

# Make the default capture scope decide what an unboxed ask captures

- **Owner:** Maxxoto
- **Status:** Ready
- **Refs:** `shell/ui/src/components/settings/SettingsWindow.tsx:1314-1329` (the control and
  its help line) · `shell/src-tauri/src/settings.rs:50-52` (the default), `:213-214` (the
  field), `:273-275` (normalise) · `shell/src-tauri/src/lib.rs:204-207` (the ask about a
  capture on screen), `:515-531` (`run_ptt_transcription`, the unboxed ask), `:403-441` (the
  capture worker both scopes come from), `:497-506` (`emit_capture`) ·
  `shell/src-tauri/src/capture.rs:218` (`capture_fullscreen`), `:245` (`capture_window`) ·
  `src/app/interfaces/sidecar/server.py:661-676` (an image is attached only for a
  `capture_ids` entry) · `docs/rfc/RFC-0002-platform-shell.md:79-82` (what each capture scope
  takes), `:140` (`session.ask` carries `capture_ids[]`, `mode`) ·
  `docs/prd/make-the-answer-length-count.md:301-307` (the two questions it left to this PRD)

## 1. Problem

The Settings window offers the person a scope for the ask they have not made yet:

```
$ sed -n '1314,1324p' shell/ui/src/components/settings/SettingsWindow.tsx
          <Row
            label="Default capture scope"
            help={`What ${pttHotkey} captures when you do not box anything.`}
            side={
              <Segmented
                ariaLabel="Default capture scope"
                value={settings.default_scope}
                onChange={(next) => setField({ default_scope: next })}
                options={[
                  { value: "window", label: "Active window" },
                  { value: "fullscreen", label: "Whole screen" },
                ]}
```

Nothing captures it. The Rust side stores, defaults and validates the value, and no code
outside `settings.rs` reads it:

```
$ grep -rn "default_scope" shell/src-tauri/src | grep -v src/settings.rs | wc -l
       0

$ sed -n '213,214p;273,275p' shell/src-tauri/src/settings.rs
    #[serde(default = "default_default_scope")]
    pub default_scope: String,
        if !matches!(self.default_scope.as_str(), "window" | "fullscreen") {
            self.default_scope = default_default_scope();
        }
```

The WebView does not read it either — all five UI references are the control drawing and
saving itself:

```
$ grep -rn "default_scope" shell/ui/src
shell/ui/src/components/settings/SettingsWindow.tsx:59:  default_scope: CaptureScope;
shell/ui/src/components/settings/SettingsWindow.tsx:80:  default_scope: "window",
shell/ui/src/components/settings/SettingsWindow.tsx:366:    default_scope: pick(SCOPES, record.default_scope, DEFAULT_SETTINGS.default_scope),
shell/ui/src/components/settings/SettingsWindow.tsx:1320:                value={settings.default_scope}
shell/ui/src/components/settings/SettingsWindow.tsx:1321:                onChange={(next) => setField({ default_scope: next })}
```

Nor does anything assert it does more than survive a save: no test names it, so
`cargo test --lib default_scope` runs nothing at all:

```
$ cd shell/src-tauri && cargo test --lib default_scope
running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 235 filtered out; finished in 0.00s
```

The 235 are the whole suite, not 235 tests of this field: `cargo test --lib` runs all 235,
234 pass and one is `#[ignore = "needs a real display"]` (`capture.rs:450`), which is why the
repository gate prints `rust: 234 passed` — the same count, not a second command:

```
$ cd shell/src-tauri && cargo test --lib
running 235 tests
test result: ok. 234 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.37s
```

The path the control's help line names sends an ask with no capture at all:

```
$ sed -n '528,532p' shell/src-tauri/src/lib.rs
            use tauri::Manager;
            let brain = handle.state::<brain::BrainLink>();
            let _ = brain.send(
                "session.ask",
                serde_json::json!({ "transcript": transcript, "capture_ids": [] }),
            );
```

`capture_ids: []` is an ask with no screenshot behind it. The sidecar attaches an image only
for an id it is given (`server.py:661`: `for capture_id in params.capture_ids:`), so the
model reads the transcript and nothing else. And that path is the one an unboxed ask takes:
with the panel visible the ask is about the capture in it (`lib.rs:204-207`, `ask.rs`), while
a push-to-talk ask pressed with the panel hidden goes to `run_ptt_transcription`
(`lib.rs:515`) and sends `[]`.

The two capture scopes the switch offers already exist and are wired to the capture hotkeys
(`capture.rs:218`, `:245`; `Alt+Shift+R/W/F` at `hotkeys.rs:18`), so the missing consumer is
the whole defect: the switch names a behaviour that no call site performs.

**What it costs.** A person sets "Active window", dismisses the panel, holds the talk key and
asks why the test on screen is failing. The transcript arrives, the ask carries no pixels,
and the answer is a generic checklist about debugging instead of the traceback in front of
them — the answer is wrong for the question, and the person has no way to tell whether the
switch was ignored or the model could not read. The control is the only place in the app that
says what "what you are looking at" means, and it decides nothing. The same pattern one field
over — a settings value with no reader — was written up in
`docs/prd/make-the-answer-length-count.md`, which deliberately left this one:
"What an unboxed push-to-talk should capture is a product decision (capture at all? which
display? which window?) and it is its own PRD", and left the empty payload alone for the same
reason (`:301-307`). This is that PRD.

## 2. Solution

An unboxed ask captures the scope the switch names, once there is a question to attach it to.
`run_ptt_transcription` already holds the transcript when it builds the payload; before it
sends, it asks a pure planner in `ask.rs` — `unboxed_capture(settings: &Settings, held: bool)`
— for a plan: `None` when a capture is already held (that capture is the context), and
otherwise `Scope::Window` for `"window"` and `Scope::Fullscreen` for `"fullscreen"`. Those two
are the only values the planner can see: `settings::load` normalises every other string to the
default on the way in (`settings.rs:273-275`), so there is no third, unscoped branch to plan.

A planned scope runs through the two functions the capture hotkeys use,
`capture::capture_window(std::process::id())` and
`capture::capture_fullscreen(settings.fullscreen_display_id)`, inserts through the store the
worker uses (`set_policy(settings.retention_policy())` then `insert`), and publishes the record
with `emit_capture` (`lib.rs:497`) — so the panel's `ContextRow` names the scope and its pixel
size, `ask::current_capture()` holds it, and the send carries `vec![record.capture_id]`. The
planner is pure and takes the loaded `Settings`, so every mapping above is a unit test.

The side-effecting half is one function whose two edges are injected, so R2 and R5 are honest
unit tests instead of tests that pass because a headless machine refuses every grab — the
`fullscreen_capture_runs` test that needs a real display stays the only `#[ignore]`d one
(`capture.rs:450`):

```rust
// ask.rs — the only caller is run_ptt_transcription (lib.rs:515).
pub fn take_unboxed_capture(
    settings: &Settings,
    source: &dyn Fn(Scope) -> Result<Captured, CaptureError>,
    store: &CaptureStore,
) -> Option<CaptureRecord>
```

`source` is the pair of `capture::capture_window` / `capture::capture_fullscreen` calls above,
`store` is the app-data store at the call site and a `CaptureStore::open` on a temp directory
in the test, and a refused grab returns `None` instead of the error. R2 drives a source that
returns a `Captured` built around the bytes of a small PNG, R5 drives one that returns `Err`,
and neither needs a screen, a permission grant or a Tauri app handle.

`run_ptt_transcription` is the only place that wires the real source and the real store. It
calls `settings::load(&handle)` (`settings.rs:392`) inside the `Ok(transcript)` arm — after the
transcript is non-empty, immediately before planning — so the scope saved in Settings applies
to this ask and not to a snapshot taken at startup.

The failures stay honest. The capture is taken after a non-empty transcript, never at key-down,
so "no speech detected" writes nothing. A refused capture — no Screen Recording grant, no
frontmost window, a store that cannot open — leaves the ask exactly as it is today: sent with
`capture_ids: []`, no row, no `panel:capture`, and the answer is not blocked by a permission
prompt. The capture is stored rather than only shipped, because the panel's context row, a
saved memory's `[cap_*]` citation and the timeline all read the one store; the store's sha256
dedupe means asking twice about the same window does not write a second row.

| Rejected | Reason |
| --- | --- |
| Capture at push-to-talk key-down, before the transcript | Writes a capture on every mic press including the ones that hear nothing, fills the timeline with screens nobody asked about, and delays the ask by a screen grab nobody may need |
| Send the pixels without storing them | The panel's `ContextRow`, a saved memory's citation and the timeline all read the store; an unstored image is a context the person cannot inspect or delete, and a memory saved from that answer would cite a capture that does not exist |
| Make the switch decide what the capture hotkeys take | They already have one accelerator per scope (`hotkeys.rs:18`); the switch exists for the ask that has no box, and overriding `Alt+Shift+W` would make a deliberate hotkey answer to a setting |
| Delete the control instead | Honest, but it removes the product's core promise — ask about what you are looking at — from the only place that states it, and leaves `run_ptt_transcription` blind on purpose rather than by omission |
| Add an "off" state before wiring the switch | A third state for a control nobody has been able to use yet is a consent decision of its own, and it needs an answer to "what does an unboxed ask answer from, then?" — its own PRD if it is wanted |
| Have the brain request `capture.take {scope}` (RFC-0002:144, RFC-0008:62) | That is a Rust-routed tool the model chooses mid-turn, which does not exist yet and is a consent question of its own (the model deciding to look at the screen); this PRD is the shell taking the capture the person's own ask implies |
| Start the region overlay from an unboxed ask | The overlay is the `Alt+Shift+R` gesture and needs a drag; a voice ask cannot draw a box, and a box drawn after the question is a second person in the loop |
| Reuse the last capture taken | A capture from an hour ago answers a question about a different screen, and the person cannot see that it happened — the wrong-pixels version of the same defect |

## Northstar

- **Metric:** Count of the feature's six shipped guarantees that hold: the switch names the capture to take, an unboxed ask carries the capture it took, the scope is read at ask time, a held capture is not recaptured, a refused capture still asks, and the shipped screenshot exists
- **Command:** `(n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'honour-the-default-scope northstar: cargo test --list failed, so no rust leg ran\n' >&2; t(){ printf '%s\n' "$list" | grep -qx "$1: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$1") && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; }; if t ask::tests::the_switch_names_the_capture_to_take; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: switch names the capture to take\n' >&2; fi; if t ask::tests::an_unboxed_ask_carries_the_capture_it_took; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: unboxed ask carries the capture it took\n' >&2; fi; if t ask::tests::the_scope_is_read_at_ask_time; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: scope read at ask time\n' >&2; fi; if t ask::tests::a_held_capture_is_not_recaptured; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: held capture not recaptured\n' >&2; fi; if t ask::tests::a_refused_capture_still_asks; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: refused capture still asks\n' >&2; fi; if test -s docs/evidence/2026-12-11/honour-the-default-scope/ui-default-scope.png; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: ui-default-scope.png\n' >&2; fi; echo "$n"; test "$n" -eq 6)` → one number on stdout, exit 0 only at the target (runs in a subshell so a missing root cannot exit the caller's shell, anchors itself to the repo root and prints `0` with a non-zero status if it cannot find it; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output; a leg that fails is named on stderr, and a `--list` step that fails is named once)
- **Target:** 6
- **Last measured:** 6 — 2026-12-30

## 3. Requirements

- [x] R1 — When an unboxed ask begins with no capture held, the shell shall plan the capture
  the switch names: `"window"` a window capture, `"fullscreen"` a fullscreen capture, and the
  planner shall be pure — no settings read, no screen access, no store — so both mappings are
  a unit test. · evidence: docs/evidence/2026-12-11/honour-the-default-scope/R1.md
  - Serves: a scope control that decides nothing.
  - Gate: `cd shell/src-tauri && cargo test --lib ask::tests::the_switch_names_the_capture_to_take` → `1 passed`
- [x] R2 — When the transcript is non-empty and the plan is a scope, the shell shall take that
  capture through the same functions the capture hotkeys use, insert it in the capture store
  under the settings' retention policy, and make it the ask's capture, so `panel:capture`
  carries the record and `session.ask` carries exactly its id in `capture_ids`; the capture
  source and the store are arguments of the one function that does it (§2), so the test drives
  a `Captured` built around the bytes of a small PNG and a `CaptureStore::open` on a temp
  directory. · evidence: docs/evidence/2026-12-11/honour-the-default-scope/R2.md
  - Serves: an answer with no screenshot behind it.
  - Gate: `cd shell/src-tauri && cargo test --lib ask::tests::an_unboxed_ask_carries_the_capture_it_took` → `1 passed`
- [x] R3 — The scope shall be read when the ask begins, not when the app starts, so a scope
  saved in Settings applies to the next unboxed ask with no relaunch; the planner shall take
  the loaded settings as an argument, so a test can pass two settings and get two plans.
  · evidence: docs/evidence/2026-12-11/honour-the-default-scope/R3.md
  - Serves: a switch that would otherwise need a restart to be believed.
  - Gate: `cd shell/src-tauri && cargo test --lib ask::tests::the_scope_is_read_at_ask_time` → `1 passed`
- [x] R4 — When a capture is already held, the unboxed ask shall ask about that capture and
  take no new one: the plan is `None`, no row is inserted, and the payload names the held
  capture. · evidence: docs/evidence/2026-12-11/honour-the-default-scope/R4.md
  - Serves: a second screenshot of the same window, and a context row that moves under the
    person mid-answer.
  - Gate: `cd shell/src-tauri && cargo test --lib ask::tests::a_held_capture_is_not_recaptured` → `1 passed`
- [x] R5 — When the capture is refused — no Screen Recording grant, no frontmost window, a
  store that cannot open — the ask shall still be sent with `capture_ids: []`, no record shall
  be inserted and no `panel:capture` shall be emitted, and no error shall replace the answer;
  the test drives a source that returns `Err` through the same seam, so the refusal is a
  `None`, not a headless machine that refuses everything.
  · evidence: docs/evidence/2026-12-11/honour-the-default-scope/R5.md
  - Serves: a permission prompt turning a question into a failure.
  - Gate: `cd shell/src-tauri && cargo test --lib ask::tests::a_refused_capture_still_asks` → `1 passed`
- [x] R6 — The PRD shall show the panel scoped to the capture an unboxed ask took, for both
  settings: the context row naming the scope and its pixel size.
  - Serves: a review of a visual change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-11/honour-the-default-scope/ui-default-scope.png` → exit 0

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS` (the same commands are in `AGENTS.md` §4, runnable without the harness). Every
requirement here touches the Rust shell, so it names its own `cargo test --lib` command above as
well, and R6 names the capture command in §4.

## 4. Visual

![The result panel scoped to the window a push-to-talk ask captured, and to the whole screen](docs/evidence/2026-12-11/honour-the-default-scope/ui-default-scope.png)

The shipping `ResultPanel` with its context row — `Context · Window · …` for the `"window"`
setting and `Context · Whole screen · …` for `"fullscreen"` — which is the row an unboxed ask
fills once it has taken the capture. Captured with a scope seeded through the panel's dev-QA
query (`?view=panel&scope=window`, `&scope=fullscreen`), the same way the `meeting`,
`system-audio` and `timeline` groups seed a state the browser has no shell to produce:

```bash
pnpm --dir shell/ui dev
node shell/ui/scripts/capture-design-screens.mjs --only default-scope \
  --out docs/evidence/2026-12-11/honour-the-default-scope
```

The image proves the row renders the scope the plan produced; the plan itself is proved by
R1–R5, because a browser has no screen to capture.

The image does not exist yet, and that is the proposal's honest state: it is written by the run
that implements R6, under that run's own `docs/evidence/<date>/<slug>/` directory, because a
picture of a row this PRD has not built would be a mock. This PRD is dated 2026-12-11 because
that is the day it was written; a run that lands R6 later writes the image
under its own date and updates R6's `Gate:` and this embed to that path in the same commit
that adds the image, with a `### History` line naming the date.

## 5. Out of scope

- Changing the panel-visible ask. With the panel on screen the ask is `ask::finish_ask` →
  `ask_params` (`lib.rs:204-207`), which sends the held capture when there is one and
  `capture_ids: []` when there is none, and never takes a new capture; the default-on plan
  this PRD adds belongs to `run_ptt_transcription`, the panel-hidden route. So the shipped
  default does not turn a panel-open ask with nothing held into a screenshot, and the person
  who wants no capture keeps the route that already takes none.
- An "off" state for the switch, or a first-run question that sets it: a consent decision of
  its own (see §2). The shipped default stays `window` (`settings.rs:50-52`) because that is
  what the control has always said; a person who wants no capture asks with the panel on
  screen, where the ask is about the capture in it.
- The brain-initiated `capture.take` tool (`RFC-0002:144`, `RFC-0008:62`): a Rust-routed tool
  the model calls mid-turn, with its own consent question.
- Drawing the region overlay from an unboxed ask; the box stays the `Alt+Shift+R` gesture.
- What the capture hotkeys take, and the display picker behind `fullscreen_display_id`.
- OCR or a text index over the capture: the ask reads the pixels (RFC-0003 §4.5).
- Retention, quota and trimming of these captures: the store's existing policy applies
  unchanged (`trim-the-capture-store`), and they are not pinned (`pin-a-capture-against-the-trim`
  keeps pinning a person's click).
- That the ask's capture is exempted from the tray's **Pause Captures** — today no capture
  path consults it (`grep -rn pause_captures shell/src-tauri/src | grep -v settings.rs` reaches
  only the tray icon and the meeting prompt), which is a defect of the pause switch and its own
  PRD; this one does not add a second meaning to that switch.
- Windows/Linux behaviour: `capture.rs:339-351` are the non-macOS stubs.
- A tray or panel line that announces the capture before the answer: the context row already
  names it.

## 6. History

- 2026-12-11 — PRD written. Found by counting the settings fields with no consumer outside
  `settings.rs`: `default_scope` is stored, defaulted and validated, and read by nothing —
  neither in the shell nor in the WebView — while `make-the-answer-length-count.md:301-307`
  had already deferred exactly this control, and the payload it would fill, to its own PRD.
- 2026-12-11 — review round on PR #91: §2 names the injected seam that makes R2 and R5 honest
  unit tests (a `source` and a `store` argument, with `CaptureStore::open` on a temp directory)
  and pins `settings::load` inside the `Ok(transcript)` arm of `run_ptt_transcription`; the
  unreachable "no scope set" plan branch is dropped (`normalize` coerces every value to
  `window` | `fullscreen`); §5 says the panel-visible ask is untouched, so the default-on plan
  applies only to the panel-hidden route; §4 says the R6 image is written by the implementing
  run and that the run moves this PRD's dated path to its own; §1 reconciles the 235-test
  suite with the gate's 234 passed (one `#[ignore]`d real-display test).
- 2026-12-11 — R1 landed: `ask::unboxed_capture(settings, held)` is the pure planner §2 names
  (`None` while a capture is held, `Scope::Window` for `"window"`, `Scope::Fullscreen` for
  `"fullscreen"`), pinned by `ask::tests::the_switch_names_the_capture_to_take`. No call site
  is wired yet — the empty `capture_ids: []` in `run_ptt_transcription` is R2's subject.
- 2026-12-11 — R2 landed: `ask::take_unboxed_capture(settings, source, store)` takes the scope
  the planner names through the injected source, sets the store's policy from
  `settings.retention_policy()`, inserts with `capture::to_new_capture` — the capture worker's
  own two calls — and makes the record the panel's capture, so `ask_params` carries exactly its
  id. A refused grab or a store that cannot insert answers `None` rather than an error. Pinned
  by `ask::tests::an_unboxed_ask_carries_the_capture_it_took`; the call site (`settings::load`
  inside the `Ok(transcript)` arm, `panel:capture`, the send) is R3's subject.
- 2026-12-11 — R3 landed: `run_ptt_transcription` loads the settings inside the
  non-empty-transcript arm, immediately before planning, and hands them to
  `ask::unboxed_ask(settings, transcript, source, store)` — the capture half of R2 plus
  `ask_params` and this ask's length. The plan runs through the capture hotkeys' own
  `capture_window` / `capture_fullscreen` pair, the taken record is published with
  `panel:capture` directly (`emit_capture` would re-open the mic), and the send carries its
  id. A store that will not open leaves the ask exactly as it was (`capture_ids: []`), never
  blocked by a capture. Pinned by `ask::tests::the_scope_is_read_at_ask_time`: two settings,
  read at two ask times, give two plans.
- 2026-12-11 — R4 landed: a capture already held is the ask's context. The plan is `None` (the
  source is never called, the store gains no row) and the payload names the held id — both
  pinned by `ask::tests::a_held_capture_is_not_recaptured`, which fails when the held guard is
  removed. `unboxed_ask` now takes `store: Option<&CaptureStore>`, because a held capture needs
  no store to be named; `run_ptt_transcription` no longer builds its own store-less payload,
  which had dropped a held capture to `capture_ids: []` whenever the store could not open.
- 2026-12-11 — R5 landed: a refused capture costs the pixels and nothing else. The test drives
  a source that returns `CaptureError::NoTarget` and asserts the ask still leaves with
  `capture_ids: []`, no row is written, nothing is remembered as the panel's capture (so the
  caller emits no `panel:capture`), and the question and its answer length survive; a store
  that cannot open is the same refusal without a grab. Pinned by
  `ask::tests::a_refused_capture_still_asks`, which fails when the `Err` arm stops answering
  `None`. The refusal itself is R2's, so this requirement adds the proof, not a second path.
- 2026-12-11 — R6 landed: the `default-scope` group in
  `shell/ui/scripts/capture-design-screens.mjs` shoots the shipping result panel at
  `?view=panel&state=complete&scope=window` and `&scope=fullscreen` and composes one image,
  `docs/evidence/2026-12-11/honour-the-default-scope/ui-default-scope.png` — `Context · Window`
  at `1440 × 900 px` beside `Context · Whole screen` at `2560 × 1600 px`. Nothing in the app
  changed for this requirement: the row is `ContextRow.tsx` and the scope comes from the
  panel's existing dev-QA `?scope=` seeding, because a browser has no screen to capture. This
  closes the PRD: R1–R6 are ticked with their evidence.
- 2026-12-11 — R4 refined after a run: a capture an unboxed ask took no longer counts as
  "held", so the next push-to-talk takes a fresh frame instead of answering about the one
  before the last question; only a capture the person chose with a hotkey, the region overlay
  or the picker scopes the next ask. Pinned by
  `ask::tests::the_next_ask_recaptures_the_screen`; a refused retake drops the old frame
  (`ask::tests::a_refused_retake_asks_unscoped`) rather than answering about it.
- 2026-12-15 — Northstar added and measured at 6/6: `ask::tests::the_switch_names_the_capture_to_take`, `ask::tests::an_unboxed_ask_carries_the_capture_it_took`, `ask::tests::the_scope_is_read_at_ask_time`, `ask::tests::a_held_capture_is_not_recaptured`, `ask::tests::a_refused_capture_still_asks` all pass and the shipped screenshot exists.
- 2026-12-20 — `measure`: the northstar command printed `6` against target `6` on this tree;
  evidence in `docs/evidence/2026-12-20/honour-the-default-scope/northstar.md`. The user-visible
  audit found the Settings switch swallowing a rejected `set_settings` write: the segmented
  control showed the new scope while the shell kept the old one, with no message. It now rolls
  back and shows the shell's reason in an alert, like Launch at login; the new
  `shell/ui/tests/settings-controls.spec.ts` tests prove both scopes save and restore on
  reopen and that a rejected write puts the switch back.
- 2026-12-24 — `measure`: the northstar command printed `6` against target `6` on this tree;
  evidence in `docs/evidence/2026-12-24/honour-the-default-scope/northstar.md`. The user-visible
  audit found the Displays → Use for full screen picker (the display the Whole screen scope
  captures) still using the swallowed optimistic write: a rejected `set_settings` left another
  display pressed with no message. It now rolls back to the shell-confirmed display and shows
  the reason in an alert, with a new test in `shell/ui/tests/settings-controls.spec.ts`.
- 2026-12-24 — R5 refinement (QA bug #258): a refused retake left the previous capture's context
  row and citation chip on the unscoped answer because the shell dropped its stale capture
  silently. `ask::panel_capture_cleared` now gates `panel:capture_cleared`, which the panel
  listens for and clears its shown capture (a capture the person held is left alone). Pinned by
  `ask::tests::a_refused_retake_clears_the_panel_capture` and
  `shell/ui/tests/refused-capture-clears-context.spec.ts`.
- 2026-12-30 — `measure`: the northstar command printed `6` against target `6` on this tree;
  evidence in `docs/evidence/2026-12-30/honour-the-default-scope/northstar.md`. The user-visible
  audit re-ran the Settings control suite (25 passed) and found no dead control or remaining
  friction in the capture-scope path.
