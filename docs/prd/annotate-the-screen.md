---
feature: annotate-the-screen
branch: feat/annotate-the-screen
base: stage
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

## 3. Requirements

- [x] R1 — When the model answers with draw operations, the sidecar shall emit
  them as a `draw_ops` array of typed ops (`line`, `arrow`, `circle`, `rect`,
  `label`, `spotlight`) with normalised 0..1 coordinates, a colour token, a
  width token and a lifetime, and shall never emit raw SVG, HTML or pixels.
  · evidence: docs/evidence/2026-12-10/annotate-the-screen/R1.md
  - Serves: the answer has no spatial channel.
  - Gate: `uv run pytest -q tests/unit/test_annotations.py -k parses_the_draw_ops` → `1 passed`
- [x] R2 — When an op is malformed, out of the 0..1 range, or names a shape
  outside the vocabulary, it shall be dropped and counted rather than drawn
  approximately.
  - Serves: a stray op that lands on the wrong thing is worse than no op.
  - Gate: `uv run pytest -q tests/unit/test_annotations.py -k drops_an_op_outside_the_screen` → `1 passed`
  - evidence: docs/evidence/2026-12-10/annotate-the-screen/R2.md
- [x] R3 — When the shell renders ops, it shall map normalised coordinates to the
  display the capture came from, through the same CG → AppKit flip the panel uses
  (`panel.rs:163`), and shall place the label baseline inside the display bounds.
  - Serves: drawing that misses its target.
  - Gate: `cd shell/src-tauri && cargo test --lib annotation_ops_map_to_display_points` → `1 passed`
  - evidence: docs/evidence/2026-12-10/annotate-the-screen/R3.md
- [x] R4 — While annotations are visible, the layer shall be click-through,
  above a full-screen app, and shall not take keyboard focus — pressing through
  it must reach the app underneath.
  - Serves: `README.md:48` "never takes keyboard focus from what you are doing".
  - Gate: `cd shell/src-tauri && cargo test --lib annotation_layer_is_click_through` → `1 passed`
  - evidence: docs/evidence/2026-12-10/annotate-the-screen/R4.md
- [x] R5 — The annotation colour (default red), stroke width and lifetime shall be
  settings, round-tripped through `Settings`, with the colour chosen from a fixed
  palette so the tokens in R1 map to real values.
  - Serves: a line the user cannot see against their own editor theme.
  - Gate: `cd shell/src-tauri && cargo test --lib annotation_style_round_trips_through_settings` → `1 passed`
  - evidence: docs/evidence/2026-12-10/annotate-the-screen/R5.md
- [x] R6 — When an op's lifetime elapses, the layer shall fade it out and clear
  itself entirely when nothing is left; ⌥⇧D shall clear immediately.
  - Serves: a permanent scrawl over the user's screen.
  - Gate: `cd shell/src-tauri && cargo test --lib annotations_expire_after_their_ttl` → `1 passed`
  - evidence: docs/evidence/2026-12-10/annotate-the-screen/R6.md
- [x] R7 — While drawing, the explanation shall be spoken through the existing
  read-aloud path when it is on, in the same order the ops appear.
  - Serves: the audio and the drawing disagreeing.
  - Gate: `cd shell/src-tauri && cargo test --lib annotations_speak_in_draw_order` → `1 passed`
  - evidence: docs/evidence/2026-12-10/annotate-the-screen/R7.md
- [ ] R8 — The PRD shall show an annotation over a real window. (blocked: no requirement
  ever claimed the paint — `shell/ui/src/components/overlay/AnnotationLayer.tsx:19-31`
  renders an empty page and `annotations::present` (`annotations.rs:938`) has no caller, so
  the shipping app draws nothing to photograph; this machine's display is also locked. See
  `~/.orca/automations/nova-ai-loop/NEEDS-INPUT.md`, 2026-12-10.)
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

- 2026-12-10 — R1: the sidecar parses one `draw` block out of the answer and emits it beside
the prose as `draw_ops`, six shapes against normalised coordinates; the system prompt advertises
the vocabulary. See `docs/evidence/2026-12-10/annotate-the-screen/R1.md`.
- 2026-12-10 — PRD written. Milestone 1.2: the answer gains a channel that can
  point.
- 2026-12-10 — R6: the layer's ops are timed (`LiveAnnotations`), the window
  fades over the last 450 ms and is hidden the moment nothing is left, and the
  dismiss hotkey (⌥⇧D) clears a drawing at once.
- 2026-12-10 — R2 landed: a refused op is counted on the ask result
  (`draw_ops_dropped`), so a dropped op costs the drawing and not the sentence.
- 2026-12-10 — R3 landed: `shell/src-tauri/src/annotations.rs` maps a normalised
  pair onto the capture's own display through `panel::flip_cg_to_appkit`, scales a
  radius by the capture's shorter side, and clamps a label baseline inside the
  display. See `docs/evidence/2026-12-10/annotate-the-screen/R3.md`.
- 2026-12-10 — R4 landed: the layer is a window of its own (`annotation`),
  styled from one `layer_style()` value — pop-up-menu level over a full-screen
  app, every Space, non-activating, mouse events ignored, built unfocused — so a
  press reaches the app the drawing is over and a keystroke is never routed to
  it. See `docs/evidence/2026-12-10/annotate-the-screen/R4.md`.
- 2026-12-10 — R5 landed: `annotation` on `Settings` carries colour, stroke width and
  lifetime; the fixed palette maps R1's five colour tokens to real NSColor values and
  CSS strings, the three width tokens to 1.5/3.0/5.5 pt, and `AnnotationSettings::resolve`
  puts the person's style on an op that carried the parser's defaults. See
  `docs/evidence/2026-12-10/annotate-the-screen/R5.md`.
- 2026-12-10 — R7 landed: the completed answer carries its `draw_ops` to the shell, and
  `annotations::speech_for` builds the one speech plan — the explanation, then every label
  in the order its op is drawn, with an op the layer refuses left unsaid — which the
  existing read-aloud path speaks. See `docs/evidence/2026-12-10/annotate-the-screen/R7.md`.
- 2026-12-10 — R8 blocked: the picture it asks for has nothing to show. R1–R7 built the
  parser, the mapping, the window, the palette, the lifetime and the speech, and every one of
  them is plumbing the ask path never reaches — `supervisor.rs:246` speaks the drawing and
  stops, `present` is called by nothing, and the layer's page paints no shape. Painting the
  six shapes is not any of R3–R8, so a run may not add it; the gap is recorded in
  `NEEDS-INPUT.md` (2026-12-10) for the owner to place, and the display's lock screen blocks
  the capture as well.
