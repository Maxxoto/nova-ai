---
feature: shop-keeper
branch: feat/shop-keeper
base: stage
rfc: docs/rfc/RFC-0001-desktop-companion.md
surface: sidecar
visual: true
order: 150
depends: [meeting-secretary]
---

# Shop keeper

- **Owner:** Maxxoto
- **Status:** Postponed — the owner parked it on 2026-12-10 until further notice
- **Refs:** `src/app/interfaces/sidecar/server.py:230` (`_MAX_TOOL_STEPS = 3`) ·
  `:364-398` (`_build_registry`: desktop tools, `~/.nova` file tools, web tools) ·
  `src/app/infrastructure/tools/desktop.py:148-155` (`memory_search`,
  `memory_lookup`, `capture_lookup`, `timeline_query` — the pattern a new
  read-only tool follows) · `src/app/interfaces/sidecar/server.py:620-643`
  (`_valid_citations` / `_strip_bogus_citations` — the guard that removes a cited
  id the model was not shown) · `shell/src-tauri/src/capture_store.rs:128`
  (`target_pid`, the app a capture came from) · `docs/prd/write-the-answer-in-place.md`
  (the insert path) · `docs/prd/meeting-secretary.md` (the vault path in Settings)

## 1. Problem

A shop's answers are facts: a price, a stock count, a variant, a shipping time.
The app has no source for any of them —

```
$ grep -rniE "catalog|product|shop|order|inventory|price" --include=*.rs --include=*.py \
    shell/src-tauri/src src/app | grep -viE "Ordering|ORDER BY|reorder" | wc -l
       0
```

— so a question about an order or a product can only be answered from the model's
own weights, which is to say invented. The product's citation guard exists exactly
for this: `_strip_bogus_citations` (`server.py:620-643`) deletes any `mem_`/`cap_`
id the model was not shown, and it has no equivalent for a product, because there
is no product.

Cost: the shopkeeper's half of the day is spent retyping the same four answers —
price, stock, variant, when — into a chat box, with the seller's own catalogue one
window away.

## 2. Solution

A local catalogue file is the only source of truth, and a reply is a citation of
it. The user points Settings at a CSV (or JSON) export of their products; the
sidecar gets two read-only tools, `catalog_search` and `catalog_lookup`, that
answer from those rows and nothing else. A captured customer message becomes the
question, the drafted reply cites the row it used, and ⌘⏎ inserts it through the
write path that already exists (`write-the-answer-in-place`).

The guard is the point: a number in a reply must come from a catalogue row the
model was shown, in the same way an answer's `mem_` id must come from memory. A
price the model produced on its own is treated as a bogus citation and removed.

| Rejected | Reason |
| --- | --- |
| Scrape the shop's admin page with the live watcher | Fragile, breaks on every theme change, and it puts the seller's admin session in front of a screenshot pipeline. A file export is stable and the seller already has one. |
| Let the model answer from the catalogue dumped into the prompt | A 500-SKU file does not fit, and a prompt cannot tell the model which row it used, so the reply cannot cite. A tool call names the row. |
| Auto-send replies | The seller is accountable for what a customer reads. Drafting and inserting is the product's boundary (`write-the-answer-in-place`), and it stays. |
| Order management (status, refunds, fulfilments) | That is a back-office integration with the shop platform, not a panel answer. Out of scope until the catalogue half proves itself. |
| A database instead of a file | The seller's export is the artefact they already trust and can diff; a second copy of the truth is the failure mode this PRD exists to remove. |

## 3. Requirements

- [ ] R1 — When the user picks a catalogue file in Settings, it shall be validated
  on load: a row without a SKU or a price is reported by row number and the file
  is refused rather than half-loaded.
  (blocked: postponed by Maxxoto on 2026-12-10 — until further notice)
  - Serves: answers built on a catalogue nobody checked.
  - Gate: `uv run pytest -q tests/unit/test_catalog.py -k catalog_loads_and_rejects_a_row_without_a_sku` → `1 passed`
