# RFC-0015 — Ruoxi in the Dock: one mark, and a tile that wears it

- **Status:** Draft for review
- **Author:** Maxxoto
- **Parent:** [RFC-0002](RFC-0002-platform-shell.md) (Platform Shell & Lifecycle) — this RFC
  **amends** its §3 goal "no Dock/taskbar clutter" (`RFC-0002:32`) and its §4.2 bullet
  "activation policy set to accessory (no Dock icon, no taskbar button)" (`RFC-0002:67-68`)
- **Relates to:** [RFC-0001](RFC-0001-desktop-companion.md) (the companion's identity) ·
  [RFC-0003](RFC-0003-screen-capture.md) (the overlay and panel must still cover another
  app's fullscreen Space — §4.3 run 3 is that promise) · [RFC-0009](RFC-0009-privacy-offline.md)
  (unaffected: a tile renders nothing about the store, the cloud state or a capture)
- **Covers (PRD):** none yet — §9 lists the four requirements the PRD must carry; that PRD is
  `docs/prd/ruoxi-in-the-dock.md`, written from §9 before any code lands. Standalone until
  then, so `rfc-check` treats this as a decision document with no queued feature.
- **Measured on:** macOS 26.0.1 (25A362), Apple M4 — the checked-in icon set at
  `shell/src-tauri/icons/` and the mark at `assets/ruoxi.png`
- **Milestone:** post-M3, **lowest priority in the backlog** — cosmetic, blocks no question a
  person asks the app; see §10

---

## 1. Summary

Ruoxi has a face, and the app does not wear it on the one surface a person looks at to answer
"is she running?". The artwork the README opens with (`README.md:4`,
[`assets/ruoxi.png`](../../assets/ruoxi.png)) is a 512×512 squircle-framed crop: 414 px of
content inside the 512 px canvas and a light bezel ~16 px wide. The icon set the bundle ships
(`shell/src-tauri/tauri.conf.json:34-39`, `shell/src-tauri/icons/icon.png`) is a **different
export of the same art** — 1024×1024, an 824 px content box (Apple's 824/1024 grid), no bezel.
Aligned on their content boxes, the two disagree by 57 of 255 per channel:

```
$ uv run --with pillow --python 3.12 python -c "..."
mean abs diff per channel: 57.43  max: 255
$ sips -g pixelWidth -g pixelHeight assets/ruoxi.png shell/src-tauri/icons/icon.png
assets/ruoxi.png: 512 x 512        shell/src-tauri/icons/icon.png: 1024 x 1024
$ python3 -c "...getchannel('A').getbbox()"
assets/ruoxi.png              (49, 49, 463, 463)   # 414 px of art, framed
shell/src-tauri/icons/icon.png (100, 100, 924, 924) # 824 px of art, unframed
```

So two marks ship and no document says which one is *the* mark. Neither appears in a Dock or a
taskbar either, and that part **was** decided: the app is accessory from launch —
`<key>LSUIElement</key><true/>` at `shell/src-tauri/Info.plist:14-15`, with the reason written
above it at `Info.plist:9-13` — and `app.set_activation_policy(tauri::ActivationPolicy::Accessory)`
at `shell/src-tauri/src/lib.rs:154` is the only such call in the crate. `lib.rs:4` states the
consequence as a promise ("no Dock icon — AC-01"), RFC-0002 repeats it at `:32` and `:67-68`
— both now carry the back-pointer to this RFC, added in this proposal —
`docs/DESIGN.md:554-555` repeats it again, and `docs/ruoxi_prd.md:182` is its product half.

**The decision:** the framed mark the README already shows becomes the single source of every
app-icon raster, and the app wears it as a Dock tile for the life of the process — behind a
`dock_icon` setting that is **on by default** — while the menu bar keeps its 16 pt template
glyph, because at that size the art is a blob and the glyph is not (§4.1 measures both). The
tile earns its place by being clickable: clicking it shows the panel, which today's shell has
no handler for (`lib.rs:378` is the one-argument `.run(…)`, so nothing listens for
`RunEvent::Reopen`).

"Taskbar" here means the surface a running app puts a tile on: the **Dock** on macOS. The
Windows taskbar is the same surface with an `.ico`, and it ships when Windows packaging does —
the bundle builds a `dmg` and nothing else (`tauri.conf.json:27-29`) — so it is out of scope
(§3).

## 2. Motivation

- **The first mark a person meets is not the mark the app carries.** The README's hero image
  is the framed crop; Finder, the DMG and the About-less bundle carry the unframed one. A
  screenshot in a review, a Finder window and the README disagree by 57/255 per channel, and
  nobody can point at a commit that says which is wrong.
- **The only always-visible surface cannot carry the art.** The menu bar shows an 18 pt
  template glyph (`icons/tray/tray-idle-template@2x.png`, a 36×36 raster for the design's
  16 pt glyph — `tray.rs:195-197`), 23.1 % ink, tinted by the OS. Downscaled to the Dock's
  smallest tile (16 px) the mark's 414 px content box is 16 px of art and the 16 px bezel is
  half a pixel; downscaled to the tray's 22 pt it is a blue blob. Measured, both at 1:1:
  ```
  $ sips -Z 22 /tmp/ruoxi.iconset/icon_512x512.png --out /tmp/mark22.png  # face not separable
  $ open shell/src-tauri/icons/tray/tray-idle-template@2x.png            # 36², one shape
  ```
  The art belongs where there is room for it; the menu bar is not that place.
- **An icon set nobody can regenerate drifts.** The set was added once, by hand
  (`4110555 chore: enable bundling and add the app icon set`), and no script produces it.
  `shell/README.md:96-98` already claims the set is "from the mark in `assets/ruoxi.png`
  (512² — swap in a ≥1024² source before release)", and §1 measures that the checked-in 1024
  art is not that file. A claim in prose drifts; a generator plus a check does not.
- **Two identity surfaces are missing for the price of one setting.** A Dock tile is also the
  ⌘-Tab entry, the Force Quit row, and the thing a screenshot of this Mac shows. Today a
  reviewer cannot see that Ruoxi is running at all.
- **Who pays for leaving it as it is:** nobody waiting on an answer — which is why this is last
  in the queue (§10) — and every reader of the repo, who meets two marks and no decision.

## 3. Scope

### In

1. `scripts/build-icons.sh` — generates `shell/src-tauri/icons/` from `assets/ruoxi.png`
   (`sips` + `iconutil`, macOS-only, output checked in).
2. `scripts/verify_icons.py` — stdlib only: every size the bundle config names exists, is the
   declared pixel size, every slice in `icon.icns` matches its PNG, and the largest raster is
   the mark — its alpha bounding box matches `assets/ruoxi.png`'s box scaled to that canvas
   within 1 px, and its mean channel difference against the mark (box-downscaled 1:1) is under
   2/255. That comparison is what makes §6's drift row true: a sizes-and-slices check alone
   passes a set built from the wrong export.
3. A `dock_icon` setting (bool, default `true`), read at `setup()` to pick
   `ActivationPolicy::Regular` or `Accessory`, with `NSApplication.setApplicationIconImage` so a
   dev run (no bundle, therefore no `icon.icns`) wears the mark too.
4. `RunEvent::Reopen` → `panel::show` (`panel.rs:473`), so the tile is a control and not a
   picture.
5. One settings row, in the existing **Appearance** section (`SettingsWindow.tsx:1332`).

### Out

- **The character art in the menu bar.** Measured illegible at 16–22 pt (§2), and a colour
  raster breaks the template tinting the tray states rely on — `DESIGN.md:507-509`: "the glyph
  carries shape … the checkbox carries the words".
- **The Windows taskbar and its `.ico`.** No Windows bundle exists to carry it
  (`tauri.conf.json:27-29`); regenerating the `Square*Logo.png` and `StoreLogo.png` set is a
  follow-up ticket for the day the bundle targets Windows, and it needs no RFC of its own.
- **New artwork.** This RFC reuses the mark that already ships; whether a ≥1024² source exists
  is Q1 in §7 and it blocks nothing but the largest icns slice's sharpness.
- **Dock badges, bouncing, progress, a Dock menu.** Each is a separate decision with its own
  state to keep true (`DESIGN.md:359-374` pairs every state with an icon *and* a word; a badge
  is a third channel nobody asked for).
- **The tray's three state glyphs** (`tray.rs:171-217`). Unchanged, by design.

## 4. Detailed Design

### 4.1 What the system does today

| Surface | Art | Evidence |
| --- | --- | --- |
| README hero | framed 512² crop, 414 px content, ~16 px light bezel | `README.md:4`, `assets/ruoxi.png` |
| Bundle / Finder / DMG | unframed 1024² crop, 824 px content, no bezel | `tauri.conf.json:34-39`, `icons/icon.png` |
| Menu bar | 16 pt black-on-alpha template glyph, 3 states | `tray.rs:197-217`, `icons/tray/*` |
| Dock / taskbar | **nothing** — the app is accessory from launch | `Info.plist:9-15`, `lib.rs:154` |
| ⌘-Tab, Force Quit | **absent** for the same reason | `lib.rs:4` |

The bezel, measured on the centre row of `assets/ruoxi.png` (alpha 0 until x=50, light frame
x=51-66, art from x=67):

```
$ uv run --with pillow python -c "...row y=256..."
48 (1,1,1,0) 51 (144,150,174,187) 52 (144,154,186,255) … 66 (148,154,180,255) 67 (54,67,112,255)
```

16 px of bezel at 512 is 3.1 % of the canvas: 32 px at 1024, **1 px at 32 px**, and half a pixel
at 16 px. That is the whole reason §4.3 run 5 exists.

The icon set ships the four rows the config names (`tauri.conf.json:34-39`) at the sizes those
rows imply, and the icns carries ten slices, 16 → 1024 (run from `shell/src-tauri/`):

```
$ sips -g pixelWidth icons/{32x32,128x128,128x128@2x,icon}.png | awk '/\.png$/{f=$1} /pixelWidth/{print f, $2}' | sed "s|$PWD/||"
icons/32x32.png 32
icons/128x128.png 128
icons/128x128@2x.png 256
icons/icon.png 1024
$ iconutil -c iconset icons/icon.icns -o /tmp/i.iconset && ls /tmp/i.iconset | paste -sd' ' -
icon_128x128.png icon_128x128@2x.png icon_16x16.png icon_16x16@2x.png icon_256x256.png icon_256x256@2x.png icon_32x32.png icon_32x32@2x.png icon_512x512.png icon_512x512@2x.png
```

macOS reads the icns; the PNG rows are what the Windows and Linux bundles would use. No
`icon_*.png` iconset is checked in, so the icns cannot be regenerated except by resizing
`icons/icon.png` — the unframed export this RFC replaces (§1) — and `icons/64x64.png` sits in
the tree without a config row naming it. The generator therefore produces the rows the config
names **and** the ten-slice iconset from `assets/ruoxi.png`, instead of reproducing the shape
the files happen to have today.

### 4.2 The decision

**The README mark is the mark, the icon set is generated from it, and the app wears it as a Dock
tile — Regular from launch when `dock_icon` is on, Accessory when it is off — with the tile
click showing the panel.**

The options that lost:

| Option | Cost | Why rejected |
| --- | --- | --- |
| Keep accessory, ship the mark only in Finder and the DMG | one doc edit | Nothing appears where the request asked for it; the "is she running?" question keeps only a 16 pt glyph for an answer |
| A tile always, no setting | zero new rows | Hardcodes a policy for the person who chose Ruoxi because it stays out of the way (AC-01); the escape costs one row and one unit test, and `settings.rs:214-218` already shows the shape |
| Regenerate the set, keep the accessory policy | half the work | Two surfaces still disagree: the framed README art and an unframed tile — exactly the 57/255 gap §1 measured |
| The character art in the menu bar | free | Measured illegible at 16–22 pt (§2) and it breaks the template tinting the state glyphs depend on (`DESIGN.md:507-509`) |
| Toggle the policy on every panel open/close — a tile "while she is here" | reorder window creation on every open | `Info.plist:9-13` says `canJoinAllSpaces` is only honoured for windows created under the accessory policy, and the panel is created at runtime, so every toggle has to be ordered around a window creation — a bug surface for a cosmetic gain, plus a ⌘-Tab entry that flickers |
| **Regular from `setup()`, one setting, one Reopen arm** | one row, one policy line, one match arm | — (chosen) |

The policy is chosen before any window exists: `tauri.conf.json:20` configures none
(`"windows": []`), the panel is created by `panel::show` (`panel.rs:473`), and the overlay by
`start_region_capture`, so `setup()` is still the first thing to run in both cases.

`Info.plist` keeps `LSUIElement` (`:14-15`). It sets the launch default and nothing else; the
promotion to Regular happens in `setup()`, so a build that fails to reach `setup()` is a
menu-bar app, never a headless one with a tile.

### 4.3 Measurement protocol

Every run is on this Mac, from a release bundle of this tree, with the setting flipped and the
app restarted (the policy is read once at `setup()`).

| # | What it settles | Command / action | Pass looks like |
| --- | --- | --- | --- |
| 1 | the tile exists only when asked | `lsappinfo info -only ApplicationType "$(lsappinfo find bundleid=com.ruoxi.shell)"` | `"ApplicationType"="Foreground"` with `dock_icon: true`, `"UIElement"` with `false` (the command already answers `"UIElement"` for Control Center and the Dock — verified) |
| 2 | the tile is the generated raster, not a re-crop | screenshot the Dock at Retina 2×, crop the tile, diff against `icons/128x128@2x.png` | mean channel difference < 2/255 |
| 3 | **the panel still covers another app's fullscreen Space** | fullscreen a second app, then the tray's **Show Result Panel** (`tray.rs:385`) | the panel is visible on that Space, above the fullscreen app |
| 4 | a Regular policy does not steal focus at launch | `lsappinfo info -only name "$(lsappinfo front)"` before and after a cold launch | the frontmost app's name is unchanged |
| 5 | the mark survives 16 and 32 px | `sips -Z 16` and `sips -Z 32` on the generated 512, viewed at 1:1 | the face is not a smudge at 32; the 16 slice is legible enough to pick out of a Dock |

**Run 3 is the gate, not run 1.** If the panel stops joining a fullscreen Space under Regular,
`dock_icon` ships **off** by default in the same PRD and §11 records the measurement — the
artwork half of this RFC is unaffected, and the escape is the row that exists anyway. That is
the one number this RFC lets change its own decision.

Runs 1–2 are also the PRD's own gates (§9), so they run again on every branch that touches the
icon set.

### 4.4 Packaging

- **Ships:** the regenerated `shell/src-tauri/icons/` set, checked in, plus `scripts/build-icons.sh`
  and `scripts/verify_icons.py`. The build carries what it carries today — `tauri.conf.json:34-39`
  unchanged in shape, the icns still the macOS path — so no new crate feature, no new
  dependency, no change to bundle size beyond bytes.
- **Not carried:** a second source of the art. `assets/ruoxi.png` is the only input; Q1 in §7
  asks for a larger one, and until it exists the 1024 icns slice is a 2× interpolation of a
  512 source (today's checked-in art is a different export, so it is not even that).
- **Dev runs:** `shell/dev.sh` runs the raw binary, so there is no bundle and no `icon.icns`;
  the `applicationIconImage` assignment in §3 item 3 is what makes `cargo tauri dev` show the
  mark instead of the generic executable.
- **Toolchain:** `sips` and `iconutil` ship with macOS 10.15+, the bundle's own floor
  (`tauri.conf.json:31`). The generator is a local tool; the verifier is stdlib Python so it
  runs in the gate on any machine.

### 4.5 Rollback

1. `dock_icon: false` in the settings JSON (or the one row) returns the app to accessory on the
   next launch: `settings.rs`'s `#[serde(default = …)]` keeps a profile written before the field
   existed valid, and `set_activation_policy(Accessory)` at `lib.rs:154` is the code path the
   app had until this RFC.
2. The rasters are checked in, so `git revert` of the icon commit restores the previous bundle
   icon with no toolchain and no rebuild step beyond the normal one.
3. Nothing is written to the capture store, the memory store or the wire, so there is no data
   migration in either direction.

## 5. Interfaces and data structures

| Name | Kind | Where | What |
| --- | --- | --- | --- |
| `dock_icon` | settings key, bool, default `true` | `settings.rs` (`Settings`, beside `launch_at_login` at `:214-218`) | whether the app is Regular or Accessory |
| `default_dock_icon()` | fn → `true` | `settings.rs` | the default, in one place, `#[serde(default = "default_dock_icon")]` |
| `dock_icon` row | UI toggle, section `#appearance` | `SettingsWindow.tsx:1332`, shape of `launch_at_login` at `:55`, `:76`, `:361-362` | the person's switch |
| `ruoxi: activation policy regular\|accessory` | one log line | `lib.rs` `setup()` | which policy this launch chose, and why |
| `RunEvent::Reopen { has_visible_windows, .. }` | match arm | `lib.rs:378` | `panel::show(app)` in **both** arms: with nothing open it opens the panel; with the panel open but buried on another Space it orders it front again (`orderFrontRegardless`, `panel.rs:339-455`), which is the click a person actually makes. `has_visible_windows` picks only the log line. |
| `NSApp.setApplicationIconImage` | call, macOS only | `lib.rs` `setup()` | the dock/taskbar art without a bundle |
| `scripts/build-icons.sh` | script | `scripts/` | `sips` + `iconutil` from `assets/ruoxi.png` |
| `scripts/verify_icons.py` | script, stdlib only | `scripts/`, called from `tests/unit/test_verify_icons.py` | sizes, slices, and the mark's content grid — **828/1024, inset 98 px**, because the framed mark's 414 px box in 512 doubles on a 1024 canvas (§1, §4.1); the 824/1024 grid belongs to the unframed export this RFC replaces |

## 6. Risks and failure modes

| Risk | How it shows up | Mitigation |
| --- | --- | --- |
| The panel stops covering another app's fullscreen Space once the app is Regular | press the hotkey over a fullscreen app and the panel opens behind it — RFC-0003's promise quietly gone | §4.3 run 3, run before the default ships; if it fails, `dock_icon` defaults to `false` and §11 records it |
| A Regular policy activates the app at launch and eats a keystroke meant for the frontmost app | the first chord after login lands nowhere, or the panel opens over a meeting | §4.3 run 4; the panel's own non-activating design is untouched (`DESIGN.md:556-558`) |
| The tile is a dead click | a person clicks Ruoxi's tile and nothing happens | R4's Reopen arm; the same click on a windowless accessory app did nothing before either, so this is the requirement, not a nicety |
| The icon set drifts from the README again | the Finder icon and the README hero differ, in a screenshot, in review | `scripts/verify_icons.py` compares the largest raster to `assets/ruoxi.png` — content box, then mean channel difference (§3 In 2) — on every gate instead of a sentence in `shell/README.md` |
| Dev builds show the generic executable tile | `cargo tauri dev` shows a nameless blue tile, and the reviewer cannot tell whether the art is right | `applicationIconImage` at launch (§3 item 3) |
| The 16 px bezel reads as a smudge | the smallest Dock size (tile scaled down) has a grey hairline around the face | §4.3 run 5; the generator keeps a bezel-free 16 px slice if it does |
| AC-01 is read as forbidding a tile | a reviewer rejects the PR citing `ruoxi_prd.md:182` | the back-pointer to this RFC lands in this proposal (`RFC-0002:32`, `:67-68`), so the decision document never promises the opposite once merged; `lib.rs:4` and `DESIGN.md:554-555` describe the code as it ships, so they move with the implementation PR. AC-01's own words are "no Dock/taskbar **window** clutters my desktop" — a tile is not a window |
| A 1024 tile interpolated from a 512 source looks soft on a 5K display | the largest Dock size is visibly less sharp than the README hero | Q1 in §7; not a blocker, and the 128/256 slices a Dock actually uses are downscales anyway |

## 7. Open questions

1. **Is there a ≥1024² source of the mark?** `shell/README.md:97` asks for one and
   `assets/ruoxi.png` is 512². Maxxoto, before the PRD's R1 lands; it blocks only the sharpness
   of the 1024 icns slice, never the decision.
2. **Bezel or no bezel at 16 px?** Answered by §4.3 run 5, by whoever runs it, with the render
   saved as evidence under `docs/evidence/<date>/ruoxi-in-the-dock/`.
3. **Should the tile hide while a capture overlay is up?** No — the overlay covers the screen
   above the Dock and the policy is per process; nothing to build, recorded so it is not
   relitigated.

## 8. Dependencies

| Dependency | Kind | Version or pin | Why |
| --- | --- | --- | --- |
| `tauri` | crate | `2`, `image-png` feature (`shell/src-tauri/Cargo.toml:11`) | `Image`, `TrayIcon`, `set_activation_policy`, `RunEvent` |
| `sips`, `iconutil` | system tools | macOS 10.15+ (`tauri.conf.json:31`) | resize and icns assembly, once, offline |
| `python3` | runtime | stdlib only | `scripts/verify_icons.py`, so the gate needs no `uv` download |
| [RFC-0002](RFC-0002-platform-shell.md) | RFC | amended by this one | it owns the tray/lifecycle decision this modifies |

## 9. Acceptance mapping

The PRD this RFC asks for — `docs/prd/ruoxi-in-the-dock.md`, `surface: shell`, `rfc:` this
file — carries exactly these four requirements.

| RFC section | Decision | PRD requirement | Gate |
| --- | --- | --- | --- |
| §3 In 1, §4.4 | the icon set is generated from `assets/ruoxi.png` and checked in | `R1` | `bash scripts/build-icons.sh && python3 scripts/verify_icons.py` → `ICONS OK` |
| §4.2 | `dock_icon` (default on) picks the activation policy before any window exists | `R2` | `lsappinfo info -only ApplicationType "$(lsappinfo find bundleid=com.ruoxi.shell)"` → `"Foreground"` with the switch on, `"UIElement"` with it off |
| §3 In 3 | a dev run wears the mark, not the generic executable | `R3` | the app's own tile in `cargo tauri dev` matches `icons/128x128@2x.png` (§4.3 run 2: mean diff < 2/255) |
| §3 In 4 | clicking the tile shows the panel, open or buried | `R4` | click the tile with no window open → the panel appears; click it with the panel buried on another Space → the panel comes forward; `cargo test --lib` covers the match arm's decision fn |

## 10. Milestone alignment

Post-M3, cosmetic, and **last**: it lands after every open PRD in `docs/prd/` — including
`shop-keeper` — because it changes no answer a person receives from the app and blocks nothing
downstream. Its own order inside the milestone: the generator and the verifier first (they are
reviewable in isolation and turn §1's 57/255 into a number a gate prints), the setting second,
the policy and the Reopen arm third, and the PRD's tick only after §4.3 run 3 passes.

If the queue never reaches it, the cost is a missing icon, two marks in the repo, and this
document — which is a smaller cost than shipping it on a guess about fullscreen Spaces.

## 11. Changelog

- 2026-12-11 — RFC written: the decision, the six options that lost, and the five runs that
  measure it. No code.
- 2026-12-11 — Review round one (nova-ruoxi, PR #103, approved with findings): the verifier's
  grid is the framed mark's **828/1024 (98 px inset)**, not the unframed export's 824, and the
  mark comparison §6 credited is now specified in §3 In 2 so the check delivers the claim;
  §4.1's icon-set paragraph is measured — four config rows present, no `icon_*.png` iconset to
  rebuild the icns from — instead of claiming a missing 512 row; §5 specifies the Reopen arm for
  a panel that is open but buried, not only for an empty desktop; the RFC-0002 back-pointer
  lands in this proposal, with `lib.rs:4` and `DESIGN.md` left to the implementation PR; §9
  cites `§3 In N` rather than subsections §3 does not have.
