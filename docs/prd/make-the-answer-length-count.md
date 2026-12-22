---
feature: make-the-answer-length-count
branch: feat/make-the-answer-length-count
base: stage
rfc: docs/rfc/RFC-0007-agent-brain.md
surface: shell
visual: true
order: 170
depends: []
---

# Make the answer length reach the answer

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-10) — 4/4 requirements ticked, merged in [#89](https://github.com/Maxxoto/nova-ai/pull/89); evidence in [`docs/evidence/2026-12-10/make-the-answer-length-count/`](../evidence/2026-12-10/make-the-answer-length-count/)
- **Refs:** `shell/src-tauri/src/settings.rs:186` (the field), `:243-245` (its
  normalisation), `:360-370` (`load` normalises before anyone reads it) ·
  `shell/ui/src/components/settings/SettingsWindow.tsx:1200-1214` (the control
  and the sentence beside it) · `shell/src-tauri/src/ask.rs:213`, `:228-235`
  (the params the voice ask sends), `:335` (`finish_ask` owns the app handle) ·
  `shell/src-tauri/src/brain.rs:81-90` (the params the typed ask sends) ·
  `shell/src-tauri/src/lib.rs:513-532` (the push-to-talk send that builds its
  own payload) ·
  `src/app/interfaces/sidecar/envelopes.py:62-74` (`AskParams`) ·
  `src/app/interfaces/sidecar/server.py:677-681` (the one sentence that decides
  length, hardcoded) · RFC-0007 §4 (the brain prompt the sidecar builds)

## 1. Problem

Settings offers a two-position switch for how long an answer is, and both
positions produce the same short answer.

```
$ sed -n '1200,1214p' shell/ui/src/components/settings/SettingsWindow.tsx
          <Row
            label="Answer length"
            help="Short by default. The panel offers more."
            side={
              <Segmented
                ariaLabel="Answer length"
                value={settings.answer_length}
                onChange={(next) => setField({ answer_length: next })}
                options={[
                  { value: "short", label: "Short" },
                  { value: "normal", label: "Normal" },
                ]}
              />
            }
          />
```

The value is real on the Rust side — it is a typed field with a default and a
normaliser that drops anything that is not `short` or `normal`:

```
$ sed -n '186p;242,245p;360,369p' shell/src-tauri/src/settings.rs
    pub answer_length: String,
    pub fn normalize(&mut self) {
        if !matches!(self.answer_length.as_str(), "short" | "normal") {
            self.answer_length = default_answer_length();
        }
pub fn load(app: &tauri::AppHandle) -> Settings {
    let mut settings = match settings_path(app) {
        Ok(path) => match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_default(),
            Err(_) => Settings::default(),
        },
        Err(_) => Settings::default(),
    };
    settings.normalize();
```

Nothing in the shell reads it after `load` returns it:

```
$ grep -rn "answer_length" shell/src-tauri/src/ --include=*.rs | grep -v "src/settings.rs"
$ echo $?
1
```

Every other preference in that file except `default_scope` has a consumer, so
these two are the exceptions and not the house style: `read_aloud` gates the
read-aloud (`tts.rs:147`), `offline` and `pause_captures` are the tray checks,
`quota_gb` and `retention_days` become the store's policy. `default_scope` is
the other unread control — out of scope below — and the table counts it at zero
alongside `answer_length`.

```
$ for f in read_aloud offline quota_gb answer_length default_scope; do
    printf '%-14s %s\n' "$f" "$(grep -rn "\b$f\b" shell/src-tauri/src/ \
      | grep -v 'src/settings.rs' | wc -l | tr -d ' ')"
  done
read_aloud     1
offline        33
quota_gb       2
answer_length  0
default_scope  0
```

The three places that send a question all build their payload without it.
Two go through a params helper:

```
$ sed -n '228,235p' shell/src-tauri/src/ask.rs
pub fn ask_params_with_selection(transcript: &str, selection: Option<&str>) -> Value {
    let capture_ids: Vec<String> = current_capture().map(|c| vec![c.id]).unwrap_or_default();
    let mut params = json!({ "transcript": transcript, "capture_ids": capture_ids });
    if let Some(selection) = selection {
        params["selection"] = json!(selection);
    }
    params
}
$ sed -n '81,90p' shell/src-tauri/src/brain.rs
pub fn session_ask(
    brain: tauri::State<BrainLink>,
    transcript: String,
    capture_ids: Vec<String>,
) -> Result<(), String> {
    brain.send(
        "session.ask",
        json!({ "transcript": transcript, "capture_ids": capture_ids }),
    )
}
```

The third builds its payload inline — the push-to-talk hotkey path in `lib.rs`:

```
$ grep -rn '"session.ask"' shell/src-tauri/src --include=*.rs
shell/src-tauri/src/ask.rs:375:            if let Err(e) = brain.send("session.ask", ask_params(&transcript)) {
shell/src-tauri/src/supervisor.rs:184:    } else if request.method == "session.ask" {
shell/src-tauri/src/supervisor.rs:205:    let ask_id = sidecar.request("session.ask", &params.to_string()).await;
shell/src-tauri/src/lib.rs:529:                "session.ask",
shell/src-tauri/src/brain.rs:87:        "session.ask",
shell/src-tauri/src/brain.rs:105:            link.send("session.ask", json!({})),
shell/src-tauri/src/brain.rs:114:        assert!(link.send("session.ask", json!({"transcript": "hi"})).is_ok());
shell/src-tauri/src/brain.rs:118:        assert_eq!(request.method, "session.ask");
$ sed -n '526,532p' shell/src-tauri/src/lib.rs
            use tauri::Manager;
            let brain = handle.state::<brain::BrainLink>();
            let _ = brain.send(
                "session.ask",
                serde_json::json!({ "transcript": transcript, "capture_ids": [] }),
            );
            panel::show(&handle);
```

(`supervisor.rs` re-emits the method for the sidecar, and the remaining `brain.rs`
hits are unit tests — the three framing sites are `ask.rs:375`, `brain.rs:87` and
`lib.rs:529`.)

The inline site also sends `capture_ids: []` where the helper would resolve the
panel's current capture. Whether a hotkey ask should inherit that scope is a
product question of its own (§5), so this PRD adds only the length on that path
and leaves the payload's scope exactly as it is.

The brain accepts no such field and writes length into the prompt as one fixed
adjective:

```
$ sed -n '71,74p' src/app/interfaces/sidecar/envelopes.py
    transcript: str = Field(min_length=1)
    capture_ids: list[str] = Field(default_factory=list)
    mode: Literal["ask", "save"] = "ask"
    selection: str | None = None
$ sed -n '677,681p' src/app/interfaces/sidecar/server.py
        system = (
            "You are Ruoxi, a concise zh/en study companion. "
            "Answer in the user's language; when a screenshot is attached, "
            "read it and answer about what matters in it."
        )
$ grep -rn "answer_length" src/ --include=*.py
$ echo $?
1
```

The second half of that sentence is false too: the panel has no way to offer
more. Its answer actions are copy, insert and retry, and nothing in it expands
an answer.

```
$ grep -rn "offers more" shell/ui/src | wc -l
       1
$ grep -rniE "expand|more detail|longer" shell/ui/src/components/panel/ | wc -l
       1
$ grep -rniE "expand|more detail|longer" shell/ui/src/components/panel/
shell/ui/src/components/panel/MiniMark.tsx:40:     handler here turned every drag of the mark into an expand. */
```

(The two hits are the settings sentence itself and a comment about dragging the
mini mark — neither is an answer affordance.)

**What it costs.** The panel is where an answer is read, and it is small: the
person who wants the reasons and the steps moves the switch to Normal, asks the
same question again, and gets the same one or two sentences back — with no
error, no tray line and no log to say the switch did nothing. The question the
setting exists to answer ("why did that fail?", "which of these should I pick?")
is the one where a single sentence is not enough, and the only recovery is to
retype the question as a request for detail. The caption then makes it worse by
pointing at an affordance the panel does not have, so the person looking for the
rest has a sentence telling them it is somewhere it is not.

## 2. Solution

Carry the setting end to end and let the length be stated in exactly one place.
`AskParams` gains `answer_length` (`short` | `normal`, default `short`, an
unrecognised value reads as `short` so an older shell or a hand-written request
can never fail an ask). The shell adds it in one pure helper,
`ask::with_answer_length(params, length)`, which takes the params a site already
builds and sets `answer_length` on them — it never touches `capture_ids`. All
three send sites pass their **existing** payload through it: `ask::finish_ask`
for the voice ask (`ask_params`), `brain::session_ask` for the typed one, and the
push-to-talk path in `lib.rs` (`run_ptt_transcription`), which keeps its inline
`capture_ids: []` exactly as it is today (§5). Each site reads
`settings::load(app).answer_length` and passes it. `brain::session_ask` gains an
`app: tauri::AppHandle` argument to reach `settings::load` (Tauri injects it,
so the `invoke("session_ask", …)` contract from the WebView is unchanged), and
the push-to-talk call site already holds a `handle` to pass. The sidecar appends
one length line to the system prompt per value, and the base prompt stops
asserting "concise" so two sentences never disagree about the same thing. That
system prompt is the sidecar's one `_build_messages`, shared by `mode: "ask"`
and `mode: "save"` — `mode` is declared in `AskParams` but read by nothing:
`grep -rnE '\bmode\b' src/ --include=*.py` returns only that declaration
(`envelopes.py:73`) and unrelated uses (`mode="json"`, `os.chmod(..., mode)`, a
log string), and no `params.mode`, `params.get("mode")` or destructured read
exists. The length line is therefore a property of the prompt builder, not of a
mode; this PRD does not change save behaviour, and only the ask path is sent
today. The Settings caption is corrected to describe what the control does.

| Rejected | Reason |
| --- | --- |
| Put the length in the user turn ("answer in a paragraph") instead of the system prompt | It is a standing instruction, not part of the question: written into the user message it is recorded in the session history and every later turn inherits a request the person made once |
| A `config.answer_length` RPC or a `RUOXI_ANSWER_LENGTH` env var for the sidecar | The supervisor injects env once at spawn (`supervisor.rs`), so a flipped switch would need a sidecar restart to take effect — the same class of defect, delayed; the ask is where `selection` already travels, and length belongs beside it |
| Pass it from the UI on every `invoke("session_ask", …)` | The WebView stays presentational and the shell already frames `capture_ids` and `selection`; the voice ask path (`finish_ask`) never goes through the UI at all, so it would keep the old behaviour |
| Keep "concise" in the base prompt and append the `normal` line only | Two sentences that disagree; a model follows the shorter, which is the defect this PRD removes — the length has to be stated once |
| Enforce the length with a token cap or a truncation | A hard cap cuts mid-sentence and reads as a broken answer; the setting is a request to the model, and the model already stops when the answer is complete |
| Add the missing "More" affordance to the panel in this PRD | A second ask with its own state, placement and copy — a `ui` PRD; this one only stops the caption claiming it exists |
| Leave the caption alone | It would still send the person looking for an affordance nobody built, which is the second half of the defect rather than a separate one |

## Northstar

- **Metric:** Count of the feature's six shipped checks that hold: settings keep
  `normal` and reset an unknown stored value to `short`; every ask route — the
  typed `session.ask`, the shared voiced ask used by the voice button and
  push-to-talk — carries the setting through the one helper; a moved switch
  reaches the next ask with no relaunch; the brain asks `normal` for the reasons
  or steps in a short paragraph; `short` is the default and unknown falls back
  to it, with length stated exactly once and no fixed `concise`; and Settings
  ships the wired Answer length control with its committed screenshot
- **Command:** `bash scripts/northstar/make-the-answer-length-count.sh` → one
  number on stdout, exit 0 only at the target (anchors itself to the repo root
  and prints `0` with a non-zero status if it cannot find it; runs each Rust test
  by exact name from `cargo test --lib -- --list`, runs each sidecar pytest by
  node id, runs the route-level Rust tests and the Settings control's Playwright
  test, pins the `lib.rs` voiced-ask helper call and the push-to-talk
  `session.ask` send, and checks the screenshot reference; a failed leg names
  itself and its diagnostics on stderr. The offline bootstrap installs
  `shell/ui/node_modules` from the local pnpm store only; a fresh machine still
  needs Playwright's browser binaries cached, or leg 6 fails with metric 5 and
  exit 1)
- **Target:** 6
- **Last measured:** 6 — 2026-12-22

## 3. Requirements

- [x] R1 — When the shell frames a `session.ask`, from any of the three send
  sites (the typed command, the voice ask, and the push-to-talk hotkey path in
  `lib.rs`), the params shall carry the answer length that `settings::load`
  returned, and a stored value that is neither `short` nor `normal` shall leave
  as `short` — never as the stored string.
  - Serves: a stored preference no code reads.
  - Gate: `cd shell/src-tauri && cargo test --lib answer_length 2>&1 | grep -qE 'test result: ok\. [1-9][0-9]* passed' && for f in src/ask.rs src/brain.rs src/lib.rs; do grep -q 'with_answer_length' "$f" || exit 1; done` → `test result: ok. 2 passed`, then exit 0
  · evidence: docs/evidence/2026-12-10/make-the-answer-length-count/R1.md
- [x] R2 — When the brain builds the messages for an ask, the system prompt
  shall state the answer length exactly once: `normal` asks for the answer plus
  the reasons or steps that matter in up to a short paragraph, `short` (the
  default, and every unrecognised value) asks for one or two sentences, and the
  base prompt shall no longer assert a length of its own.
  - Serves: every answer is short whatever the switch says.
  - Gate: `uv run pytest -q tests/unit/test_sidecar.py -k answer_length` → `3 passed`
  · evidence: docs/evidence/2026-12-10/make-the-answer-length-count/R2.md
- [x] R3 — When Settings draws the Answer length control, the help line shall
  describe what the switch does and shall not name an affordance the panel does
  not have.
  - Serves: a caption that sends the person looking for something that is not there.
  - Gate: `grep -c 'Short answers unless you pick Normal.' shell/ui/src/components/settings/SettingsWindow.tsx && ! grep -q 'The panel offers more' shell/ui/src/components/settings/SettingsWindow.tsx` → `1`, then exit 0
  · evidence: docs/evidence/2026-12-10/make-the-answer-length-count/R3.md
- [x] R4 — The PRD shall show the Settings section this change rewrites.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/make-the-answer-length-count/ui-answer-length.png` → exit 0
  · evidence: docs/evidence/2026-12-10/make-the-answer-length-count/R4.md

### Baseline gate

Every requirement also satisfies `bash ~/.orca/automations/nova-ai-loop/gate.sh`
printing `GATE: PASS`. R1's own build command is named in its gate
(`cargo test --lib`); R3 and R4 touch the UI build, so the run that lands them
also builds it: `pnpm --dir shell/ui build`.

## 4. Visual

![The Voice and answers section of Settings with Answer length set to Normal and the corrected help line](docs/evidence/2026-12-10/make-the-answer-length-count/ui-answer-length.png)

The embed uses the repo-root `docs/…` form, and the tradeoff is real: the loop's
`prd-check` (`features.py:92`) only accepts an image path that starts with
`docs/`, so `../evidence/…` fails it — but GitHub's file view resolves a
relative link from `docs/prd/`, so this image 404s when the PRD is read there.
It renders in the pull request body, which resolves from the repo root, and R4's
`Gate:` asserts the same path from the root. Broken in the file view, rendered
in the PR body, required by `prd-check` is the honest summary: the form is
pinned by the harness, and changing that regex is harness work, not this PRD.

The section is `#voice` in the Settings window (`SettingsWindow.tsx:1168`). The
image shows the Answer length control with `Normal` selected and the help line
R3 writes, so the review reads the sentence the person reads. Captured from the
shipping UI once R3 lands, with the browser driven at `?view=settings` and the
selection chosen by the group:

```
pnpm --dir shell/ui dev
node shell/ui/scripts/capture-design-screens.mjs --only answer-length \
  --out docs/evidence/2026-12-10/make-the-answer-length-count
```

`--only answer-length` is a new group in that script, beside `meeting` and
`notice`: it shoots `#voice` in the dawn theme at `SETTINGS_SIZE`.

## 5. Out of scope

- `default_scope` — the other control in Settings with no reader (the table in
  §1). What an unboxed push-to-talk should capture is a product decision
  (capture at all? which display? which window?) and it is its own PRD.
- The push-to-talk payload's empty `capture_ids`
  (`lib.rs::run_ptt_transcription`): whether a hotkey ask should inherit the
  panel's current capture is a product question of its own, so this PRD adds
  only the length there and leaves the scope as it is. R1 asserts the length on
  that path, nothing else.
- A "More" / expand affordance in the panel: a second ask with its own state and
  placement. This PRD only stops the caption claiming one exists.
- Per-ask length control in the panel, or a length override stored per session.
- A hard token budget or server-side truncation of a long answer.
- The `mode: "save"` path of `AskParams`: it shares the sidecar's one
  `_build_messages`, and no code reads `mode` — `grep -rnE '\bmode\b' src/
  --include=*.py` finds only the declaration (`envelopes.py:73`) and unrelated
  uses, with no `params.get("mode")` or destructured read — so the length line
  reaches it by construction; this PRD neither sends a save ask nor gives it a
  length of its own.
- Streaming behaviour, the tool budget, and the prompt's other layers (memory,
  capture block, episodic window) — unchanged.

