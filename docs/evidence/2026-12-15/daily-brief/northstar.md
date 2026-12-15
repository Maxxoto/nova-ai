# Northstar — daily-brief

- **Requirement:** northstar job — the built, retired feature had no complete `## Northstar` metric.
- **Metric:** Count of the retired brief's three surfaces confirmed absent from the shipping app: the Rust brief module and its tray line and card window, the React brief card and capture view, and the sidecar `session.brief` method.
- **Target:** 3 (the retirement stays complete — none of the three removed brief surfaces is back)

## Command

Run from the repository root:

```bash
root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; n=0; if test ! -e shell/src-tauri/src/brief.rs && ! git grep -q -E 'crate::brief|mod brief;' -- shell/src-tauri/src && ! git grep -q -i brief -- shell/src-tauri/src/tray.rs shell/src-tauri/src/panel.rs; then n=$((n+1)); fi; if test ! -e shell/ui/src/components/brief/DailyBrief.tsx && ! git grep -q -E 'DailyBrief|components/brief|view=brief' -- shell/ui/src shell/ui/scripts; then n=$((n+1)); fi; if ! git grep -q -E '"session\.brief"|async def _brief|_parse_brief_json' -- src/app/interfaces/sidecar tests; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 3
```

## Output

```text
3
```

Exit status `0`.

## Verdict

PASS — measured `3` against target `3` on 2026-12-15.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 28.64s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
