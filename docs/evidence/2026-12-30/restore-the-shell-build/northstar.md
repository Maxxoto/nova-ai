# Northstar — restore-the-shell-build

- **Requirement:** measure job — the northstar was due a measurement (last measured 2026-12-27).
- **Metric:** Count of the four clean-checkout shell build guarantees that hold: the development config declares no bundle resource, packaging refuses a missing brain and reports ready when staged, the Rust unit suite compiles and passes, and all Rust test targets compile against the current crate API
- **Target:** 4
- **Last measured:** 4 — 2026-12-30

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

## Audit

The advertised `make shell-test` path ran all targets green on this head
(`461 passed; 2 ignored` in the library, `8 passed` in `capture_store`,
`3 passed` in `sidecar_integration`, doc-tests `0 passed`).

The root `README.md` still sent users to a bare
`cd shell/src-tauri && npx --yes @tauri-apps/cli@2 build`, which bypasses
`tauri.bundle.conf.json` and the staged-brain check, so the produced DMG
carried no brain; its DMG section also still claimed the brain sidecar was not
bundled. A test written first
(`tests/unit/test_package_shell.py::test_root_readme_points_packaging_at_the_staged_brain_script`)
failed on the old tree:

```text
$ uv run pytest -q tests/unit/test_package_shell.py::test_root_readme_points_packaging_at_the_staged_brain_script --disable-warnings
FAILED tests/unit/test_package_shell.py::test_root_readme_points_packaging_at_the_staged_brain_script
1 failed in 0.04s
```

The README now points at `scripts/build-brain.sh` then `make shell-package` and
describes the bundled frozen brain; the test passes:

```text
$ uv run pytest -q tests/unit/test_package_shell.py --disable-warnings
9 passed in 0.19s
```

The northstar command was re-run after the change and still printed `4` with
exit status `0`.

## Verdict

PASS — measured `4` against target `4` on 2026-12-30.