## 6. History

- 2026-12-10 — PRD written. Found by reading the Settings window against the
  Rust that consumes it: `answer_length` is stored, normalised, and read by
  nothing.
- 2026-12-10 — Answered `nova-ruoxi`'s review on PR #78: §1 names the third
  send site (`lib.rs::run_ptt_transcription`) and `default_scope` as the other
  unread control, R1 covers all three files, §2 names the `AppHandle` that
  `session_ask` gains plus the `mode: "save"` sharing, and §4 records that the
  `## Visual` embed keeps the repo-root `docs/…` form `prd-check` requires.
- 2026-12-10 — Answered the second review on PR #78: §2 names
  `ask::with_answer_length` as a params-only helper and §1/§5 descope the
  push-to-talk capture scope (it keeps `capture_ids: []`), R1's gate greps
  `settings::load` + `.answer_length` per send site and asserts the test count
  instead of tailing the output, §4 states the image tradeoff plainly, and the
  "nothing reads `mode`" claim is backed by a wider grep.
- 2026-12-10 — R4 done: the `answer-length` group in
  `shell/ui/scripts/capture-design-screens.mjs` shoots the shipping `#voice`
  section in the dawn theme with `Normal` seeded through the invoke boundary,
  and `ui-answer-length.png` is committed beside `R4.md`. All four boxes are
  ticked.

