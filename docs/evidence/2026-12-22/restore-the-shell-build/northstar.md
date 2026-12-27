# Northstar — restore-the-shell-build

- **Requirement:** measure job — the northstar was due a measurement (last measured 2026-12-19).
- **Metric:** Count of the four clean-checkout shell build guarantees that hold: the development config declares no bundle resource, packaging refuses a missing brain and reports ready when staged, the Rust unit suite compiles and passes, and all Rust test targets compile against the current crate API
- **Target:** 4
- **Last measured:** 4 — 2026-12-22

## Command

Run from the repository root:

```bash
n=0; python3 -c 'import json,sys; b=json.load(open("shell/src-tauri/tauri.conf.json")).get("bundle") or {}; sys.exit(0 if not b.get("resources") else 1)' && n=$((n+1)); uv run pytest -q tests/unit/test_package_shell.py --disable-warnings >/dev/null && n=$((n+1)); (cd shell/src-tauri && cargo test --lib >/dev/null 2>&1) && n=$((n+1)); (cd shell/src-tauri && cargo test --tests --no-run >/dev/null 2>&1) && n=$((n+1)); echo "$n"; test "$n" -eq 4
```

## Output

```text
4
```

Exit status `0`.

## Verdict

PASS — measured `4` against target `4` on 2026-12-22.

## User-visible path audit

Audited the advertised build/test path for this feature: `make shell-test`,
which the Makefile help labels "Run the Rust shell test suite". On the clean
head it failed before compiling a single test because
`shell/src-tauri/tests/capture_store.rs` was stale against the current crate API:
`capture()` omitted `NewCapture.target_pid`, and six `store.insert(...)` calls
destructured the old `(record, created)` tuple instead of `InsertOutcome`.

```text
$ make shell-test
error[E0063]: missing field `target_pid` in initializer of `NewCapture`
  --> tests/capture_store.rs:17:5
error[E0308]: mismatched types
  --> tests/capture_store.rs:38:9
...
error: could not compile `nova-shell` (test "capture_store") due to 7 previous errors
make: *** [shell-test] Error 101
```

Fixed test-first: added
`tests/unit/test_package_shell.py::test_every_rust_test_target_compiles`, which
runs `cargo test --tests --no-run` and failed on that stale target before the
fix (the test now lives in `tests/unit/test_rust_test_targets.py` so the
packaging northstar leg stays independent of Rust compilation):

```text
$ uv run pytest -q tests/unit/test_package_shell.py::test_every_rust_test_target_compiles --disable-warnings
error: could not compile `nova-shell` (test "capture_store") due to 7 previous errors
FAILED tests/unit/test_package_shell.py::test_every_rust_test_target_compiles
1 failed in 0.37s
```

Then updated `tests/capture_store.rs` to construct `NewCapture` with
`target_pid: None` and read `InsertOutcome` via struct patterns. The target and
the advertised command now pass; the full `make shell-test` summaries are shown
because quoting only the final sidecar line hid the library and capture-store
targets:

```text
$ uv run pytest -q tests/unit/test_package_shell.py --disable-warnings
8 passed in 0.21s

$ uv run pytest -q tests/unit/test_rust_test_targets.py --disable-warnings
1 passed in 0.84s

$ make shell-test
     Running unittests src/lib.rs (...)
running 361 tests
test result: ok. 359 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 2.18s
     Running unittests src/main.rs (...)
running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/capture_store.rs (...)
running 8 tests
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
     Running tests/sidecar_integration.rs (...)
running 3 tests
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 5.17s

   Doc-tests nova_shell

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

The northstar command was re-run after the fix and still printed `4` with exit
status `0`.

## Repository gate

```text
137 passed, 10 warnings in 25.58s
ALL CHECKS PASSED
rust: 359 passed
GATE: PASS
```
