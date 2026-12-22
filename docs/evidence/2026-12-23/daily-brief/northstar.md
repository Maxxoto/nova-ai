# Northstar — daily-brief

- **Requirement:** `measure` job — the northstar was due a measurement (last recorded 2026-12-20).
- **Metric:** Count of the retired brief's three surfaces confirmed absent from the shipping app: the Rust brief module and its tray line and card window, the React brief card and capture view, and the sidecar `session.brief` method
- **Target:** 3

## Command

Run from the repository root:

```bash
root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; present() { test -e "$1" || return 1; if test -d "$1"; then test -n "$(git ls-files -- "$1")"; else git ls-files --error-unmatch "$1" >/dev/null 2>&1; fi; }; nomatch() { git grep -q "$@"; rc=$?; test "$rc" -eq 1; }; n=0; if present shell/src-tauri/src && present shell/src-tauri/src/tray.rs && present shell/src-tauri/src/panel.rs && test ! -e shell/src-tauri/src/brief.rs && nomatch -E -i 'crate::brief|mod brief;|daily[ _-]brief' -- shell/src-tauri/src && nomatch -i brief -- shell/src-tauri/src/tray.rs shell/src-tauri/src/panel.rs; then n=$((n+1)); fi; if present shell/ui/src && present shell/ui/scripts && test ! -e shell/ui/src/components/brief/DailyBrief.tsx && nomatch -E -i 'DailyBrief|BriefCard|components/brief|view=brief|daily[ _-]brief' -- shell/ui/src shell/ui/scripts && b=$(git ls-files -- ':(glob)shell/ui/src/**/*[Bb]rief*') && test -z "$b"; then n=$((n+1)); fi; if present src/app/interfaces/sidecar && present tests && nomatch -E -i '"session\.(daily_)?brief"|async def _brief|_parse_brief_json|daily[ _-]brief' -- src/app/interfaces/sidecar tests; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 3
```

## Output

```text
3
```

Exit status `0`.

## Verdict

PASS — measured `3` against target `3` on 2026-12-23.

## Refinement check (user-visible path)

The feature is retired, so there is no brief control, window or tray item in the shipping
app to audit. The remaining `brief` matches in `shell/` and `shell/ui/src/` belong to the
separate research-assistant result brief (`research-assistant`), not to the retired daily
brief; no `daily-brief`/`DailyBrief`/`BriefCard`/`session.brief` label or method remains.
Nothing to fix test-first; the metric confirms all three removed surfaces stay absent.

## Gate

```text
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
142 passed, 10 warnings in 37.51s
ALL CHECKS PASSED
rust: 379 passed
GATE: PASS
```

## Review follow-up (2026-12-23)

After review, the guard moved to `scripts/verify-northstar-daily-brief.sh` so it can be
reviewed, tested and run by the repository gate. The measurement was re-run at the new head
with the checked-in script:

```text
$ bash scripts/verify-northstar-daily-brief.sh
3
```

Exit status `0` — measured `3` against target `3`.

The repository gate on the new head:

```text
145 passed, 10 warnings in 24.18s
ALL CHECKS PASSED
rust: 379 passed
GATE: PASS
```

## Review follow-up 2 (2026-12-23)

Addressed the APPROVED review follow-up on head `2cd580b`:

- The tray/panel leg now also catches a bare quoted `"Brief"` menu label, closing the
  scoped-pattern residual hole.
- The guard tests now cover the panel leg, the bare `"Brief"` label, and the React and
  sidecar catch directions.

Re-ran the command on the new head:

```text
$ bash scripts/verify-northstar-daily-brief.sh
3
```

Exit status `0` — measured `3` against target `3`.

Repository gate on the new head:

```text
$ bash ~/.orca/automations/nova-ai-loop/gate.sh
148 passed, 10 warnings in 34.17s
ALL CHECKS PASSED
rust: 382 passed
GATE: PASS
```
