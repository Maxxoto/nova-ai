---
feature: set-the-store-policy
branch: feat/set-the-store-policy
base: stage
rfc: docs/rfc/RFC-0009-privacy-offline.md
surface: ui
visual: true
order: 180
depends: []
---

# Set what the capture store keeps

- **Owner:** Maxxoto
- **Status:** Proposed — awaiting review
- **Refs:** RFC-0009 §4.5 (`docs/rfc/RFC-0009-privacy-offline.md:96`) and §5
  (`:153`) · RFC-0003 §4.7 (`docs/rfc/RFC-0003-screen-capture.md:128`) ·
  `shell/src-tauri/src/settings.rs:264-272` (the two keys), `:323-325`
  (normalisation), `:335-339` (`retention_policy`) ·
  `shell/src-tauri/src/capture_store.rs:608` (`trim`), `:675-692`
  (`RetentionPolicy`) · `shell/src-tauri/src/lib.rs:423-427` (the policy read
  per capture) · `shell/ui/src/components/settings/SettingsWindow.tsx:430-433`
  (the size line), `:1105-1125` (the `Local store` row and its only action)

## 1. Problem

The Settings window shows how large the local capture store is and one button
that deletes all of it. The two numbers that decide how large it *may* get are
stored, normalised and consumed, and neither is named anywhere in the UI:

```
$ git grep -n -i -E 'quota|retention' -- shell/ui/src
$ echo $?
1
```

The shell defines both keys and hands them to the store, citing RFC-0009 §5:

