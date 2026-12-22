# Northstar — capture-system-audio

**Measured:** 2026-12-20 (WIB)
**Metric:** Count of the feature's five shipped guarantees that hold (R1–R4 gates and the shipped screenshot).
**Target:** 5
**Value:** 5

## Command

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'capture-system-audio northstar: cargo test --list failed, so none of the four rust legs ran\n' >&2; for t in system_audio::tests::tap_shape_is_mono_sixteen_kilohertz_and_excludes_us meeting_audio::tests::meeting_timeline_carries_both_sides meeting_capture::tests::meeting_without_the_tap_records_the_microphone_and_says_so meeting_capture::tests::stopping_a_meeting_releases_the_tap; do if printf '%s\n' "$list" | grep -qx "$t: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then n=$((n+1)); else printf 'capture-system-audio northstar leg failed: %s\n' "$t" >&2; fi; done; if test -s docs/evidence/2026-12-10/capture-system-audio/ui-system-audio.png; then n=$((n+1)); else printf 'capture-system-audio northstar leg failed: ui-system-audio.png\n' >&2; fi; echo "$n"; test "$n" -eq 5
```

## Output

```
5
```

Exit 0 — the value is 5, at target 5.

## User-visible path audit (measure, at target)

The Settings Access row is where a one-sided meeting sends a person: the panel band says
"Microphone only — allow Screen Recording" (capture-system-audio R3). Clicking *Grant* there
opens System Settings; the row read `permissions_status` only on mount, so after granting
Screen Recording and returning to Ruoxi it still showed "Not Granted" / "Grant" — the app
lied about the permission the tap needs.

Fixed test-first in `shell/ui/src/components/settings/SettingsWindow.tsx`: the existing
`tauri://focus` listener that re-reads the store now also re-reads `permissions_status`.

Red on the old tree:

```
$ pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts -g "refreshes the Screen Recording"

  1) [chromium] › tests/settings-controls.spec.ts:419:1 › returning from System Settings refreshes the Screen Recording permission row
    Error: expect(locator).toBeVisible() failed
    Locator: locator('#access > div.flex.flex-col > div').filter({ hasText: 'Screen Recording' }).first().getByText('Granted', { exact: true })
    Expected: visible
    Timeout: 5000ms
    Error: element(s) not found

  1 failed
```

Green on this tree:

```
$ pnpm --dir shell/ui exec playwright test tests/settings-controls.spec.ts

  ✓  7 [chromium] › tests/settings-controls.spec.ts:419:1 › returning from System Settings refreshes the Screen Recording permission row (133ms)

  7 passed (4.6s)
```

## Repository gate

```bash
bash ~/.orca/automations/nova-ai-loop/gate.sh
```

```

-- Docs: https://docs.pytest.org/en/stable/how-to/capture-warnings.html
132 passed, 10 warnings in 22.53s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 356 passed
GATE: PASS
```

Verdict: PASS — northstar 5/5, measured; the permission row now reflects a grant made while
Settings was in the background.
