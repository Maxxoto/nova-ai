---
feature: honour-the-pause-switch
branch: feat/honour-the-pause-switch
base: stage
rfc: docs/rfc/RFC-0017-honour-the-pause-switch.md
surface: shell
visual: true
order: 215
depends: []
---

# Honour the pause switch

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** `shell/src-tauri/src/tray.rs:366-375` (the checkbox), `:244` (the glyph
  `refresh_icon` swaps to), `:485-492` (the flip and its `settings:changed`) ·
  `shell/src-tauri/src/lib.rs:423-438` (the capture worker's settings read and its three
  grabs), `:569-577` (the unboxed ask's own grab) · `shell/src-tauri/src/overlay.rs:289-291`
  (the overlay's IPC open), `:334-353` (the region commit's `capture_image`), `:404-405` (the
  settings read that does not ask about pause) · `shell/src-tauri/src/ask.rs:196-227`
  (`take_unboxed_capture`), `:233-240` (`UnboxedAsk`) ·
  `shell/src-tauri/src/meeting_capture.rs:335-341` (`meeting_start`, no pause check) ·
  `shell/src-tauri/src/meeting_notice.rs:156-185` (`NoticeHold` and its words), `:400` (the
  prompt held while paused) · `shell/ui/src/components/panel/ContextRow.tsx:1-20` (the only
  context line the panel draws) · `docs/DESIGN.md:282-283` (the paused state's contract),
  `:274-282` (the tray menu), `:502-503` · RFC-0009 §4.5 (`:96-104`), RFC-0003 §4.7 (`:128-136`)
  · RFC-0017 (this PRD's decision)

## 1. Problem

The app ships a **Pause Captures** switch that does not pause captures. The switch is one tray
click, it persists `pause_captures`, and it swaps the tray glyph to the paused variant
(`tray.rs:366-375`, `:244`). Nothing else reads it. The privacy contract it is meant to keep is
written twice:

> - This RFC adds the **privacy UX contract**: onboarding states plainly what
>   is stored, where, and how to purge; "delete all captures" also sweeps
>   memory `source_refs` to `[deleted capture]` (RFC-0006); pause-capture is
>   one tray click and visually obvious (no quiet capture while paused).
> — `docs/rfc/RFC-0009-privacy-offline.md:98-103`

> - User controls: delete-all, delete-day, pause captures (tray), pin/unpin.
> — `docs/rfc/RFC-0003-screen-capture.md:134`

And the design says what the person should see:

> `capture-paused-state:`
> `  rule: "visually obvious the whole time captures are paused (RFC-0009 §4.5) — tray icon`
> `  variant + persistent 'captures paused' chip in panel chrome; capture hotkeys show a`
> `  one-line dimmed overlay note instead of silently doing nothing"`
> — `docs/DESIGN.md:282-283`

Today the switch's whole effect is the glyph, plus the meeting **prompt** declining to offer:

```
$ grep -rn pause_captures shell/src-tauri/src | grep -v settings.rs
shell/src-tauri/src/tray.rs:244:    apply_variant(app, state_variant(current.pause_captures));
shell/src-tauri/src/tray.rs:370:        "pause_captures",
shell/src-tauri/src/tray.rs:373:        current.pause_captures,
shell/src-tauri/src/tray.rs:485:            "pause_captures" => {
shell/src-tauri/src/tray.rs:487:                s.pause_captures = !s.pause_captures;
shell/src-tauri/src/meeting_notice.rs:157:    /// Tray → **Pause Captures** (`settings.pause_captures`).
shell/src-tauri/src/meeting_notice.rs:400:            let hold = NoticeHold::of(settings.pause_captures, settings.offline);
shell/src-tauri/src/meeting_notice.rs:1001:            NoticeHold::of(fresh.pause_captures, fresh.offline),
```

Every path that takes a picture loads the same settings struct and asks it for something else.
The capture worker, which serves all three hotkeys and all three tray capture items:

```
$ sed -n '423,440p' shell/src-tauri/src/lib.rs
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
```

The unboxed push-to-talk ask, which captures on its own plan:

```
$ sed -n '566,578p' shell/src-tauri/src/lib.rs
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
```

The region drag, whose commit reads settings for the retention policy alone and then grabs the
display:

```
$ sed -n '402,407p' shell/src-tauri/src/overlay.rs
    // A region capture is an insert like any other: it trims to the retention
    // policy the person configured, read now rather than at app start.
    store.set_policy(crate::settings::load(app).retention_policy());
    let crate::capture_store::InsertOutcome { record, trimmed, .. } = store
        .insert(&crate::capture::to_new_capture(captured))
        .map_err(|e| e.to_string())?;
```

And a meeting, which the prompt will not offer while paused (`meeting_notice.rs:400`) but which
the tray's own item starts anyway:

```
$ sed -n '335,341p' shell/src-tauri/src/meeting_capture.rs
pub fn meeting_start(
    app: tauri::AppHandle,
    title: Option<String>,
) -> std::result::Result<MeetingState, String> {
    if meeting_recorder::is_recording() {
        return Err("a meeting is already recording".to_string());
    }
```

The panel has never heard of the state the design says is visible the whole time. Its own
components contain no paused state, and the only mentions in the window are the Settings row
that writes the flag, the tray glyph catalogue, and two dev-board captions:

```
$ grep -rn "pause" shell/ui/src/components/panel shell/ui/src/components/overlay
(no output, exit 1)
$ grep -rln --include=*.ts --include=*.tsx "pause" shell/ui/src
shell/ui/src/App.tsx
shell/ui/src/tray-icons/index.ts
shell/ui/src/components/settings/SettingsWindow.tsx
```

The finding is not new; a merged PRD already wrote it out of its own scope as its own feature:

> That the ask's capture is exempted from the tray's **Pause Captures** — today no capture
> path consults it (`grep -rn pause_captures shell/src-tauri/src | grep -v settings.rs` reaches
> only the tray icon and the meeting prompt), which is a defect of the pause switch and its own
> PRD; this one does not add a second meaning to that switch.
> — `docs/prd/honour-the-default-scope.md:286-289`

**What it costs.** A person pauses *because something confidential is on screen* — a payslip, a
patient record, a password manager. The tray then says paused while the window is grabbed,
hashed, written as a PNG and indexed; an ask can carry that frame to the configured model
endpoint, which is the egress RFC-0009 §4.5 exists to bound. There is no surface that says the
capture happened, and no chip that says the switch is on when the person comes back to the
panel. A control the app advertises as a privacy switch is decoration, and the next reviewer
who reads RFC-0009 §4.5 cannot tell that from the document.

## 2. Solution

Make the switch the gate every capture path goes through: one function reads it, hands back a
value only an unpaused switch can produce, and every function that takes a bitmap requires
that value, so a capture route cannot compile without asking. A gesture refused while paused
writes nothing, sends nothing and says why in one line above every window, in the words the
switch already uses; an unboxed ask still sends its question but without a picture, and the
panel says the picture was skipped rather than drawing a context row for a capture that does
not exist; a meeting does not open the microphone; and while the switch is on the panel names
the state for as long as it is on. RFC-0017 carries the mechanism — the token, the four gated
producers, the worker seam, the note's window rules, and the one spelling of the reason.

| Rejected | Reason |
| --- | --- |
| Pass a `paused: bool` to each capture function | A reminder, not a guarantee: the next route passes `false` and compiles; the token makes the omission a compile error |
| Unregister the capture hotkeys while paused | The tray items, the region IPC and the ask route bypass the shortcut registry, so three of the eight gestures keep capturing; a re-registration failure on resume costs the person their hotkeys |
| Refuse the whole ask while paused | Turns a capture switch into an assistant switch; RFC-0009 §4.5 pauses capture, and words without a picture are still an answer |
| Hide the capture controls while paused | The UI is not the writer — the tray, the hotkeys and the ask route are outside the window |
| Keep the tray tooltip as the only word | It is overwritten by the next capture (`lib.rs:464`, `:217`; the finding at `notice-the-trim-in-the-tray.md:110`) and needs a hover; `DESIGN.md:282-283` asks for a note and a chip |
| Cancel a capture already in flight when the switch flips | Tearing down an overlay a person is drawing in is worse than refusing the frame; the commit asks the gate, which is the moment the bitmap exists |
| A second switch, or a "pause until" timer | One switch, one meaning; a timer is a schedule nobody asked for and a state the design does not have |

## Northstar

- **Metric:** Count of the feature's seven shipped guarantees that hold: no bitmap producer skips the pause gate, a paused gesture writes nothing and raises one note, the refusal note never takes the keyboard, a paused ask keeps its words and drops its picture, a paused meeting is refused before the microphone, the panel and mini mark show the saved switch on first paint and follow a flip without a restart, and the shipped paused-panel screenshot exists in the PRD
- **Command:** `(n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; if [ ! -d shell/ui/node_modules ]; then pnpm --dir shell/ui install --offline --frozen-lockfile >/dev/null 2>&1; fi; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf "honour-the-pause-switch northstar: cargo test --list failed, so no rust leg ran\n" >&2; t(){ printf "%s\n" "$list" | grep -qx "$1: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$1") && printf "%s\n" "$out" | grep -q "test result: ok\. 1 passed; 0 failed"; }; if t capture::tests::no_producer_takes_a_bitmap_without_the_gate; then n=$((n+1)); else printf "honour-the-pause-switch northstar leg failed: no bitmap producer skips the pause gate\n" >&2; fi; if t capture_gate::tests::a_paused_gesture_writes_nothing_and_says_so; then n=$((n+1)); else printf "honour-the-pause-switch northstar leg failed: paused gesture writes nothing and says so\n" >&2; fi; if t capture_gate::tests::one_note_never_takes_the_keyboard; then n=$((n+1)); else printf "honour-the-pause-switch northstar leg failed: refusal note never takes the keyboard\n" >&2; fi; if t ask::tests::a_paused_ask_keeps_its_words_and_loses_the_picture; then n=$((n+1)); else printf "honour-the-pause-switch northstar leg failed: paused ask keeps words and drops picture\n" >&2; fi; if t meeting_capture::tests::a_paused_meeting_is_refused_before_the_microphone; then n=$((n+1)); else printf "honour-the-pause-switch northstar leg failed: paused meeting refused before microphone\n" >&2; fi; if out="$(cd shell/ui && pnpm exec playwright test e2e/paused.spec.ts 2>&1)" && printf "%s\n" "$out" | grep -F "✓" | grep -F "the panel header shows the saved pause on first paint and follows the tray toggle" >/dev/null && printf "%s\n" "$out" | grep -F "✓" | grep -F "the mini mark names the pause in its state line and tooltip" >/dev/null; then n=$((n+1)); else printf "honour-the-pause-switch northstar leg failed: paused panel and mini mark spec\n%s\n" "$out" >&2; fi; if test -s docs/evidence/2026-12-15/honour-the-pause-switch/ui-captures-paused.png && grep -qF "](docs/evidence/2026-12-15/honour-the-pause-switch/ui-captures-paused.png)" docs/prd/honour-the-pause-switch.md; then n=$((n+1)); else printf "honour-the-pause-switch northstar leg failed: shipped paused screenshot\n" >&2; fi; echo "$n"; test "$n" -eq 7)` → one number on stdout, exit 0 only at the target (runs in a subshell so a missing root cannot exit the caller's shell, anchors itself to the repo root and prints `0` with a non-zero status if it cannot find it; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output; the UI leg requires both named paused-panel tests to be checked ✓; a leg that fails is named on stderr, and a `--list` step that fails is named once)
- **Target:** 7
- **Last measured:** 7 — 2026-12-24

## 3. Requirements

- [x] R1 — The shell shall expose one gate that reads the capture switch and returns a value
  only an unpaused switch can produce, shall require that value from every function that takes
  a bitmap — window, fullscreen, the system region picker, and the overlay's own commit — and
  shall require it from the overlay's open as well, so a paused drag never begins; the gate
  shall be read at the gesture, never at app start, and a source-level guard shall fail the
  build's tests when a later capture producer is written without it.
  - Serves: a switch no capture path consults.
  - Gate: `cd shell/src-tauri && cargo test --lib capture::tests::no_producer_takes_a_bitmap_without_the_gate` → `1 passed` · evidence: docs/evidence/2026-12-11/honour-the-pause-switch/R1.md
- [x] R2 — While the switch is on, each of the shell's capture gestures — the three capture
  hotkeys, the three tray capture items, and a region drag — shall write no capture row, no
  PNG and no index entry, shall send no `panel:capture` event, and shall raise exactly one
  note naming the switch; the same gestures with the switch off shall behave exactly as they
  do today.
  - Serves: a paused app that still records the screen.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_gate::tests::a_paused_gesture_writes_nothing_and_says_so` → `1 passed` · evidence: docs/evidence/2026-12-11/honour-the-pause-switch/R2.md
- [x] R3 — The refusal note shall be one line above every window, in the words the switch
  already uses, and shall take no keyboard focus, join a full-screen app's Space, re-use one
  window rather than stacking a second note, and disappear without a click.
  - Serves: a hotkey that silently does nothing while the switch is on.
  - Gate: `cd shell/src-tauri && cargo test --lib capture_gate::tests::one_note_never_takes_the_keyboard` → `1 passed` · evidence: docs/evidence/2026-12-15/honour-the-pause-switch/R3.md
- [x] R4 — While the switch is on, an unboxed push-to-talk ask shall still send its question
  and shall carry no capture — no bitmap, no store row, no `capture_ids` — and the shell shall
  tell the panel the picture was skipped and why, so the panel names the pause instead of
  drawing a context row for a capture that was not taken.
  - Serves: an answer that reads as if it saw a screen nobody let it see.
  - Gate: `cd shell/src-tauri && cargo test --lib ask::tests::a_paused_ask_keeps_its_words_and_loses_the_picture` → `1 passed` · evidence: docs/evidence/2026-12-15/honour-the-pause-switch/R4.md
- [x] R5 — While the switch is on, every route into `meeting_start` shall refuse before the
  microphone or the system-audio tap is opened, and shall return the switch's own words as the
  reason, which the tray already shows on its line.
  - Serves: a recording that starts while the app says captures are paused.
  - Gate: `cd shell/src-tauri && cargo test --lib meeting_capture::tests::a_paused_meeting_is_refused_before_the_microphone` → `1 passed` · evidence: docs/evidence/2026-12-15/honour-the-pause-switch/R5.md
- [x] R6 — While the switch is on, the panel shall carry a persistent `captures paused` chip in
  its header and the same words in the mini mark's own state line, shall show it from the
  saved settings at first paint, and shall show or clear it from the `settings:changed` event
  the window already reads, so a flip applies without a restart.
  - Serves: a paused state that is obvious nowhere but the tray glyph.
  - Gate: `cd shell/ui && pnpm exec playwright test e2e/paused.spec.ts` → `2 passed` · evidence: docs/evidence/2026-12-15/honour-the-pause-switch/R6.md
- [x] R7 — The PRD shall show the paused state as it ships: the panel's chip and the skipped
  context line of an ask that was sent without a capture, beside the refusal note.
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-15/honour-the-pause-switch/ui-captures-paused.png` → exit 0 · evidence: docs/evidence/2026-12-15/honour-the-pause-switch/R7.md

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS` (the same commands are in `AGENTS.md` §4, runnable without the harness).
R1–R5 and R7 name `cargo test --lib` themselves, which the repository gate also runs through
`rust-gate.sh`; R6 names the UI's own Playwright build.

## 4. Visual

![The panel with its captures-paused chip and the skipped-context line of a paused ask, beside the one-line refusal note](docs/evidence/2026-12-15/honour-the-pause-switch/ui-captures-paused.png)

The shipping components in three states: the expanded panel with the chip in its header, the
panel answering an ask it could not scope ("no capture — captures are paused" in place of the
context row), and the refusal note a hotkey raises while the switch is on. Captured from the
view's own dev-QA state, the same way the `resting`, `meeting` and `default-scope` groups seed
a state a browser has no shell to produce:

```bash
pnpm --dir shell/ui dev
node shell/ui/scripts/capture-design-screens.mjs --only pause \
  --out docs/evidence/2026-12-15/honour-the-pause-switch
```

The image was captured on 2026-12-15 from the view's own dev-QA state after R1–R6 landed. The
`?pause=1` seed seeds the chip and drops the demo capture so the shipping `ResultPanel` draws
the skipped-context line, and the note is the shipping `CaptureNote` with the shell's own
refusal words. R7's `Gate:` and this embed moved to that dated path in the same commit that
added the image.

The behaviour behind the image is proved by R1–R6, because a browser has no capture switch, no
tray and no child process to refuse.

## 5. Out of scope

- Auto-capture (F-13) and its per-app list: not built, and the setting does not exist; when it
  lands it goes through R1's gate like every other producer.
- The brain-initiated `capture.take` tool (`RFC-0002:144`, `RFC-0008:62`): absent from the
  code, and deferred with its own consent question by `honour-the-default-scope.md:279-280`.
- Offline mode's meaning: a different flag with a different job (egress, not capture); pausing
  does not imply offline and offline does not imply paused.
- Cancelling a capture already in flight when the switch flips: the commit is refused (R2),
  the drag is not torn down.
- The tray menu's words, order and check state: `DESIGN.md:274-282` owns them, and
  `pause_captures` keeps its label and its checkbox.
- Retention, quota, pinning and trimming: their own PRDs; a capture that is never taken changes
  none of them.
- A Settings-window control for the switch: `DESIGN.md:502-503` says "one tray click", and a
  second front door to the same flag is its own decision.
- Windows/Linux producers: `capture.rs:339-351` are the stubs, and they take the token too.

## 6. History

- 2026-12-11 — PRD written, with RFC-0017. Found by chasing the deferral at
  `docs/prd/honour-the-default-scope.md:286-289`: `grep -rn pause_captures shell/src-tauri/src`
  reaches only the tray glyph, the tray item and the meeting prompt, while four bitmap
  producers and the meeting recorder never ask.
- 2026-12-11 — R1 landed: `capture::admit` returns `Admitted`, every producer and
  `overlay::start`/`commit` require it, and the source-level guard fails a new producer that
  does not. A paused gesture now writes nothing; the note it raises is R2's.
- 2026-12-11 — R2 landed: the capture worker's body is `capture_gate::handle_intent`, whose
  three seams (take, publish, note) are what the unit test observes over a temporary store. A
  paused gesture reaches neither the bitmap nor the panel and raises one note in the switch's
  words, in a new `capture-paused-note` window placed top-centre like the recording pill. The
  test is proved by mutation: with `admit` not reading the switch it fails with a stored
  capture. R3's own gate test and R7's screenshot are not part of this run.
- 2026-12-15 — R3 landed: the note is built unfocusable (`.focusable(false)`, not merely
  `.focused(false)`) and the reused-window path raises it through
  `panel::raise_above_fullscreen` instead of Tauri's `Window::show`, which on macOS made a
  second refused gesture key the note and steal the keyboard; `NoticeHold` now returns
  `PAUSED_WORDS` instead of its own literal. `one_note_never_takes_the_keyboard` pins the
  window rules, the one spelling, the single labelled window and the click-free dismissal,
  and failed on the old build and reuse paths before the fix.
- 2026-12-15 — R4 landed: `UnboxedAsk::skipped` carries `CaptureRefusal::Paused` while the
  switch is on; `unboxed_ask` refuses the capture before the source is reached and clears
  `capture_ids` even when a capture was held before the flip. The shell emits
  `panel:capture_skipped` with the switch's own words and the panel draws
  `no capture — captures are paused` in place of the context row.
- 2026-12-15 — R5 landed: `meeting_start` reads the saved capture switch at the gesture through
  `meeting_gate` and returns `captures are paused` before `MeetingRecorder::start` or the
  microphone/system-audio opener is reached, so every route into a meeting (the tray item and
  the meeting prompt's Record answer) is refused in the same words the tray line shows.
- 2026-12-15 — R6 landed: the panel reads `pause_captures` from `get_settings` and its
  `settings:changed` listener, painting a persistent `captures paused` chip in the header and
  the same words in the mini mark's state line and tooltip; `?pause=1` seeds the paused state
  and skipped-context line for the screenshot harness. `e2e/paused.spec.ts` pins both the
  first-paint read and the no-restart flip.
- 2026-12-15 — R7 landed: the `pause` capture group renders the shipping panel with its
  `captures paused` chip and skipped-context line beside the shipping refusal note, and the
  `?pause=1` seed stops supplying the demo capture so the skipped line is what the panel
  draws; the image is committed under `docs/evidence/2026-12-15/honour-the-pause-switch/`
  and R7's gate and embed moved to that dated path.
- 2026-12-24 — Northstar added and measured at 7/7: the five Rust gate tests
  (`capture::tests::no_producer_takes_a_bitmap_without_the_gate`,
  `capture_gate::tests::a_paused_gesture_writes_nothing_and_says_so`,
  `capture_gate::tests::one_note_never_takes_the_keyboard`,
  `ask::tests::a_paused_ask_keeps_its_words_and_loses_the_picture`,
  `meeting_capture::tests::a_paused_meeting_is_refused_before_the_microphone`) pass,
  both paused-panel Playwright tests pass, and the shipped `ui-captures-paused.png` is embedded.