- [ ] R2 — When the model needs a product fact, `catalog_lookup` shall resolve by
  SKU exactly and by name case-insensitively, returning price, variants and stock
  from one row, and shall say "no match" rather than guessing.
  (blocked: postponed by Maxxoto on 2026-12-10 — until further notice)
  - Serves: the same four answers retyped by hand.
  - Gate: `uv run pytest -q tests/unit/test_catalog.py -k catalog_lookup_matches_a_sku_case_insensitively` → `1 passed`
- [ ] R3 — When a reply contains a price, stock count or variant, it shall cite the
  catalogue row it came from, and any such fact with no row behind it shall be
  stripped before the reply reaches the panel — the catalogue's half of
  `_strip_bogus_citations`.
  (blocked: postponed by Maxxoto on 2026-12-10 — until further notice)
  - Serves: a price the model invented.
  - Gate: `uv run pytest -q tests/unit/test_catalog.py -k an_unbacked_price_is_stripped` → `1 passed`
- [ ] R4 — When the user captures a customer's message and asks for a reply, the
  draft shall answer that message, in the tone configured for the shop, using only
  catalogue rows and the shop's stored policies.
  (blocked: postponed by Maxxoto on 2026-12-10 — until further notice)
  - Serves: a reply that ignores what the customer actually asked.
  - Gate: `uv run pytest -q tests/unit/test_catalog.py -k reply_uses_the_captured_message` → `1 passed`
- [ ] R5 — When the reply is inserted, ⌘⏎ shall write it into the text field of the
  app the capture came from (`target_pid`, `capture_store.rs:128`), and shall fall
  back to Copy when it cannot.
  (blocked: postponed by Maxxoto on 2026-12-10 — until further notice)
  - Serves: retyping a draft into the chat box.
  - Gate: `cd shell/src-tauri && cargo test --lib reply_inserts_into_the_captured_pid` → `1 passed`
- [ ] R6 — While the shop is configured, Settings shall carry the catalogue path
  and the reply tone, both round-tripping through `Settings`, with the row showing
  the SKU count it loaded.
  (blocked: postponed by Maxxoto on 2026-12-10 — until further notice)
  - Serves: a feature the user cannot point at their own shop.
  - Gate: `cd shell/src-tauri && cargo test --lib catalog_path_and_tone_round_trip_through_settings` → `1 passed`
- [ ] R7 — The PRD shall show a drafted reply with its catalogue citation.
  (blocked: postponed by Maxxoto on 2026-12-10 — until further notice)
  - Serves: a review of a visible change nobody can see.
  - Gate: `test -s docs/evidence/2026-12-10/shop-keeper/ui-shop-reply.png` → exit 0

### Baseline gate

Every requirement also satisfies the repository gate:
`bash ~/.orca/automations/nova-ai-loop/gate.sh` prints `GATE: PASS`. R5 and R6
touch Rust and name their own `cargo test --lib` command above.

## 4. Visual

![A drafted customer reply citing the catalogue row it used](docs/evidence/2026-12-10/shop-keeper/ui-shop-reply.png)

The panel with a captured customer message above a drafted reply and its
catalogue citation, plus the Settings row that names the file and its SKU count.
Captured from the shipping app once R4 and R6 land.

## 5. Out of scope

- Sending anything: no chat-app API, no auto-reply, no message queue.
- Order status, shipping labels, refunds or any admin action on the shop platform.
- Inventory writes; the catalogue file stays the seller's artefact, read-only here.
- Multi-shop or multi-currency catalogues in the first pass.
- Customer data beyond the captured message: no CRM, no history per customer.

## 6. History

- 2026-12-10 — PRD written. The last of the four companion ideas; it depends on
  the vault path that `meeting-secretary` introduces.
- 2026-12-10 — Postponed by Maxxoto until further notice. Every requirement is marked
  `(blocked: postponed …)`, which is how the queue skips a feature without deleting it.
  R1 (catalogue validation) and R2 (`catalog_lookup`) are implemented on the unpublished
  `feat/shop-keeper` branch with their evidence; they wait there with the rest.
- 2026-12-10 — linked to RFC-0001, the umbrella design: no component RFC records this feature's decision yet, so the umbrella is its parent until one is written.