- 2026-12-10 — R1 landed: `ask::with_answer_length` adds the setting to the
  payload each site already builds, and the typed, voice and push-to-talk sends
  all read `settings::load(...).answer_length`; an unknown stored value leaves
  as `short`. Evidence: `docs/evidence/2026-12-10/make-the-answer-length-count/R1.md`.
- 2026-12-10 — R2 landed: `AskParams` carries `answer_length` with one reader,
  `AskParams.length`, which maps every unrecognised value to `short`, and
  `_build_messages` appends exactly one of `_ANSWER_LENGTH_LINES` while the base
  sentence drops `concise`. Evidence:
  `docs/evidence/2026-12-10/make-the-answer-length-count/R2.md`.
- 2026-12-10 — R3 landed: the **Answer length** help line becomes `Short
  answers unless you pick Normal.`, dropping the false claim that the panel
  offers more. Evidence:
  `docs/evidence/2026-12-10/make-the-answer-length-count/R3.md`.
- 2026-12-10 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-16 — northstar job: the metric counts the six shipped answer-length
  guarantees (settings persistence and normalisation, all ask routes, ask-time
  read, the normal prompt, the short default and one length line, the wired
  Settings control and screenshot); ran the command on this Mac and measured `6`
  against the target `6`.
- 2026-12-20 — measure job: re-ran the northstar command on this Mac and
  measured `6` against the target `6`; audited the Answer length control's
  user-visible path (Short/Normal wired to `set_settings`, saved state restored
  on reopen, and read by every ask route at ask time) and found no dead control
  or friction, so no code change. Evidence:
  `docs/evidence/2026-12-20/make-the-answer-length-count/northstar.md`.
