---
feature: annotate-the-screen
branch: feat/annotate-the-screen
base: stage
rfc: docs/rfc/RFC-0003-screen-capture.md
surface: shell
visual: true
order: 110
depends: []
---

# Annotate the screen

- **Owner:** Maxxoto
- **Status:** Ready
- **Refs:** `shell/src-tauri/src/overlay.rs:205` (`start` — the one window that
  draws on screen today) · `:241-259` (`WebviewWindowBuilder` with
  `transparent`, `always_on_top`, `decorations(false)`, `skip_taskbar`) ·
  `:137` (`mark_selection` — the only thing ever drawn) · `:184`
  (`selection_outline_px`) · `overlay.rs:262` → `panel::raise_above_fullscreen`
  (ordering above a full-screen app) · `shell/src-tauri/src/panel.rs:163`
  (`flip_cg_to_appkit` — CG top-left ↔ AppKit bottom-left) ·
  `shell/src-tauri/src/tts.rs:147` (read-aloud gate) · `README.md:48` (the panel
  never takes keyboard focus)

## 1. Problem

The answer is always words in a card. When the question is *where* or *which one*
— the red line in the triangle, the field that is wrong, the button to press — a
paragraph is the wrong renderer, and the user is left translating prose into the
thing they are looking at. Every explanation costs a re-read and a mental mapping
back to the screen.

The app already knows how to draw on the screen; it just never does it for the
user's benefit:

```
$ grep -n "pub fn\|mark_selection\|outline" shell/src-tauri/src/overlay.rs | head
205:pub fn start(app: &tauri::AppHandle) -> Result<(), String> {
137:pub fn mark_selection(
184:pub fn selection_outline_px(scale: f64) -> u32 {
```

`mark_selection` draws one thing — the user's own drag rectangle — inside a
window that exists for the duration of a capture and then closes. There is no
shape vocabulary, no text, no expiry, no colour, and nothing the model can ask
for. The answer's only output channel is `agent.token` text into the panel
(`server.py:143`).

Cost: for anything spatial, the product makes the user do the last step.

## 2. Solution

Give the answer a second channel: the model may emit **draw operations** — a line,
an arrow, a circle, a highlight box, a label, a spotlight — as structured data
beside its text, and the shell renders them on a transparent, click-through
overlay above whatever the user is looking at, then fades them. Colour, stroke
width and lifetime are settings. The same answer is spoken by the existing
read-aloud path (`tts.rs:147`), so a study session becomes: ask by voice, hear it,
see it drawn.

The overlay window, its screen-space placement and the level that survives a
full-screen app already exist — `overlay.rs:241-262` builds exactly this window
and hands ordering to `panel::raise_above_fullscreen`. What is missing is a
second label for it, a shape renderer, and an op schema the model can produce.

| Rejected | Reason |
| --- | --- |
| Bake annotations into the capture image and show it in the panel | The user is looking at the live screen, not at a picture of it; a frozen frame in a card is the problem this PRD removes. |
| Let the model emit SVG or HTML | Unbounded surface: a generated document can lay out anything, including things that look like system UI. A closed op set with five shapes and a colour is reviewable and cannot impersonate a dialog. |
| Draw directly into other apps' windows | Impossible without per-app injection and it would fight the "never clicks or types" promise in the Accessibility row of Settings. |
| Screen coordinates from the model in pixels | The model sees a 1568 px-wide resize (`capture_image.py:39`), the user's display is 3024 px wide and may be one of several. The model emits normalised 0..1 coordinates; the shell maps them through `flip_cg_to_appkit` for the display the capture came from. |

## Northstar

