# RFC-0017 — A paused app takes no picture, and says so

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0009](RFC-0009-privacy-offline.md) (Privacy & Offline) — this RFC **amends**
  its §4.5 promise, "no quiet capture while paused" (`RFC-0009:101-103`), with the mechanism
  that keeps it; it also **amends** [RFC-0003](RFC-0003-screen-capture.md) §4.7's pause control
  (`RFC-0003:134`) — the control's effect, never its existence or its place in the menu
- **Relates to:** [RFC-0002](RFC-0002-platform-shell.md) (§4.2: the tray menu and its check
  state) · [RFC-0001](RFC-0001-desktop-companion.md) (the notice window shape R2 reuses, as
  `notice-a-meeting` already does) · [RFC-0004](RFC-0004-voice-input-stt.md) (the push-to-talk
  route that takes the ask's capture) · [RFC-0006](RFC-0006-memory-system.md) (unaffected: a
  capture that is never taken never becomes a citation)
- **Covers (PRD):** [`docs/prd/honour-the-pause-switch.md`](../prd/honour-the-pause-switch.md)
- **Measured on:** macOS 26.0.1 (25A362), Apple M4 — this tree at `origin/stage`,
  `cargo test --lib` for the shell, `pnpm exec playwright test` for the window
- **Milestone:** post-M3 — a repair to a promise the app already makes, ahead of every
  cosmetic item (§10)

---

## 1. Summary

The app ships a switch that says it stops captures, and no capture path reads it. The evidence
is one command, and the list it prints is the whole of the switch's effect:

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

Six of those eight lines are the tray item that flips the flag and the glyph that follows it;
the other two are the meeting **prompt**, which declines to *offer* while paused. Every path
that actually takes a picture reads the same settings struct and asks it for something else:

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

**The decision:** one gate — `capture::admit(&Settings)` — hands back a value that only an
unpaused switch can produce, and every function that takes a bitmap requires it. A refused
gesture writes nothing, sends nothing, and raises one line above every window in the words the
switch already uses. An unboxed ask still asks, without a picture, and says the picture was
skipped. A meeting does not open the microphone. The panel names the state for as long as it is
on.

## 2. Motivation

- **A person who paused still gets recorded.** The tray's **Pause Captures** check sets
  `pause_captures` and swaps the glyph (`tray.rs:366-375`, `:244`); the capture worker then
  reads the same settings and captures anyway (`lib.rs:426-438`). The window is grabbed, hashed,
  written as a PNG and indexed (`capture_store::CaptureStore::insert`) while the tray says the
  opposite.
- **A paused app can still send a screenshot to the endpoint.** The ask path attaches the
  capture as an image to the model request (`docs/ARCHITECTURE_SUMMARY.md:77-79`), and the
  unboxed push-to-talk route takes its own capture through the same two functions
  (`lib.rs:571-577`). RFC-0009's promise is about capture, and the capture is the egress.
- **The design says the state is obvious; the panel has never heard of it.** `DESIGN.md` pairs
  the tray glyph with "a persistent `captures paused` chip in panel chrome" and "a one-line
  dimmed overlay note" for a refused hotkey (`DESIGN.md:282-283`). The window has neither:

  ```
  $ grep -rn "pause" shell/ui/src/components/panel shell/ui/src/components/overlay
  (no output, exit 1)
  ```

  The only paused strings in the window are the tray glyph catalogue, the Settings row that
  writes the flag, and two dev-board captions (`App.tsx:786`, `:791`).
- **A region drag ignores the switch twice.** The overlay opens from the capture worker
  (`lib.rs:433`), and the commit that takes the display at native resolution is a separate IPC
  command (`overlay.rs:298-319`) that reads the settings for the retention policy and not for
  pause (`overlay.rs:404-405`).
- **A meeting starts while paused.** The prompt is held by the switch
  (`meeting_notice.rs:400`), but an explicit tray **Start Meeting** reaches
  `meeting_capture::meeting_start` (`meeting_capture.rs:335-341`), which opens the microphone
  with no pause check at all.
- **The deferral already has a name.** `honour-the-default-scope` found the same hole and wrote
  it out of its own scope as "a defect of the pause switch and its own PRD"
  (`docs/prd/honour-the-default-scope.md:286-289`). This is that PRD.
- **Who pays.** The person who paused *because* something confidential was on screen: the tray
  says paused, the PNG is on disk, and the answer's model call may carry the frame. Then the
  next reviewer, who reads RFC-0009 §4.5 and finds the switch is decoration.

## 3. Scope

### In

