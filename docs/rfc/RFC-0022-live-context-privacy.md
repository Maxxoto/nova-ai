# RFC-0022 — Keep live context to the user's own windows

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0001](RFC-0001-desktop-companion.md) (Ruoxi Desktop Companion)
- **Relates to:** [RFC-0009](RFC-0009-privacy-offline.md) (privacy and offline)
- **Covers (PRD):** [`docs/prd/live-context-privacy.md`](../prd/live-context-privacy.md)
- **Measured on:** macOS 15 on Apple M4 (automation Mac), debug build, 2026-12-24
- **Milestone:** post-M2, an improvement to a shipped feature

---

## 1. Summary

Keep the live-context ring buffer to normal user windows, and make the off-list take effect on
frames already held. Today the window picker accepts OS chrome and overlay windows because
`is_system_app` lists `"ControlCenter"` without the space (`shell/src-tauri/src/capture.rs:149-153`)
and `frontmost_candidate` never checks the window layer (`shell/src-tauri/src/capture.rs:159-162`);
the off-list change in `LiveContext::retune` only copies the list and evicts by window bounds
(`shell/src-tauri/src/live_context.rs:280-292`), while `ask_snapshot` copies the newest frames
without filtering the off-list (`shell/src-tauri/src/live_context.rs:603-620`). QA reproduced both
on the running app: the tray and an ask named `Control Center — "Item-0"` while TextEdit was the
user's window, and an app added to the off-list still had its five held frames sent on the next ask
(issues #253 and #254).

## 2. Motivation

- A person asking a no-capture question gets an answer grounded in Control Center or a
  notification banner instead of the document they were reading — the wrong pixels, the wrong
  window name, and no hint that the source changed.
- A person who adds a sensitive app to **Never watch these apps** expects it to stop immediately,
  but its held frames stay in memory and the next ask attaches and sends them to the model. The
  privacy control is late for the whole buffer window.
- The QA lane has to write and re-run manual reproductions for both defects because no unit test
  fixes the picker's eligibility or the off-list semantics.

## 3. Scope

### In

1. Window eligibility used by live context: only normal application windows (window layer 0) are
   eligible frontmost candidates, and the real macOS chrome names (`Control Center`,
   `Notification Center`, `Window Server`, `Dock`, `SystemUIServer`, `WindowManager`, and the
   existing `ControlCenter`) are never eligible.
2. When settings change the live-context off-list, frames already held for a newly off-listed app
   are dropped from the buffer immediately, and `ask_snapshot` filters out any remaining entry
   whose app matches the current off-list.

### Out

- Changing which apps the user can add to the off-list or how the text box parses names; the
  existing Settings control already saves the list.
- Pausing or turning the switch off continuing to keep the buffer: pause still preserves held
  frames by design, and turning the switch off already clears the buffer.
- Capturing system windows for any other feature (meeting detection or manual capture); the
  eligibility change is scoped to the live-context path and its shared picker helper.

## 4. Detailed Design

### 4.1 What the system does today

- `WindowMeta` carries no window layer (`shell/src-tauri/src/capture.rs:139-147`), and
  `frontmost_candidate` accepts any non-minimized, non-zero-size, non-own-process window whose app
  name is not in `is_system_app` (`shell/src-tauri/src/capture.rs:159-162`).
- `is_system_app` matches `"ControlCenter"`, not the display names `"Control Center"` and
  `"Notification Center"` (`shell/src-tauri/src/capture.rs:149-153`), so those overlays pass the
  earlier gates.
- `LiveContext::retune` copies `settings.live_context.off_list` and only calls
  `evict_past_bounds`, which drops entries by age/count, not by app
  (`shell/src-tauri/src/live_context.rs:280-292`). `ask_snapshot` checks `closed()` and is_empty()
  and copies the newest entries (`shell/src-tauri/src/live_context.rs:603-620`); it never consults
  `off_list`.

### 4.2 The decision

Extend the window metadata with the macOS window layer (`kCGWindowLayer`, matched to xcap's window
id) and make eligibility require layer 0 plus the actual system app names; then make the off-list
purge existing entries on every `retune` and filter entries against the current off-list in
`ask_snapshot` and the tray mark.

| Option | Cost | Why rejected |
| --- | --- | --- |
| Add only the missing app-name strings (`Control Center`, `Notification Center`) | Small change, no API work | Menu-bar extras and unknown system overlays are still eligible; the layer check is the property the window server already exposes, and names drift with OS locales |
| Drop the whole buffer whenever the off-list changes | Easy | It throws away unrelated user windows the person still expects live context to answer from; only matching apps should be dropped |
| Filter the off-list only when a frame is admitted, as today | No new code | Held frames from before the change still leave on the next ask, which is the observed privacy bug |
| Disable the live context switch when an off-list entry is added | One click | Punishes the user for configuring the privacy control and does not fix the picker |
| Allow a bounded set of user-facing non-zero layers (for example floating panels or always-on-top notes) | Keeps some auxiliary windows watched, at the cost of an explicit layer allowlist | Non-zero layers are shared by menu-bar extras (layer 25), notifications, system overlays and borderless panels, so a layer allowlist cannot separate a legitimate panel from an overlay; layer 0 stays the normal application-window contract and any broader allowlist is a separate decision |

### 4.3 Measurement protocol

On the automation Mac (macOS 15, Apple M4), a debug build runs three deterministic cargo tests
against fixtures rather than the live screen: a window list containing `Control Center` and
`Notification Center` overlays alongside a focused TextEdit window, a buffer holding TextEdit
frames followed by an off-list retune, and a buffer containing an off-listed app's entry when
`ask_snapshot` is called. Each gate must print `1 passed; 0 failed` in
`cargo test --lib <test-name>`; the PRD's northstar counts all three. A manual QA re-run on the
same machine follows the two reproduction scripts in issues #253 and #254.

### 4.4 Packaging

No new dependency and no `Cargo.toml` change: `core-graphics` 0.25 is already a macOS target
dependency with the `elcapitan` feature enabled at `shell/src-tauri/Cargo.toml:45`, and
`xcap::Window::id()` is already available. The change ships in the existing shell binary and adds
no bundle size or new permission.

### 4.5 Rollback

Revert the commit that adds the layer field and eligibility check; the window metadata returns to
the app-name-only rule, and the off-list filters can be removed independently. No persisted
settings, capture store schema or migration changes, so reverting restores the previous behaviour
without touching user data.

## 5. Interfaces and data structures

- `WindowMeta` (`shell/src-tauri/src/capture.rs:139`) gains `layer: Option<i32>`, populated on
  macOS from `CGWindowListCopyWindowInfo`'s `kCGWindowLayer` for the matching `xcap` window id.
  The rule is fail-closed: a missing window id or failed layer read leaves `layer` as `None`, and
  non-macOS builds also leave `layer` as `None`, so a window without macOS layer evidence is
  ineligible.
- `is_system_app` (`shell/src-tauri/src/capture.rs:149`) adds the spaced display names
  `Control Center`, `Notification Center`, `Window Server`, `Dock`, `SystemUIServer`,
  `WindowManager` and keeps `ControlCenter`.
- `frontmost_candidate` (`shell/src-tauri/src/capture.rs:159`) requires `layer == Some(0)` in
  addition to the existing non-minimized, positive-size, non-own-process and system-app checks.
- `LiveContext::retune` (`shell/src-tauri/src/live_context.rs:280`) drops entries whose app matches
  the new off-list and recomputes the tray mark from the remaining buffer.
- `ask_snapshot` (`shell/src-tauri/src/live_context.rs:603`) filters entries against the buffer's
  current off-list before selecting the newest frames.

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| A legitimate borderless or panel app window uses a non-zero layer and stops being watched | Tray says Waiting or keeps the previous app while the tool is frontmost | Layer 0 is the normal application-window contract; the PRD tests pin both the overlay exclusion and the normal TextEdit inclusion, and a regression is visible in the tray |
| `kCGWindowLayer` lookup fails for a window id | Window metadata cannot be built or the window is wrongly eligible | Fail-closed: the layer is `None` when the id is missing or the lookup fails, eligibility requires `Some(0)`, and non-macOS builds also leave it `None`. The unit fixture covers a missing layer without crashing the pump |
| Off-list filtering drops a frame while an ask holds the lock | No frame from the off-listed app is sent, which is the goal | Filtering is under the same buffer lock as the snapshot copy; unrelated apps stay in the buffer |
| An off-list app name differs in case or whitespace | Frames are not dropped or are dropped too aggressively | Reuse the existing case-insensitive, trimmed `off_list_matches` matcher everywhere |

## 7. Open questions

1. None blocking. Whether the same layer eligibility should later replace the manual-capture
   picker is left to a separate decision because it changes a user-visible selection surface.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `xcap` | crate | 0.9.8 (`shell/src-tauri/Cargo.lock`) | Enumerates windows and exposes their window id |
| `core-graphics` | crate | 0.25 with `elcapitan` feature | Reads `kCGWindowLayer` from the window list |
| RFC-0001 | RFC | Accepted parent | Umbrella desktop companion design |
| RFC-0009 | RFC | Privacy boundary | Off-list frames stop leaving the Mac |

## 9. Acceptance mapping

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §4.2 | Only layer-0 normal user windows are eligible; real system chrome names are excluded | `R1` | `cd shell/src-tauri && cargo test --lib capture::tests::overlay_windows_are_not_candidate_windows` → `1 passed` |
| §4.2 | An off-list settings change drops held frames from that app immediately | `R2` | `cd shell/src-tauri && cargo test --lib live_context::tests::off_list_change_purges_held_frames` → `1 passed` |
| §4.2 | An ask snapshot never attaches frames from an off-listed app | `R3` | `cd shell/src-tauri && cargo test --lib live_context::tests::ask_snapshot_drops_off_listed_frames` → `1 passed` |

## 10. Milestone alignment

Post-M2 refinement of the shipped `live-companion` feature; it unblocks trustworthy no-capture
answers and makes the Settings off-list control truthful. It lands before any new adjacent live
context surface and does not change other PRDs' requirements.

## 11. Changelog

- 2026-12-24 — RFC written.
- 2026-12-24 — Clarified the normal-window layer rationale, the fail-closed missing-layer rule for
  macOS and non-macOS, and that the existing `core-graphics` `elcapitan` feature needs no Cargo
  change, in response to review.
