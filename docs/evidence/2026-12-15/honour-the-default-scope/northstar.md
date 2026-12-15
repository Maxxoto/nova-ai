# Northstar — honour-the-default-scope

- **Requirement:** northstar job — the built feature had no complete `## Northstar` metric.
- **Metric:** Count of the feature's six shipped guarantees that hold: the switch names the capture to take, an unboxed ask carries the capture it took, the scope is read at ask time, a held capture is not recaptured, a refused capture still asks, and the shipped screenshot exists.
- **Target:** 6

## Command

Run from the repository root:

```bash
n=0; root=$(git rev-parse --show-toplevel) || { echo 0; exit 1; }; cd "$root" || { echo 0; exit 1; }; list="$(cd shell/src-tauri && cargo test --lib -- --list 2>/dev/null)" || printf 'honour-the-default-scope northstar: cargo test --list failed, so no rust leg ran\n' >&2; t(){ printf '%s\n' "$list" | grep -qx "$1: test" && out=$(cd shell/src-tauri && cargo test --lib --quiet "$1" 2>/dev/null) && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; }; if t ask::tests::the_switch_names_the_capture_to_take; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: switch names the capture to take\n' >&2; fi; if t ask::tests::an_unboxed_ask_carries_the_capture_it_took; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: unboxed ask carries the capture it took\n' >&2; fi; if t ask::tests::the_scope_is_read_at_ask_time; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: scope read at ask time\n' >&2; fi; if t ask::tests::a_held_capture_is_not_recaptured; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: held capture not recaptured\n' >&2; fi; if t ask::tests::a_refused_capture_still_asks; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: refused capture still asks\n' >&2; fi; if test -s docs/evidence/2026-12-11/honour-the-default-scope/ui-default-scope.png; then n=$((n+1)); else printf 'honour-the-default-scope northstar leg failed: ui-default-scope.png\n' >&2; fi; echo "$n"; test "$n" -eq 6
```

## Output

```text
6
```

Exit status `0`.

## Verdict

PASS — measured `6` against target `6` on 2026-12-15.

The repository gate on the same tree:

```text
126 passed, 10 warnings in 22.43s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