1. `capture::admit(&Settings) -> Result<Admitted, CaptureRefusal>` — the one gate, with
   `Admitted` constructible nowhere else, and `PAUSED_WORDS` as the one spelling of the reason.
2. Every bitmap producer gated: `capture_fullscreen`, `capture_window`,
   `capture_region_interactive`, and `overlay::commit`, plus the overlay's own open
   (`overlay::start`) so a paused drag never begins.
3. A source-level guard test that fails when a new `capture_*` producer or a second
   `monitor.capture_image()` call appears without the token, so the invariant survives this
   RFC's own author.
4. One worker seam (`capture_gate::handle_intent`) so a paused gesture is a unit test over a
   temporary store, not a manual click.
5. One note above every window on a refused gesture, reusing the `NoticeWindow` value the
   meeting pill already ships, one label, never the keyboard, auto-dismissed.
6. The ask route: `UnboxedAsk` carries why a capture was skipped; the shell emits it; the panel
   says it in place of the context row it would otherwise draw.
7. The meeting route: `meeting_start` refuses before `MeetingRecorder::start` and returns the
   same words.
8. The panel state: a `captures paused` chip in the expanded panel's header and the same words
   in the mini mark's state line, read from `get_settings` and updated by the existing
   `settings:changed` event.
9. The evidence image, captured from the shipping components through the panel's dev-QA state.

### Out

- **Auto-capture (F-13) and its per-app list.** Not built (`honour-the-default-scope` §5, and
  the setting does not exist); when it lands it must go through R1's gate like every producer.
- **The brain-initiated `capture.take` tool.** Promised at `RFC-0002:144` and `RFC-0008:62`,
  absent from the code; `honour-the-default-scope.md:279-280` defers it with its own consent
  question, and it inherits this gate when it is written.
- **Offline mode.** A different flag with a different job (egress, not capture); this RFC does
  not touch it, and pausing does not imply offline or the reverse.
- **Cancelling a capture already in flight.** The gate is read at the gesture; a drag that is
  already open is refused at its commit (R1), which is the moment the bitmap exists. Tearing
  down an overlay a person is drawing in is a worse answer than refusing the frame.
- **The tray menu's words, order and check state.** `DESIGN.md:274-282` owns them;
  `pause_captures` keeps its label and its checkbox.
- **Retention, quota, pinning and trimming.** Their own PRDs govern the store
  (`trim-the-capture-store`, `set-the-store-policy`, `pin-a-capture-against-the-trim`,
  `notice-the-trim-in-the-tray`); a capture that is never taken changes none of them.
- **Windows/Linux producers.** `capture.rs:339-351` are the stubs; they take the token too, so
  a future implementation cannot bypass it.

## 4. Detailed Design

### 4.1 What the system does today

| Moment | Today | Evidence |
| --- | --- | --- |
| the switch flips | flag saved, `settings:changed` emitted, glyph swapped | `tray.rs:485-492`, `:244` |
| a capture hotkey fires | intent queued, settings loaded for the retention policy, bitmap taken, row inserted, panel raised | `lib.rs:426-438` |
| a capture tray item fires | same worker, same path | `tray.rs:470-472` → `lib.rs:423-440` |
| a region drag commits | `monitor.capture_image()`, whole frame stored with the box marked | `overlay.rs:334-353`, `:404-408` |
| an unboxed ask plans a capture | `unboxed_capture(settings, held)` names the scope, `source(scope)` takes the bitmap | `ask.rs:196-227` |
| a meeting starts | `MeetingRecorder::start` before any settings read | `meeting_capture.rs:335-341` |
| the meeting prompt | held while paused, in the switch's own words | `meeting_notice.rs:167-184`, `:400` |

### 4.2 The decision

**One gate, one token, and every bitmap producer requires the token.**

| Option | Cost | Why rejected |
| --- | --- | --- |
| A `paused: bool` argument on each producer | one line per call site | a reminder, not a guarantee: the next call site passes `false` and compiles |
| Check the flag inside each producer | no new type | each producer re-reads settings on a worker thread and the region commit is a separate IPC with no handle convention; four copies of the rule drift |
| Unregister the capture hotkeys while paused | no code in the capture path | the tray items, the region IPC and the ask route do not go through the shortcut registry; a re-registration race on resume costs the person their hotkeys |
| Refuse the whole ask while paused | simpler | turns a capture switch into an assistant switch; RFC-0009 §4.5 pauses capture, and the panel's words are still useful without a picture |
| Hide the capture controls in the UI | no Rust change | the UI is not the writer; the tray, the hotkeys and the brain are all outside it |
| Keep the tray tooltip as the only word | cheapest | the tooltip is overwritten by the next capture (`lib.rs:464`, `:217`; the finding recorded at `notice-the-trim-in-the-tray.md:110`) and it needs a hover |
| A log line | cheapest | nobody reads logs, and the person is looking at the screen |