- **Metric:** Count of the feature's seven shipped guarantees that hold: the sidecar parses typed, normalised draw ops beside the answer, drops and counts invalid ops, the shell maps ops onto the capture's display through the panel flip, the annotation layer is click-through above full-screen and never takes focus, colour/width/lifetime round-trip through Settings, ops fade and clear by lifetime or ⌥⇧D, and labels are spoken in draw order (R8's painter is blocked and not counted)
- **Command:** `n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'annotate-the-screen northstar: cargo test --list failed, so none of the five rust legs ran\n' >&2; for t in annotations::tests::annotation_ops_map_to_display_points annotations::tests::annotation_layer_is_click_through annotations::tests::annotation_style_round_trips_through_settings annotations::tests::annotations_expire_after_their_ttl annotations::tests::annotations_speak_in_draw_order; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'annotate-the-screen northstar leg failed: %s\n' "$t" >&2; fi; done; for t in tests/unit/test_annotations.py::test_parses_the_draw_ops_from_the_scripted_answer tests/unit/test_annotations.py::test_drops_an_op_outside_the_screen; do if out=$(uv run pytest -q "$t" --disable-warnings 2>/dev/null) && printf '%s\n' "$out" | grep -q '^1 passed'; then n=$((n+1)); else printf 'annotate-the-screen northstar leg failed: %s\n' "$t" >&2; fi; done; echo "$n"; test "$n" -eq 7` → one number on stdout, exit 0 only at the target (anchors itself to the repo root and prints `0` with a non-zero status if it cannot find it; each cargo leg requires the exact test name in `cargo test --lib -- --list` and `1 passed; 0 failed` in its run output, the pytest legs require their exact node id to run and report a line starting `1 passed`, a failed leg is named on stderr, and a `--list` failure is named once)
- **Target:** 7
- **Last measured:** 7 — 2026-12-30

## 3. Requirements

- [x] R1 — When the model answers with draw operations, the sidecar shall emit
  them as a `draw_ops` array of typed ops (`line`, `arrow`, `circle`, `rect`,
  `label`, `spotlight`) with normalised 0..1 coordinates, a colour token, a
  width token and a lifetime, and shall never emit raw SVG, HTML or pixels.
  · evidence: docs/evidence/2026-12-15/annotate-the-screen/R1.md
  - Serves: the answer has no spatial channel.
  - Gate: `uv run pytest -q tests/unit/test_annotations.py -k parses_the_draw_ops` → `1 passed`
- [x] R2 — When an op is malformed, out of the 0..1 range, or names a shape
  outside the vocabulary, it shall be dropped and counted rather than drawn
  approximately.
  · evidence: docs/evidence/2026-12-15/annotate-the-screen/R2.md
  - Serves: a stray op that lands on the wrong thing is worse than no op.
  - Gate: `uv run pytest -q tests/unit/test_annotations.py -k drops_an_op_outside_the_screen` → `1 passed`
- [x] R3 — When the shell renders ops, it shall map normalised coordinates to the
  display the capture came from, through the same CG → AppKit flip the panel uses
  (`panel.rs:163`), and shall place the label baseline inside the display bounds.
  · evidence: docs/evidence/2026-12-15/annotate-the-screen/R3.md
  - Serves: drawing that misses its target.
  - Gate: `cd shell/src-tauri && cargo test --lib annotation_ops_map_to_display_points` → `1 passed`
- [x] R4 — While annotations are visible, the layer shall be click-through,
  above a full-screen app, and shall not take keyboard focus — pressing through
  it must reach the app underneath.
  · evidence: docs/evidence/2026-12-15/annotate-the-screen/R4.md
  - Serves: `README.md:48` "never takes keyboard focus from what you are doing".
  - Gate: `cd shell/src-tauri && cargo test --lib annotation_layer_is_click_through` → `1 passed`
- [x] R5 — The annotation colour (default red), stroke width and lifetime shall be
  settings, round-tripped through `Settings`, with the colour chosen from a fixed
  palette so the tokens in R1 map to real values.
  · evidence: docs/evidence/2026-12-15/annotate-the-screen/R5.md
  - Serves: a line the user cannot see against their own editor theme.
  - Gate: `cd shell/src-tauri && cargo test --lib annotation_style_round_trips_through_settings` → `1 passed`
- [x] R6 — When an op's lifetime elapses, the layer shall fade it out and clear
  itself entirely when nothing is left; ⌥⇧D shall clear immediately.
  · evidence: docs/evidence/2026-12-15/annotate-the-screen/R6.md
  - Serves: a permanent scrawl over the user's screen.
  - Gate: `cd shell/src-tauri && cargo test --lib annotations_expire_after_their_ttl` → `1 passed`
- [x] R7 — While drawing, the explanation shall be spoken through the existing
  read-aloud path when it is on, in the same order the ops appear.
  · evidence: docs/evidence/2026-12-15/annotate-the-screen/R7.md
  - Serves: the audio and the drawing disagreeing.
  - Gate: `cd shell/src-tauri && cargo test --lib annotations_speak_in_draw_order` → `1 passed`
- [ ] R8 — The PRD shall show an annotation over a real window. (blocked: no requirement owns painting the six shapes; owner decision open, recorded in History for 2026-12-15)
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/annotate-the-screen/ui-annotation.png` → exit 0

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R3–R7 touch
Rust and name their own `cargo test --lib` command above.

## 4. Visual

![A red arrow and a label drawn over the user's own window](docs/evidence/2026-12-10/annotate-the-screen/ui-annotation.png)

An answer to "where is the hypotenuse" drawn as an arrow with a label over a
window that is not Ruoxi's, with the panel minimised. Captured from the shipping
app once R3 and R4 land.

## 5. Out of scope

- Freehand drawing or annotation *by* the user; this is the assistant's channel.
- Persistent markup — every op expires; nothing is stored or replayed later.
- Drawing over a window that is not frontmost, or on a display the capture did
  not come from.
- Editing the screen's content (no clicks, no typing, no dragging).
- Charts, diagrams or multi-step figures; the vocabulary stays at six shapes.

## 6. History
- 2026-12-15 — Northstar added: counts the seven shipped draw-op guarantees (parser, dropped ops, display mapping, click-through layer, style settings, expiry/clear, speech order); the blocked painter R8 is not counted. Measured 7 of 7 on 2026-12-15.

- 2026-12-10 — PRD written. Milestone 1.2: the answer gains a channel that can
  point.
- 2026-12-15 — R1 landed on `feat/annotate-the-screen` re-cut from `stage`: the
  sidecar parses a closed `draw_ops` vocabulary and carries it beside the answer.
- 2026-12-15 — R2 landed: malformed, out-of-range and unknown-shape ops are dropped
  and reported as `draw_ops_dropped` on the ask result.
- 2026-12-15 — R3 landed: draw-op coordinates map from normalised capture space to the
  capture display's AppKit coordinates through the panel's CG → AppKit flip, with label
  baselines clamped inside the display bounds.
- 2026-12-15 — R4 landed: the annotation layer window is click-through, joins
  full-screen Spaces through the panel's show path, and never takes keyboard focus.
- 2026-12-15 — R5 landed: `annotation` on `Settings` carries colour, stroke width and
  lifetime; the fixed palette maps R1's five colour tokens to real values, the three width
  tokens to 1.5/3.0/5.5 pt, and `AnnotationSettings::resolve` applies the person's style
  to an op carrying the parser's defaults.
- 2026-12-15 — R6 landed: ops fade over the final 300 ms of their lifetime and are removed
  at the deadline; the layer reports cleared when the last op is gone, and ⌥⇧D clears the
  layer immediately.
- 2026-12-15 — R7 landed: the completed answer carries its `draw_ops` to the shell, and
  `annotations::speech_for` builds the speech plan — the explanation, then every label in
  the order its op is drawn, with an op the layer refuses left unsaid — which the existing
  read-aloud path speaks.
- 2026-12-15 — R8 marked blocked on the owner's painter decision: R3–R7 landed the
  geometry, window, style, lifetime and speech, but no requirement owns painting the six
  shapes and a run may not invent one. The display is unlocked now (the earlier lock-screen
  blocker is gone); the missing painter is the only blocker. The decision is
  recorded here rather than only in the loop's out-of-tree `NEEDS-INPUT.md`.
- 2026-12-20 — Measured 7/7 on 2026-12-20. Usability audit: R5's colour, width and
  lifetime lived only in `settings.json` with no Settings control; added Settings →
  Annotations (palette colour, stroke width and lifetime pickers wired through
  `set_settings`), covered by `shell/ui/tests/annotation-settings.spec.ts`, captured in
  `docs/evidence/2026-12-20/annotate-the-screen/ui-annotations-row.png`, and recorded in
  `docs/evidence/2026-12-20/annotate-the-screen/northstar.md`.
- 2026-12-23 — Measured 7/7 on 2026-12-23. Usability audit: the Settings → Annotations
  colour, stroke width and lifetime pickers still save, restore and clamp through
  `set_settings` (`shell/ui/tests/annotation-settings.spec.ts`: 2 passed); no dead control
  or friction found, so no code change was needed beyond the branch's pending dedupe fix
  carried in this PR. Recorded in `docs/evidence/2026-12-23/annotate-the-screen/northstar.md`.
- 2026-12-30 — Measured 7/7 on 2026-12-30. Usability audit: the Settings → Annotations
  colour, stroke width and lifetime controls still save, restore and clamp through
  `set_settings` (`shell/ui/tests/annotation-settings.spec.ts`: 2 passed); no dead control
  or friction found, so no code change was needed. Recorded in
  `docs/evidence/2026-12-30/annotate-the-screen/northstar.md`.