```
$ sed -n '264,272p;335,339p' shell/src-tauri/src/settings.rs
    /// RFC-0009 §5 `retention_days`: how many days a capture is kept before the
    /// store trims it. `None` keeps everything (RFC-0003 §4.7's "auto-delete
    /// window" is the opt-in part); absent from an older `settings.json` reads
    /// as `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention_days: Option<u32>,
    /// RFC-0009 §5 `quota_gb`: the soft cap on the capture store's bytes.
    #[serde(default = "default_quota_gb")]
    pub quota_gb: f64,
    pub fn retention_policy(&self) -> crate::capture_store::RetentionPolicy {
        crate::capture_store::RetentionPolicy {
            window_days: self.retention_days,
            quota_bytes: self.quota_bytes(),
        }
```

The store trims to that policy (`capture_store.rs:608`), `trim-the-capture-store`
(R1–R5, #32) made the trim honour both keys, and `notice-the-trim-in-the-tray`
(R3–R4, #36) tells the person *after* a capture has been taken. The code even
anticipates the control that does not exist:

```
$ sed -n '423,427p' shell/src-tauri/src/lib.rs
        // The policy is read per intent, not once at start: a tighter cap saved
        // in Settings has to bound the very next capture, and the store only
        // trims through the policy it holds.
        let current = settings::load(&handle);
        store.set_policy(current.retention_policy());
```

What the row actually renders is the size and a delete-everything button:

```
$ sed -n '430,433p' shell/ui/src/components/settings/SettingsWindow.tsx
function storeSummary(stats: CaptureStats): string {
  if (stats.count === 0) return "No captures yet.";
  const captures = `${stats.count} capture${stats.count === 1 ? "" : "s"}`;
  return `${formatBytes(stats.bytes)} across ${captures} · encrypted at rest.`;
```

So the ceiling that deletes captures is invisible until it deletes one, and the
default window keeps everything forever (`settings.rs:375`). A person with a
small disk cannot ask the store to take less; a person with a large one cannot
keep a day of work the 5 GiB default (`settings.rs:141`) would otherwise trim.
The only way to change either number today is to edit `settings.json` by hand —
which the Settings window's own load path preserves but never offers
(`SettingsWindow.tsx:354-356`, "keep fields this window doesn't know"). A
setting the product says is configurable (RFC-0003 §4.7, "default 5 GB,
configurable") has no configuration surface.

## 2. Solution

Put both controls on the `Local store` row where the size already is: the cap
the store trims to, shown beside the bytes it holds, and a `Keep captures`
window with `Forever`, `7 days`, `30 days` and `90 days`. Both write through the
existing `set_settings` command as `quota_gb` and `retention_days` (`null` over
IPC for Forever, stored as absent — `retention_days` skips serialising `None`,
`settings.rs:268-269`), which is the shape RFC-0009 §5 already fixes. Nothing
below the UI changes: the store re-reads `retention_policy()` before every
capture (`lib.rs:423-427`), and the trim that honours it already shipped in #32.

`set_settings` saves the object it receives verbatim; it does not merge.
Preservation of fields the window does not render is therefore caller-side, and
the window already does it twice. Round two's review asked for these citations
to be shown rather than named, so here they are:

```
$ sed -n '463,480p' shell/src-tauri/src/settings.rs
#[tauri::command]
pub fn set_settings(app: tauri::AppHandle, settings: Settings) -> Result<(), String> {
    // Read the previous values BEFORE the save overwrites them — the
    // placement comparison below needs the pre-change state.
    let previous = load(&app);
    save(&app, &settings)?;
    // The switch takes effect now, not at the next launch. A failure comes
    // back to the caller that saved instead of being logged and dropped: the
    // person who flipped the switch is the one who can act on it.
    login_item::sync(settings.launch_at_login)?;
    use tauri::Emitter;
    let _ = app.emit("settings:changed", &settings);
    if placement_changed(&previous, &settings) {
        crate::panel::reposition(&app);
    }
    Ok(())
}
```

`save(&app, &settings)` writes the object it was handed; nothing loads the
stored profile and merges into it. The command is in the invoke list:

```
$ sed -n '83p' shell/src-tauri/src/lib.rs
            settings::set_settings,
```

and the window's own write sends the full object:

```
$ sed -n '968,969p' shell/ui/src/components/settings/SettingsWindow.tsx
  const setField = (patch: Partial<Settings>) => {
    const next = { ...settingsRef.current, ...patch };
```

Both new controls persist through that same full-object path.

A cap that `normalize` would rewrite is refused in the row with a reason instead
of being saved and silently replaced on the next load:

```
$ sed -n '323,325p' shell/src-tauri/src/settings.rs
        if !self.quota_gb.is_finite() || self.quota_gb <= 0.0 {
            self.quota_gb = default_quota_gb();
        }
```

So `0`, a negative number, `NaN` and `Infinity` are the values `normalize` turns
into 5 GiB, and those are the ones the row refuses; a positive finite number —
`0.5` included — is kept as typed and is not refused.

Nothing rewrites `retention_days`: `normalize` guards only `quota_gb`
(`settings.rs:323-325`), and `retention_policy()` copies the window verbatim
(`:335-339`). A hand-edited `0` therefore reaches the row unchanged, and the
store already reads it as *keep nothing*: the window pass cuts at `now_ms`
(`capture_store.rs:744-751`), so every capture older than this instant is
selected. R3 shows that value rather than snapping it to a listed window, and
does not offer `0` as a choice — it can be seen and replaced, never newly
picked.

| Rejected | Reason |
| --- | --- |
| Document the two keys as a hand-edited `settings.json` knob | The product already claims the quota is configurable (RFC-0003 §4.7) and the Settings window is where every other stored choice is made; a JSON edit is not a control and cannot be validated. |
| Put the controls in the tray menu | The tray is a one-click surface (RFC-0002 §4.2, RFC-0009 §4.5's "pause-capture is one tray click"); a cap and a window are configuration, and the Settings window already shows the store's size next to them. |
| A quota slider with no number | The store trims in bytes, people reason in GB, and `quota_gb` is stored as a float; a slider hides the value that deletes captures. A typed field shows the number that will be enforced. |
| Change the trim mechanism, add per-scope caps, or make auto-delete the default | RFC-0003 §4.7 already fixed the mechanism (manual delete by default, optional window, LRU on the quota) and `trim-the-capture-store` landed it; this PRD adds only the control. |
| Encrypt the store, or correct the `encrypted at rest` clause | A separate decision and a separate PRD (RFC-0009 §3 makes E2E encryption a non-goal for v0). R1 must not silently rewrite that clause. |

## Northstar

- **Metric:** Count of the feature's six shipped outcomes that hold: the
  `Local store` row states the cap beside the bytes (default and saved); a valid
  cap saves through `set_settings` unrounded with the rest of the profile intact;
  values `normalize` rewrites or the store cannot hold are refused without
  writing; picking a `Keep captures` window persists it (`Forever` as `null`);
  stored out-of-list and zero windows render as stored without being newly
  offered; and the committed Privacy screenshot exists and the PRD embeds it
- **Command:** `bash scripts/northstar/set-the-store-policy.sh` → one number on
  stdout, exit 0 only at the target (anchors itself to the repo root and prints
  `0` with a non-zero status if it cannot find it; runs the nine named tests in
  `shell/ui/e2e/store-policy.spec.ts` once through Playwright's production-build
  harness, counting a test only when the list reporter marks that exact test ✓;
  diagnostics on stderr name a failed leg and its missing test; the sixth leg
  checks the shipped screenshot and the PRD's embed)
- **Target:** 6
- **Last measured:** 6 — 2026-12-23

## 3. Requirements

- [x] R1 — When the Privacy section draws the `Local store` row, it shall state
  the cap the store trims to beside the bytes it holds (`3.2 GB of 5.0 GB
  across 4,210 captures …`), and keep every other clause of the sentence —
  including `encrypted at rest` — as it is today.
  · evidence: docs/evidence/2026-12-11/set-the-store-policy/R1.md
  - Serves: the ceiling that deletes captures is invisible until it deletes one.
  - Gate: `pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts -g "shows the cap"` → `1 passed`
- [x] R2 — When the person changes the cap and commits the field, the row shall
  persist the value as `quota_gb` through `set_settings` (sending the full
  settings object, as `setField` does), and a value that is not a positive
  finite number — `0`, a negative, `NaN` or `Infinity`, exactly what
  `settings.rs:323-325` rewrites — shall be refused in the row with a reason
  while the saved cap stays unchanged. A positive finite value including `0.5`
  is accepted, not rounded up or replaced.
  · evidence: docs/evidence/2026-12-11/set-the-store-policy/R2.md
  - Serves: the only way to set the cap today is a hand edit of `settings.json`, and `normalize` would silently replace a mistaken value with 5 GiB.
  - Gate: `pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts -g "persists the cap"` → `1 passed`
  - Gate: `pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts -g "refuses the caps normalize rewrites"` → `1 passed`
- [x] R3 — When the person picks a `Keep captures` window, the row shall
  persist it as `retention_days` through `set_settings` — `null` over IPC for
  `Forever` (stored as the key's absence, `settings.rs:268-269`), and the chosen
  day count otherwise — and shall show the picked window after the save. A
  stored window outside the four choices, such as a hand-edited `14`, shall
  render as its own day count (`14 days`) and be offered as a choice, so the
  row neither shows a window it did not pick nor snaps the value to a listed
  one. A stored `0` shall render as `0 days` — it is what the trim reads, and
  the cutoff is `now` (`capture_store.rs:744-751`) — and shall not be offered
  as a choice, so that value can be seen and replaced but never newly picked.
  · evidence: docs/evidence/2026-12-11/set-the-store-policy/R3.md
  - Serves: the opt-in auto-delete window RFC-0003 §4.7 describes has no way to be opted into.
  - Gate: `pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts -g "persists the window"` → `1 passed`
  - Gate: `pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts -g "shows a window outside the list"` → `1 passed`
- [x] R4 — The PRD shall show the Privacy section after this change.
  · evidence: docs/evidence/2026-12-11/set-the-store-policy/R4.md
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-11/set-the-store-policy/ui-store-policy.png` → exit 0

### Baseline gate

Every requirement also satisfies `bash ~/.orca/automations/nova-ai-loop/gate.sh`
printing `GATE: PASS`. R1–R3 touch the UI build the baseline gate does not run,
so the run that lands them also runs `pnpm --dir shell/ui build` (the Playwright
gate builds the production bundle through its own `webServer`). R4's image is
produced by the capture tool, run against the dev server.

## 4. Visual

![The Privacy section of Settings with the local store's cap and Keep captures window beside the store size and the Delete all button](docs/evidence/2026-12-11/set-the-store-policy/ui-store-policy.png)

The embed points at the image the run that implements R4 captures and commits:
a proposal PRD merges without its evidence, and R4's `test -s` gate is what
proves the image once the control exists. The row is `#privacy` in the Settings
window (`SettingsWindow.tsx:1086`). The
image shows the `Local store` row with a non-default state so both controls are
legible — a cap other than the 5 GiB default, and a finite `Keep captures`
window — beside the size line R1 extends and the `Delete all…` button that
stays. The group seeds `get_settings` and `capture_store_stats` through the same
`window.__TAURI_INTERNALS__.invoke` boundary the other groups use, because a
browser has no shell behind the window; the rows and their words are the
shipping `SettingsWindow`.

```
pnpm --dir shell/ui dev
node shell/ui/scripts/capture-design-screens.mjs --only store-policy \
  --out docs/evidence/2026-12-11/set-the-store-policy
```

`--only store-policy` is a new group in that script, beside `answer-length` and
`language`: it shoots `#privacy` in the dawn theme at `SETTINGS_SIZE`. The
embed keeps the repo-root `docs/…` form `prd-check` requires, for the reason
`make-the-answer-length-count` §4 records.

## 5. Out of scope

- The `encrypted at rest` clause: whether the store's protection should be
  stated that way is its own question (RFC-0009 §3 makes E2E encryption a
  non-goal for v0). R1 preserves the clause; this PRD does not judge it.
- The tray's trim report (`notice-the-trim-in-the-tray`) and the trim's LRU
  order: both shipped and neither moves.
- Deleting one capture. RFC-0003 §4.7 names delete-all, delete-day and pin as
  the controls; a single-capture delete is a new decision and a different PRD.
- Per-scope caps (region vs full screen), a cap in bytes, or a cap per display.
- Changing whether the cap is soft or hard, or what happens to pinned captures
  when the cap is passed — `trim-the-capture-store` R3 fixes that and it stays.
- Surfacing the same two numbers in onboarding: onboarding already states what
  is stored (RFC-0009 §4.5); this PRD does not extend that step.
- Any Rust change to `settings.rs`, `capture_store.rs` or the command list.

## 6. History

- 2026-12-11 — PRD written. Found by reading `settings.rs` against the Settings
  window: `retention_days` and `quota_gb` are stored, normalised, written back
  by the window, and consumed by the store's trim, while `git grep -i -E
  'quota|retention' shell/ui/src` exits 1 — neither key is named in the UI.
- 2026-12-11 — Review round one (nova-ruoxi, PR #107): the `0.5` example named a
  value `normalize` keeps, so §2 and R2 now refuse exactly the four values it
  rewrites (`0`, negative, `NaN`, `Infinity`); R3 states what a stored window
  outside its list renders as; `set_settings` and the caller-side preservation
  are quoted with file:line; `Forever` is `null` over IPC and absent on disk; §4
  records that the evidence image lands with the implementing run.
- 2026-12-11 — Review round two (nova-ruoxi, PR #107, approved with findings):
  R2 and R3 each name a second behaviour, so each now carries a second `Gate:`
  for it (refusal, out-of-list window) instead of resting both on one test;
  `set_settings`, `lib.rs:83` and the `setField` spread are quoted with their
  command output rather than named; R3 states that a stored `0` renders as
  `0 days` and is not offered, since nothing normalises the window and the trim
  already cuts at `now`; the `normalize` citation is `323-325` everywhere and
  §1's `335-339` block is printed in full.
- 2026-12-11 — R2 landed: the `Local store` row carries a `Storage cap in GB`
  field and `Save cap`, writing `quota_gb` with the full profile through
  `set_settings`; the values `normalize` rewrites (`0`, a negative, `NaN`,
  `Infinity`) are refused in the row with the reason and nothing is written,
  while `0.5` is saved as typed. R1's sentence re-renders the new cap, and
  `pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts` is 5
  passed. R3 and R4 stay open.
- 2026-12-11 — R1 landed: the `Local store` row states the cap the store trims to
  beside the bytes it holds (`2.0 GB of 5.0 GB across 2 captures · encrypted at
  rest.`), read from the saved profile's `quota_gb` and falling back to the 5 GiB
  default for a profile that carries none or a value `normalize` rewrites. The
  controls R2 and R3 add are not built yet, so their boxes stay open.
- 2026-12-11 — R3 landed: the `Local store` row gains a `Keep captures` select
  (`Forever`, `7 days`, `30 days`, `90 days`) writing `retention_days` through
  `set_settings`, with `Forever` as `null` over IPC. A stored window outside the
  list renders as its own choice instead of snapping to one, and a stored `0`
  renders as a disabled `0 days` that can be replaced but never newly picked.
  `pnpm --dir shell/ui exec playwright test e2e/store-policy.spec.ts` is 8
  passed. R4 stays open.
- 2026-12-11 — R4 landed: `capture-design-screens.mjs` gains a `store-policy`
  group that seeds `get_settings` (`quota_gb: 12`, `retention_days: 30`) and
  `capture_store_stats` through the invoke boundary and shoots `#privacy` in the
  dawn theme, so the PRD's image shows the row with both controls off their
  defaults beside the size line. Every requirement is ticked.
- 2026-12-16 — Northstar added and measured at 6/6: the nine named tests in
  `shell/ui/e2e/store-policy.spec.ts` pass through the production-build
  Playwright harness and the committed Privacy screenshot exists and is embedded
  in §4, all counted by `bash scripts/northstar/set-the-store-policy.sh`.
- 2026-12-20 — Northstar remeasured at 6/6. Auditing the Local store row while
  at target found `Save cap` and `Keep captures` persisted optimistically and
  swallowed a rejected `set_settings`, leaving a refused cap or window shown as
  saved; both now roll back to the saved value and show the shell's reason, with
  `rolls back the cap and window when the shell refuses the write` added to
  `shell/ui/e2e/store-policy.spec.ts` (failed before, passes after).
- 2026-12-23 — Northstar remeasured at 6/6. Auditing the Local store row while
  at target found two overlapping refused policy writes rolled back to the
  first refused pick instead of the saved policy (a second refusal could show
  `7 days` while the store still held `Forever`). The row now restores only the
  field the refused write touched to the last policy the shell confirmed saved,
  with `keeps the saved policy when overlapping writes are refused` added to
  `shell/ui/e2e/store-policy.spec.ts` (failed before, passes after).
- 2026-12-23 — Review on PR #250 (nova-ruoxi, approved with non-blocking
  findings): confirmed `VaultRow`'s `onSaved` receives the full profile
  `set_vault_path` returns from its locked update (`settings.rs:611-624`) and
  that `set_settings` emits `settings:changed` (`settings.rs:719`) so
  `applyFromShell` backstops the saved-policy ref. A success confirmation now
  records only the field the write changed and only while the row still shows
  its value, so a shell event that lands first keeps its other policy field;
  `keeps a shell-reported policy when an earlier write resolves late` in
  `shell/ui/e2e/store-policy.spec.ts` failed before and passes after.