The token is a zero-sized struct with a private field:

```rust
// shell/src-tauri/src/capture.rs
pub struct Admitted(());
pub enum CaptureRefusal { Paused }
pub const PAUSED_WORDS: &str = "captures are paused";

pub fn admit(settings: &Settings) -> Result<Admitted, CaptureRefusal> {
    if settings.pause_captures { Err(CaptureRefusal::Paused) } else { Ok(Admitted(())) }
}
```

and the four producers take `&Admitted` as their first argument
(`capture.rs:218`, `:245`, `:274`, `overlay.rs:334`). `overlay::start` takes one too, read by
the two routes that open the box (`lib.rs:433`, `overlay.rs:289`). Freshness is the existing
per-gesture `settings::load` (`lib.rs:426`, `:569`, `overlay.rs:404`): a token is created at
the gesture and never stored, and debug builds of `admit` panic-free but `#[must_use]`.

The guard against a *future* producer is a test, not a hope: it reads
`include_str!("capture.rs")` and `include_str!("overlay.rs")`, finds every `pub fn capture_*`
and every `capture_image()` call, and fails unless each one is inside a function whose
signature carries `Admitted`.

### 4.3 Measurement protocol

No performance claim is made, so the measurement is a count and it is manual:

- On the named machine, with the app built `--release`, set `pause_captures` on. For each of
  the nine gestures — `Alt+Shift+R`, `Alt+Shift+W`, `Alt+Shift+F`, the three tray capture
  items, a region drag, an unboxed push-to-talk ask, and a tray **Start Meeting** — press it
  ten times, with `capture_store_stats` read before and after, and record the count and the
  number of notes raised.
- Pass: `count` delta `0`, `bytes` delta `0`, one note per refused gesture, no
  `panel:capture` event, no `ruoxi: hotkey … -> ` line followed by a store insert.
- Repeat with `pause_captures` off: the same nine gestures must behave exactly as §4.1 says,
  so the gate is proven not to leak into the running case.
- The automated half is the test counts in §9; the manual half is recorded in the PRD's
  evidence file for R1 with the two `capture_store_stats` readings pasted.

### 4.4 Packaging

Nothing new ships. The note is one more Tauri webview window built from the same builder the
meeting pill uses (`meeting_notice.rs:468-490`), its view is one more `?view=` in the existing
bundle, and the pause chip is markup in the existing panel. No dependency, no entitlement, no
model, no extra artifact size.

### 4.5 Rollback

Turning the switch off is a complete rollback of the behaviour on every gesture: the gate reads
the same `pause_captures` field and the producers are unchanged when it is off. The note and
the chip are gated by the same read, so both disappear with it. If the note window itself is
the problem, `capture_gate::note` is one call site reached from `handle_intent`, and deleting
that call leaves R1, R4 and R5 intact. No flag, no migration, no settings key is added.

## 5. Interfaces and data structures

