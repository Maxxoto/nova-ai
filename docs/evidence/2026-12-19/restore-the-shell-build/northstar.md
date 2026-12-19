# Northstar — restore-the-shell-build

- **Requirement:** measure job — the northstar was due a measurement (last measured 2026-12-15).
- **Metric:** Count of the four clean-checkout shell build guarantees that hold: the development config declares no bundle resource, packaging refuses a missing brain and reports ready when staged, the Rust unit suite compiles and passes, and the integration test target compiles against the current spawn signature
- **Target:** 4
- **Last measured:** 4 — 2026-12-19

## Command

Run from the repository root:

```bash
n=0; python3 -c 'import json,sys; b=json.load(open("shell/src-tauri/tauri.conf.json")).get("bundle") or {}; sys.exit(0 if not b.get("resources") else 1)' && n=$((n+1)); uv run pytest -q tests/unit/test_package_shell.py --disable-warnings >/dev/null && n=$((n+1)); (cd shell/src-tauri && cargo test --lib >/dev/null 2>&1) && n=$((n+1)); (cd shell/src-tauri && cargo test --test sidecar_integration --no-run >/dev/null 2>&1) && n=$((n+1)); echo "$n"; test "$n" -eq 4
```

## Output

```text
4
```

Exit status `0`.

## Verdict

PASS — measured `4` against target `4` on 2026-12-19.

## User-visible path audit

Audited the feature's packaging/check path (`make shell-package`,
`scripts/package-shell.sh --check`). `--check` named the missing
`shell/src-tauri/resources/brain/brain` and exited 1 on the clean tree, matching
its label. One friction was found on the bundling path: `tauri.conf.json`'s
`beforeBuildCommand` ran `../../scripts/build-brain.sh`, which starts with
`rm -rf shell/src-tauri/resources/brain` and re-freezes the brain through
PyInstaller/uv, so `make shell-package` deleted the brain `--check` had just
confirmed ready and turned a ready package into a network-bound rebuild; if the
freeze failed, the hook echoed `brain build skipped` and the bundle lost its
resource.

Fixed test-first: `tests/unit/test_package_shell.py` gained
`test_build_hooks_keep_the_staged_brain_instead_of_rebuilding_it`, which failed
before (`tauri.conf.json` still chained `scripts/build-brain.sh`, and
`tauri.bundle.conf.json` replaced the hook wholesale) and passes after
`tauri.conf.json` runs `pnpm build` with cwd `../ui` only and the bundle config
inherits that hook while adding only the brain resource mapping, leaving the
staged brain intact on both paths.

```text
$ uv run pytest -q tests/unit/test_package_shell.py --disable-warnings   # before
...F                                                                     [100%]
FAILED tests/unit/test_package_shell.py::test_the_bundle_config_keeps_the_staged_brain_instead_of_rebuilding_it
1 failed, 3 passed in 0.05s

$ uv run pytest -q tests/unit/test_package_shell.py --disable-warnings   # after
....                                                                     [100%]
4 passed in 0.03s
```

## Repository gate

```text
127 passed, 10 warnings in 23.75s

Warnings:
  S1: pyyaml missing — regex fallback

ALL CHECKS PASSED
rust: 346 passed
GATE: PASS
```
