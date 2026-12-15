# Northstar — daily-brief

- **Requirement:** northstar job — the built, retired feature had no complete `## Northstar` metric.
- **Metric:** Count of the retired brief's three surfaces confirmed absent from the shipping app: the Rust brief module and its tray line and card window, the React brief card and capture view, and the sidecar `session.brief` method.
- **Target:** 3 (the retirement stays complete — none of the three removed brief surfaces is back)

## Command

Run from the repository root:

```bash
root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; present() { test -e "$1" || return 1; if test -d "$1"; then test -n "$(git ls-files -- "$1")"; else git ls-files --error-unmatch "$1" >/dev/null 2>&1; fi; }; nomatch() { git grep -q "$@"; rc=$?; test "$rc" -eq 1; }; n=0; if present shell/src-tauri/src && present shell/src-tauri/src/tray.rs && present shell/src-tauri/src/panel.rs && test ! -e shell/src-tauri/src/brief.rs && nomatch -E -i 'crate::brief|mod brief;|daily[_-]brief' -- shell/src-tauri/src && nomatch -i brief -- shell/src-tauri/src/tray.rs shell/src-tauri/src/panel.rs; then n=$((n+1)); fi; if present shell/ui/src && present shell/ui/scripts && test ! -e shell/ui/src/components/brief/DailyBrief.tsx && nomatch -E -i 'DailyBrief|BriefCard|components/brief|view=brief|daily[_-]brief' -- shell/ui/src shell/ui/scripts && b=$(git ls-files -- ':(glob)shell/ui/src/**/*[Bb]rief*') && test -z "$b"; then n=$((n+1)); fi; if present src/app/interfaces/sidecar && present tests && nomatch -E -i '"session\.(daily_)?brief"|async def _brief|_parse_brief_json|daily[_-]brief' -- src/app/interfaces/sidecar tests; then n=$((n+1)); fi; echo "$n"; test "$n" -eq 3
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
126 passed, 10 warnings in 22.84s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
