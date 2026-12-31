# Northstar — restore-the-shell-build

- **Requirement:** measure job — the northstar was due a measurement (last measured 2026-12-22).
- **Metric:** Count of the four clean-checkout shell build guarantees that hold: the development config declares no bundle resource, packaging refuses a missing brain and reports ready when staged, the Rust unit suite compiles and passes, and all Rust test targets compile against the current crate API
- **Target:** 4
- **Last measured:** 4 — 2026-12-27

## Command

Run from the repository root:

```bash
n=0; python3 -c 'import json,sys; b=json.load(open("shell/src-tauri/tauri.conf.json")).get("bundle") or {}; sys.exit(0 if not b.get("resources") else 1)' && n=$((n+1)); uv run pytest -q tests/unit/test_package_shell.py --disable-warnings >/dev/null && n=$((n+1)); (cd shell/src-tauri && cargo test --lib >/dev/null 2>&1) && n=$((n+1)); (cd shell/src-tauri && cargo test --no-run >/dev/null 2>&1) && n=$((n+1)); echo "$n"; test "$n" -eq 4
```

## Output

```text
4
```

Exit status `0`.

## Verdict

PASS — measured `4` against target `4` on 2026-12-27.

## User-visible path audit

Audited the advertised `make shell-test` path ("Run the Rust shell test suite")
against the clean head. It failed before compiling the tests because
`examples/meeting_probe.rs` still called the removed `meeting_capture::start()`,
and the previous compilation test only ran `cargo test --tests --no-run`, which
does not build examples:

```text
$ make shell-test
error[E0425]: cannot find function `start` in module `meeting_capture`
   --> examples/meeting_probe.rs:117:28
    |
117 |     match meeting_capture::start() {
    |                            ^^^^^ not found in `meeting_capture`
error: could not compile `nova-shell` (example "meeting_probe") due to 1 previous error
make: *** [shell-test] Error 101
```

Fixed test-first: widened
`tests/unit/test_rust_test_targets.py::test_every_rust_test_target_compiles` to
run `cargo test --no-run` (library, integration tests and examples), which failed
on the stale example before the fix:

```text
$ uv run pytest -q tests/unit/test_rust_test_targets.py --disable-warnings
FAILED tests/unit/test_rust_test_targets.py::test_every_rust_test_target_compiles
1 failed in 0.39s
```

Then restored `meeting_capture::start()` as the real-device entry point (the
module docs already referenced it, and the probe needs a meeting without a
running Tauri app) and updated `examples/meeting_probe.rs` to its current
`MeetingCapture` API:

```text
$ uv run pytest -q tests/unit/test_rust_test_targets.py --disable-warnings
1 passed in 7.07s
```

`make shell-test` now runs every advertised target green:

```text
$ make shell-test
     Running unittests src/lib.rs (target/debug/build/nova-shell/1784d4df878dffb0/out/nova_shell-1784d4df878dffb0)
running 454 tests
test result: ok. 452 passed; 0 failed; 2 ignored; 0 measured; 0 filtered out; finished in 2.39s
     Running unittests src/main.rs (target/debug/build/nova-shell/30f04f8566260cb8/out/nova_shell-30f04f8566260cb8)
running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
     Running tests/capture_store.rs (target/debug/build/nova-shell/563492ea92f8ef4f/out/capture_store-563492ea92f8ef4f)
running 8 tests
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s
     Running tests/sidecar_integration.rs (target/debug/build/nova-shell/20fc57c0fd2254dd/out/sidecar_integration-20fc57c0fd2254dd)
running 3 tests
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 7.21s

   Doc-tests nova_shell

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

The northstar command was re-run after the fix and still printed `4` with exit
status `0`.

## Repository gate

```text
162 passed, 10 warnings in 26.42s
ALL CHECKS PASSED
rust: 452 passed
GATE: PASS
```
