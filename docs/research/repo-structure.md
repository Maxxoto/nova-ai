# Repository structure: what the layout should be

- **Status:** Research note — the basis for a future `prd/` if the owner agrees
- **Owner:** Maxxoto
- **Evidence:** the tree below, `shell/src-tauri/tauri.conf.json:7-41`,
  `src/app/interfaces/sidecar/envelopes.py:14`, `shell/src-tauri/src/brain.rs:87`,
  `langgraph.json`, `pyproject.toml:21-23`

## What the tree is today

```
nova-ai/
├── src/app/                 Python brain: interfaces/{cli,sidecar} · application · domain
│                            · adapters · infrastructure
├── shell/
│   ├── src-tauri/           Rust host (tray, capture, panel, supervisor, memory, tts)
│   └── ui/                  React + TS + Vite + Tailwind
├── legacy/, legacy/archive/ dead LangGraph orchestrator, FastAPI app, old ports
├── docs/, plans/, scripts/, tests/, notebooks/, spikes/, assets/
├── langgraph.json           points at ./src/studio.py:graph — that file does not exist
├── docker-compose.yaml      redis + postgres, unused by the runtime
├── Dockerfile, mermaid_graph.png
└── pyproject.toml, uv.lock, Makefile
```

Three forces decide the layout:

1. **The sidecar ships inside the app.** `tauri.conf.json:40-41` bundles
   `resources/brain → brain`, and `supervisor.rs:76-90` prefers it when `sidecar_command`
   is untouched. The brain is not a service with its own release cadence; it is a payload
   of the desktop build.
2. **The protocol is string literals on both sides.** `session.ask` is typed by hand in
   Rust (`brain.rs:87`, `lib.rs:471`) and answered by hand in Python
   (`server.py:602-640`), with `PROTO_VER = 1` (`envelopes.py:14`) as the only shared
   constant. Nothing checks the two sides against each other.
3. **Several Rust modules do not need Tauri.** `memory.rs` (RFC-0006 store + FTS index),
   `capture_store.rs` and `models.rs` are logic with tests that would run faster and
   cleaner as plain crates than inside the app crate.

## Options

| Option | What it means | Verdict |
| --- | --- | --- |
| **A. One repo, current shape** | leave `src/` + `shell/` as they are, delete the dead files | Works, but the layout says nothing about what is a product unit, and stale top-level files keep attracting agent attention |
| **B. Three repos** (`sidecar`, `fe`, `be`) | split the brain, the UI and the Rust host into separate repositories | Rejected: the brain is bundled into the app (`resources/brain`), so a split needs an artifact pipeline, version pinning and two PRs per protocol change — overhead with no consumer to justify it |
| **C. Three projects, one repo** (`apps/desktop`, `services/brain`, `packages/protocol`) | a polyglot monorepo whose projects are the product units | **Recommended** |

**Why not `fe` + `be` as separate projects:** a Tauri app has no network backend. The
webview is the frontend and the Rust process *is* the backend — that is the point of Tauri.
`src-tauri` and `ui` share `frontendDist` (`tauri.conf.json:7`), the capability/permission
set, the CSP, the `invoke` command names and the bundle config; splitting them into two
projects buys no independence and costs a second build graph. Keep them as one project:
`apps/desktop`.

**The third project is the contract, not another app.** The only thing that genuinely
crosses the language boundary is the JSON-RPC protocol. Give it a home both sides generate
from (`packages/protocol`): one schema, generated Rust serde types and Python models, one
fixture set both test suites replay. That turns a class of silent drift bugs into a compile
error.

## Recommended target tree

```
nova-ai/
├── apps/
│   └── desktop/                 # Tauri app = UI + Rust host, one product unit
│       ├── src/                 # was shell/ui  (React, TS, Vite, Tailwind)
│       └── src-tauri/           # was shell/src-tauri  (frontendDist: "../src")
├── crates/                      # Rust logic that needs no Tauri, unit-testable
│   ├── memory/                  # RFC-0006 store + SQLite FTS (from memory.rs)
│   ├── capture-store/           # index + PNG files + sha256 dedupe
│   └── protocol/                # envelopes + PROTO_VER (serde, generated)
├── services/
│   └── brain/                   # was src/app — own pyproject.toml
│       ├── src/app/{interfaces,application,domain,adapters,infrastructure}
│       └── tests/
├── packages/
│   └── protocol/                # JSON Schema → Rust/Python/TS types + fixtures
├── docs/{prd,rfc,evidence,autonomy,research,templates}
├── scripts/, assets/
├── pnpm-workspace.yaml · Cargo.toml (workspace) · pyproject.toml (uv workspace)
└── Makefile · .github/workflows/
```

## Migration in phases, each with a gate

| Phase | Change | Gate |
| --- | --- | --- |
| P1 | `shell/ui` → `apps/desktop/src`, `shell/src-tauri` → `apps/desktop/src-tauri`; `frontendDist`, Makefile, CI | `make shell-ui && make shell-test` · `bash ~/.orca/automations/nova-ai-loop/gate.sh` |
| P2 | `src/app` → `services/brain/src/app`; uv workspace; docs paths | `uv run pytest -q` · `uv run python -c "import app.interfaces.sidecar"` |
| P3 | extract `packages/protocol`: schema + fixtures, both suites replay them | a round-trip fixture test on each side |
| P4 | extract `crates/memory` + `crates/capture-store` | `cargo test -p ruoxi-memory` |
| P5 | delete `legacy/`, `langgraph.json`, `docker-compose.yaml`, `Dockerfile`, `mermaid_graph.png`, `langchain`/`langgraph` deps | gate + `make shell-test` |

P1–P2 are moves only: no behaviour, so a red gate means a path was missed. P3 is the only
phase that earns new capability. P5 deletes dead weight the architecture summary already
calls out (`docs/ARCHITECTURE_SUMMARY.md` *Legacy / Stale*).

## What this costs

- Every move rewrites paths that other documents quote: `shell/README.md`,
  `docs/ARCHITECTURE_SUMMARY.md`, `docs/SYSTEM_FLOW.md`, `Makefile`, and the loop's own
  surface map (`~/.orca/automations/nova-ai-loop/LOOP.md` *Scope*) — that map must change in the same PR or
  the next PRD points at a directory that no longer exists.
- An installed app's `settings.json` may pin `sidecar_command` to a checkout
  (`~/Library/Application Support/com.ruoxi.shell/settings.json`), so a move must keep the
  documented venv command working or say how to repoint it.
- Nothing here is urgent; the value is that an agent (or a new contributor) can tell a
  product unit from a payload from dead code by looking at the top level.

## Decision requested

Approve C (one repo, three projects: `apps/desktop`, `services/brain`,
`packages/protocol`) and the phase order, or keep A. If C is approved, the first PRD is P1
(a pure move), because it is the phase with no behaviour and the one every later phase
builds on.