| Name | Kind | Meaning |
| --- | --- | --- |
| `capture::admit` | `fn(&Settings) -> Result<Admitted, CaptureRefusal>` | the only constructor of `Admitted` |
| `capture::Admitted` | zero-sized struct, private field | proof that the switch was read and was off |
| `capture::CaptureRefusal::Paused` | enum variant | the one refusal reason today |
| `capture::PAUSED_WORDS` | `&str` = `"captures are paused"` | one spelling, reused by the note, the tray and `NoticeHold` |
| `capture_fullscreen`, `capture_window`, `capture_region_interactive`, `overlay::commit`, `overlay::start` | signatures gain `&Admitted` | compile-time gate on every bitmap |
| `capture_gate::handle_intent` | `fn(&AppHandle, &CaptureStore, &Settings, CaptureIntent, Take, Note) -> GestureOutcome` | the worker's body, testable over a temp store |
| `capture_gate::GestureOutcome` | `Admitted` · `Refused(CaptureRefusal)` | what one gesture did |
| `capture_note` window label | `&str` = `"capture-paused-note"` | one window, never two notes |
| `capture_note::WINDOW` | `NoticeWindow` | `always_on_top: true`, `joins_fullscreen_spaces: true`, `takes_focus: false` |
| `?view=capture-note` | dev-QA view | the note's own view, so R3 is an e2e test and R7 a screenshot |
| `?pause=1` | dev-QA panel param | the chip and the skipped-context line without a shell behind the window |
| `UnboxedAsk::skipped` | `Option<CaptureRefusal>` | why this ask carries no capture |
| `panel:capture_skipped` | event `{ reason }` | the panel's cue to draw the no-capture context line |
| `NoticeHold::CapturesPaused` | existing variant | returns `PAUSED_WORDS` instead of its own literal (`meeting_notice.rs:179-184`) |

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| A tenth capture route is written without the token | a new `capture_image()` call compiles and captures while paused | §4.2's source-level guard test fails on the file, and the PRD's R1 gate names it |
| A token is created once and reused across gestures | pause flipped on, the next gesture still captures | the token is created at the call site beside the existing per-gesture `settings::load`; the manual protocol in §4.3 flips the switch between presses |
| The note steals the keyboard or hides behind a full-screen app | a hang-up over the call it interrupts, or a note nobody sees | the `NoticeWindow` value is asserted in a unit test: never focus, joins full-screen spaces, one label |
| The note stacks | five presses, five windows | the label is the de-duplication key, and the show path re-uses the window that is already built |
| A paused ask looks like a scoped one | an answer that reads as if it saw the screen | `UnboxedAsk::skipped` travels to the panel, and R4's test asserts the words rather than the absence of a picture |
| Pause is read from a stale snapshot on the worker thread | the first gesture after the flip still captures | the worker already loads settings per intent (`lib.rs:426`), and the overlay commit loads its own (`overlay.rs:404`); the gate sits beside both |
| The manual measurement misses a route | the PRD's evidence claims nine gestures and only seven were pressed | the nine are enumerated in §4.3 and each has its own line in the evidence file |

## 7. Open questions

None blocking. Two settled by this document rather than left to the run:

1. The mini presentation cannot hold a chip at 44 px; it carries the same words in its state
   line and its tooltip (`MiniMark.tsx:32-35`). Recorded here so R6 is not relitigated.
2. A paused ask is still asked. Recorded in §4.2's rejected table.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `tauri-plugin-global-shortcut` | crate | as pinned in `shell/src-tauri/Cargo.toml` | the three capture accelerators; unchanged |
| `meeting_notice::NoticeWindow` | internal value | this tree | the one-line note's window rules and label de-duplication |
| `playwright` | dev dependency | `1.62.1` (`shell/ui/package.json`) | the panel's chip and the note's view as e2e tests |
| `features.py` | harness | `~/.orca/automations/nova-ai-loop/features.py` | `prd-check`/`rfc-check` refuse this pair if the shape slips |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2 | one gate, every bitmap producer requires the token | `R1` | `cd shell/src-tauri && cargo test --lib capture::tests::no_producer_takes_a_bitmap_without_the_gate` → `1 passed` |
| §4.2, §4.3 | a refused gesture writes nothing and raises one note | `R2` | `cd shell/src-tauri && cargo test --lib capture_gate::tests::a_paused_gesture_writes_nothing_and_says_so` → `1 passed` |
| §4.2, §5 | the note's window rules and its words | `R3` | `cd shell/src-tauri && cargo test --lib capture_gate::tests::one_note_never_takes_the_keyboard` → `1 passed` |
| §4.2 | a paused ask keeps its words and loses the picture | `R4` | `cd shell/src-tauri && cargo test --lib ask::tests::a_paused_ask_keeps_its_words_and_loses_the_picture` → `1 passed` |
| §4.2 | a paused meeting refuses before the microphone | `R5` | `cd shell/src-tauri && cargo test --lib meeting_capture::tests::a_paused_meeting_is_refused_before_the_microphone` → `1 passed` |
| §4.2, §5 | the panel's chip and the skipped-context line | `R6` | `cd shell/ui && pnpm exec playwright test e2e/paused.spec.ts` → `2 passed` |
| §4.2 | the state as it ships, in one image | `R7` | `test -s docs/evidence/2026-12-11/honour-the-pause-switch/ui-captures-paused.png` → exit 0 |

## 10. Milestone alignment

Post-M3, and first among repairs: the switch is a privacy control, and a privacy control that
does nothing is worse than one that is absent, because the person relies on it. It lands ahead
of every cosmetic item and after `bring-the-brain-back`, which touches the panel's banner
(`RFC-0016`) rather than its header; the two share no file except `App.tsx`, and R6 is written
against the header and the mini mark, where RFC-0016 does not write.

## 11. Changelog

- 2026-12-11 — RFC written with the PRD it covers, from the deferral at
  `docs/prd/honour-the-default-scope.md:286-289` and the promise at `RFC-0009:101-103`.
