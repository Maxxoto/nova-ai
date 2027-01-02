---
feature: restore-the-shell-build
branch: feat/restore-the-shell-build
base: stage
rfc: docs/rfc/RFC-0002-platform-shell.md
surface: shell
order: 30
depends: []
---

# Make the shell build from a clean checkout

- **Owner:** Maxxoto
- **Status:** Implemented (2026-12-08) — 4/4 requirements ticked, merged in [#24](https://github.com/Maxxoto/nova-ai/pull/24); evidence in [`docs/evidence/2026-12-09/restore-the-shell-build/`](../evidence/2026-12-09/restore-the-shell-build/)
- **Refs:** `shell/src-tauri/tauri.conf.json:40-42` (bundle resource) · `.gitignore:226`
  (the same path, ignored) · `shell/src-tauri/tests/sidecar_integration.rs:59` (stale `spawn`
  call) · `shell/src-tauri/src/supervisor.rs:410` (the two-argument signature) ·
  `Makefile:35-36` (`shell-test`) · `shell/README.md:43` (the advertised packaging
  command) · `~/.orca/automations/nova-ai-loop/gate.sh` (no Rust step)

## 1. Problem

The shell crate does not compile from a checkout of this repository, so none of its 132
tests can run. Two independent defects produce that, and both are visible from a clean
tree.

**1. The build script requires a directory git is told never to carry.**
`shell/src-tauri/tauri.conf.json:40-42` declares a bundle resource:

```json
    "resources": {
      "resources/brain": "brain"
    }
```

and `.gitignore:226` ignores the same path, `shell/src-tauri/resources/brain/`. No tracked
file creates it (`git ls-tree -r --name-only origin/stage shell/src-tauri | grep -i resource`
prints nothing), and no script stages it. The Tauri build script validates the mapping
before compiling anything:

```
$ cd shell/src-tauri && cargo test --lib
  cargo:rustc-env=TAURI_ENV_TARGET_TRIPLE=aarch64-apple-darwin
  resource path `resources/brain` doesn't exist
$ echo $?
101
```

Because `Makefile:35-36` defines `shell-test` as `cd shell/src-tauri && cargo test`, that
target — the one `make help` advertises as "Run the Rust shell test suite" — fails before a
single test is built. The suite behind it is healthy and large: 121 unit tests in `src/`
(120 pass, 1 is `#[ignore]`d for wanting a real display, `capture.rs:383`) plus 11
integration tests in `tests/`. With the directory created by hand,
`cargo test --lib` prints `test result: ok. 120 passed; 0 failed; 1 ignored`. Those tests are
the only ones covering memory ranking and citation refs (`memory.rs`), settings round-trip
(`settings.rs`), overlay geometry (`overlay.rs`, 370 lines) and the supervisor state machine
(`supervisor.rs`) — so today every change to those files is gated by nothing but the Python
suite.

The same mapping breaks the documented packaging command, `shell/README.md:43`:

```bash
cd shell/src-tauri && npx --yes @tauri-apps/cli@2 build
```

It runs the same build script, so it fails identically unless someone happens to have
created `resources/brain` — a step documented nowhere, invisible in git, and impossible to
reproduce from the repository.

**2. The integration test target does not compile even when it can.**
`shell/src-tauri/tests/sidecar_integration.rs:59` still calls the one-argument form of the
spawn helper:

```rust
    SidecarProcess::spawn(&settings).expect("python sidecar must spawn")
```

`shell/src-tauri/src/supervisor.rs:410` takes two arguments, `(settings, workspace:
Option<PathBuf>)`:

```
$ cd shell/src-tauri && cargo test --test sidecar_integration --no-run
error[E0061]: this function takes 2 arguments but 1 argument was supplied
   --> tests/sidecar_integration.rs:59:5
error: could not compile `nova-shell` (test "sidecar_integration") due to 1 previous error
```

`tests/capture_store.rs` (8 tests) compiles and is unaffected; the cross-language target —
the only thing that proves the Rust supervisor can actually drive the Python sidecar — has
been dead since `workspace` was added to `spawn`, and nothing noticed because the build
script stops the run first.

**Cost:** a new contributor's first `make shell-test` fails with

```
resource path `resources/brain` doesn't exist
```

a message about a directory the repository deliberately does not contain; the DMG command
in the shell README cannot succeed on any fresh checkout; and 120 tests that encode the
memory and supervisor behaviour the last four features touched have never run for any of
those commits.

## 2. Solution

Declare the brain resource only in the config used when packaging, not in the config every
build reads, and fix the two call sites that let this rot: the integration test's `spawn`
call, and the repository gate, which gains the Rust library suite so a `shell` requirement
cannot be ticked while the crate does not compile.

Concretely: `shell/src-tauri/tauri.conf.json` drops `bundle.resources`;
`shell/src-tauri/tauri.bundle.conf.json` carries `{"bundle":{"resources":{"resources/brain":"brain"}}}`
and is merged by the Tauri CLI (`--config`) only when bundling; `scripts/package-shell.sh`
stages and validates the frozen brain, prints exactly what is missing, and invokes the CLI
with that config; `make shell-package` and `shell/README.md:40-45` point at the script.

| Rejected | Reason |
| --- | --- |
| Track a placeholder inside `resources/brain/` and weaken `.gitignore` with `!…/.gitkeep` | The build goes green while the bundle ships a directory named `brain` that is not a brain — the failure moves from build time to the user's first ask, and the ignore rule that protects a large binary gets a hole |
| Keep the mapping and document `mkdir -p shell/src-tauri/resources/brain` | It makes an empty hand-made directory a prerequisite for compiling the crate; every fresh clone, reviewer tree and CI box still fails, and the tests stay optional in practice — this is exactly how the two defects survived |
| Delete `bundle.resources` everywhere and never embed a brain | Throws away a live runtime path: `supervisor.rs:83-90` prefers `resource_dir()/brain/brain` when `sidecar_command` is still the default, which is the only way a packaged app can run without a Python on the machine |
| Change `make shell-test` to `cargo test --lib` so the suite "runs" | Hides the broken integration target instead of fixing a one-line signature; the only cross-language proof would stay permanently invisible |
| Add the Rust suite to the gate before fixing the build | The gate would be red on `stage` for every run, which is a stop condition, not a fix |

## Northstar

- **Metric:** Count of the four clean-checkout shell build guarantees that hold: the development config declares no bundle resource, packaging refuses a missing brain and reports ready when staged, the Rust unit suite compiles and passes, and all Rust test targets compile against the current crate API
- **Command:** `n=0; python3 -c 'import json,sys; b=json.load(open("shell/src-tauri/tauri.conf.json")).get("bundle") or {}; sys.exit(0 if not b.get("resources") else 1)' && n=$((n+1)); uv run pytest -q tests/unit/test_package_shell.py --disable-warnings >/dev/null && n=$((n+1)); (cd shell/src-tauri && cargo test --lib >/dev/null 2>&1) && n=$((n+1)); (cd shell/src-tauri && cargo test --no-run >/dev/null 2>&1) && n=$((n+1)); echo "$n"; test "$n" -eq 4` → one number on stdout, exit 0 only at the target
- **Target:** 4
- **Last measured:** 4 — 2026-12-30

## 3. Requirements

- [x] R1 — When the repository is checked out with no `shell/src-tauri/resources/brain`
  directory, `cargo test --lib` shall compile the crate and run the unit suite. · evidence:
  docs/evidence/2026-12-09/restore-the-shell-build/R1.md
  - Serves: the build script aborting on a gitignored path, so no Rust test can run.
  - Gate: `cd shell/src-tauri && cargo test --lib` → `test result: ok. 120 passed; 0 failed;
    1 ignored` and exit 0
- [x] R2 — When the integration test target is compiled, it shall match the current
  `SidecarProcess::spawn` signature and build without error. · evidence:
  docs/evidence/2026-12-09/restore-the-shell-build/R2.md
  - Serves: the cross-language target dying silently on a stale call.
  - Gate: `cd shell/src-tauri && cargo test --test sidecar_integration --no-run` →
    `Finished` with no `error[E0061]`
- [x] R3 — When packaging is asked to run without a staged frozen brain,
  `scripts/package-shell.sh` shall exit non-zero naming the missing path; when the brain is
  staged, it shall report ready and bundle it via `tauri.bundle.conf.json`. The development
  config shall declare no `bundle.resources`. · evidence:
  docs/evidence/2026-12-09/restore-the-shell-build/R3.md
  - Serves: the advertised DMG command failing (or silently shipping no brain) depending on
    an undocumented hand-made directory.
  - Gate: `bash scripts/package-shell.sh --check; echo "exit=$?"` → `package: missing
    shell/src-tauri/resources/brain/brain` then `exit=1`; after `touch
    shell/src-tauri/resources/brain/brain`, the same command prints `package: ready` and
    `exit=0`; `python3 -c 'import json,sys; c=json.load(open("shell/src-tauri/tauri.conf.json"));
    sys.exit(0 if "resources" not in c["bundle"] else 1)'` → exit 0
- [x] R4 — When the repository gate runs, it shall run the shell's Rust library suite and
  report its result, so a `shell` requirement is never ticked against a crate that does not
  compile. · evidence: docs/evidence/2026-12-09/restore-the-shell-build/R4.md
  - Serves: `~/.orca/automations/nova-ai-loop/gate.sh` printing `GATE: PASS` while the Rust crate is
    unbuildable.
  - Gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh` → a `rust: 120 passed` line followed by
    `GATE: PASS`

### Baseline gate

Every requirement also satisfies the repository gate: `bash ~/.orca/automations/nova-ai-loop/gate.sh`
prints `GATE: PASS`. R1, R2 and R4 are Rust, so they name `make shell-test` / `cargo test`
above as well; R3's script is bash and needs no build.

## 4. Out of scope

- Producing or freezing a Python runtime to stage into `resources/brain` (this PRD only
  makes it impossible to package without one).
- Signing and notarizing the DMG — `docs/prd/sign-and-notarize-builds.md` owns that.
- Narrowing `make shell-test`; it keeps running every target once they compile.
- Making `tests/sidecar_integration.rs` deterministic offline — it spawns real Python and
  its `uv --with pydantic` fallback needs the network, so the gate runs `--lib` only.
- Running the UI build (`shell/ui`) in the gate.

## 5. History

- 2026-12-09 — R4 landed: `~/.orca/automations/nova-ai-loop/rust-gate.sh` runs `cargo test --lib` in
  `shell/src-tauri` and prints `rust: 120 passed`, and `gate.sh` calls it before
  `GATE: PASS`, so a compile error, a failing test or a missing toolchain now fails the
  repository gate instead of hiding behind it. `$CARGO` overrides the binary, which is how
  `tests/unit/test_rust_gate.py` exercises the passing, failing, non-compiling and
  no-toolchain paths without a build.
- 2026-12-09 — R3 landed: `scripts/package-shell.sh` checks the frozen brain before it
  does anything (`package: missing shell/src-tauri/resources/brain/brain`, exit 1, or
  `package: ready`, exit 0) and bundles with `tauri.bundle.conf.json`, the only config that
  carries the `resources/brain → brain` mapping. `make shell-package` and the shell README
  point at the script, so the advertised DMG command is one command that names its real
  prerequisite.
- 2026-12-09 — R2 landed: `tests/sidecar_integration.rs` spells
  `SidecarProcess::spawn(&settings, workspace)` and owns the workspace as a temp directory
  per spawn, so the target compiles (`--no-run`, exit 0) and its 3 cross-language tests
  run green instead of writing into `~/.nova`.
- 2026-12-09 — R1 landed: `tauri.conf.json` declares no `bundle.resources`, so
  `cargo test --lib` compiles from a checkout with no `resources/brain`
  (`120 passed; 1 ignored`, exit 0). The packaging mapping moves back in R3.
- 2026-12-08 — PRD written after `cargo test` failed on `stage` with `resource path
  `resources/brain` doesn't exist` (exit 101) and `cargo test --test sidecar_integration
  --no-run` failed with `error[E0061]` at `tests/sidecar_integration.rs:59`.
- 2026-12-08 — status set to `Implemented`: the record now says what merged, not what was ready to merge.
- 2026-12-15 — northstar job: defined the metric as the four clean-checkout shell build guarantees (dev config carries no bundle resource, packaging refuses a missing brain and reports ready when staged, Rust unit suite compiles and passes, integration target compiles), ran the command on this Mac and measured `4` against the target `4`.
- 2026-12-15 — northstar command hardened per review: an absent `bundle` object or empty `bundle.resources` counts as declaring no bundle resource instead of aborting the config leg; re-measured `4` against the target `4`.
- 2026-12-19 — measure job: re-ran the northstar command on this Mac and measured `4` against the target `4`. Audit of the packaging path found `tauri.conf.json`'s `beforeBuildCommand` still re-ran `scripts/build-brain.sh` (`rm -rf` then a network-bound PyInstaller freeze) on every `make shell-package`, deleting the brain `--check` had just found ready and leaving the bundle missing it if the freeze failed; `tauri.conf.json` now runs `pnpm build` only and `tauri.bundle.conf.json` inherits that hook while adding only the brain resource mapping, covered by a red-then-green test in `tests/unit/test_package_shell.py`.
- 2026-12-19 — answered #180's second review: the hook test now sweeps every `tauri*.conf.json` so an auto-merged platform config cannot re-add the brain-rebuilding hook or override the shared build hook, and the evidence note describes the base-branch state accurately.
- 2026-12-19 — answered #180's third review: dropped the no-op `sorted()` from the config sweep and pinned `scripts/package-shell.sh` to pass only `tauri.bundle.conf.json` via `--config`, so the sweep has no unswept config path.
- 2026-12-19 — answered #180's fourth review: tied the packaging pin to the hook sweep (the pinned name must match `tauri*.conf.json`), and proved by running the script against a stub `npx` that `--bundle` forwards only `--config tauri.bundle.conf.json` and no caller arguments to the Tauri CLI.
- 2026-12-22 — measure job: re-ran the northstar command on this Mac and measured `4` against the target `4`. Audit of the advertised `make shell-test` path found `tests/capture_store.rs` still using the pre-`InsertOutcome` tuple destructuring and missing `NewCapture.target_pid`, so the command failed to compile before any test ran; fixed the test target and added `tests/unit/test_package_shell.py::test_every_rust_test_target_compiles`, red before and green after, then re-measured `4`.
- 2026-12-22 — answered the second #213 review: the northstar metric now names every Rust test target instead of one integration target, `test_unknown_flag_is_rejected` stubs `npx` and asserts it never runs so a typo cannot reach the real CLI, the moved Rust-target test docstring names the gate command that collects it, and the evidence block keeps the full `make shell-test` headers including the doc-tests summary. Gate: `137 passed`, `rust: 359 passed`, `GATE: PASS`.
- 2026-12-27 — measure job: re-ran the northstar command on this Mac and measured `4` against the target `4`. Audit of the advertised `make shell-test` path found `examples/meeting_probe.rs` still calling the removed `meeting_capture::start()`, so `cargo test` failed to compile before any test ran; restored `meeting_capture::start()` as the real-device entry point, updated the probe to the current API, and widened `tests/unit/test_rust_test_targets.py` to run `cargo test --no-run` (all targets including examples), red before and green after, then re-measured `4`.
- 2026-12-27 — answered the #337 review: the northstar's fourth leg now runs `cargo test --no-run` (matching the metric's "all Rust test targets") instead of `--tests --no-run`, so examples are counted in the number itself; the quoted `make shell-test` output keeps every target header including `Running unittests src/main.rs`; packaging still documents and checks `scripts/build-brain.sh` before `make shell-package`, and `tauri dev` / `shell/dev.sh` run the Python sidecar rather than a frozen brain; the gate was re-run on the head.
- 2026-12-30 — measure job: re-ran the northstar command on this Mac and measured `4` against the target `4`. Audit of the advertised build paths found the root `README.md` still telling users to run a bare `cd shell/src-tauri && npx --yes @tauri-apps/cli@2 build`, which skips `tauri.bundle.conf.json` and the staged-brain check, and its DMG section still said the brain was not bundled; the README now points at `scripts/build-brain.sh` + `make shell-package` and describes the bundled frozen brain, pinned by a red-then-green test in `tests/unit/test_package_shell.py`.