- 2026-12-20 — answered `nova-ruoxi`'s review on PR #207: the northstar script
  now runs behavioural tests for the typed and shared voiced ask routes and the
  Settings Answer length control (Playwright) instead of fixed-string wiring
  greps, runs each Rust test with `--exact`, anchors the pytest pass count and
  avoids `grep -q` pipes under `pipefail`; the "no fixed `concise`" clause is
  pinned by `test_answer_length_appears_exactly_once`.
- 2026-12-22 — measure job: re-ran the northstar command on this Mac and
  measured `6` against the target `6`; audited the Answer length control's
  user-visible path (Short/Normal wired to `set_settings`, saved value
  restored on reopen, and read by every ask route at ask time) and found no
  dead control or friction, so no code change. Evidence:
  `docs/evidence/2026-12-22/make-the-answer-length-count/northstar.md`.
- 2026-12-23 — answered `nova-ruoxi`'s review on PR #245: leg 2 restores the
  `lib.rs` call-site pin (`ask::voiced_ask(` and the `session.ask` send) so a
  route bypassing the one helper drops the metric; the PRD command notes the
  offline bootstrap covers `node_modules` but not Playwright's browser binaries.
  `test_answer_length_appears_exactly_once` already pins the no-`concise`
  clause; the reporter-glyph check and screenshot freshness note were left as
  written.
