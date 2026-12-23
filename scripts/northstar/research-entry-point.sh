#!/usr/bin/env bash
# Northstar for research-entry-point (docs/prd/research-entry-point.md).
#
# Prints one number on stdout: how many of the feature's six working guarantees
# hold on this tree. Exits 0 only when the count equals the target (6). Each
# failed leg is named on stderr so a red metric can be diagnosed.
set -uo pipefail

root="$(git rev-parse --show-toplevel)" || {
  echo 0
  exit 1
}
cd "$root" || {
  echo 0
  exit 1
}

n=0

# Playwright lives in shell/ui's gitignored node_modules; install offline from
# the local pnpm store when a fresh worktree does not have it yet.
if [ ! -d shell/ui/node_modules ]; then
  pnpm --dir shell/ui install --offline --frozen-lockfile >&2 ||
    printf 'research-entry-point northstar: offline pnpm install failed\n' >&2
fi

list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)" || {
  printf 'research-entry-point northstar: cargo test --list failed, so the rust leg did not run\n' >&2
  printf '%s\n' "$list" >&2
  list=""
}

rust_test() {
  local t="$1"
  if ! printf '%s\n' "$list" | grep -qx "$t: test"; then
    printf 'research-entry-point northstar leg failed: %s is not in the test list\n' "$t" >&2
    return 1
  fi
  local out
  if out="$(cd shell/src-tauri && cargo test --lib --quiet "$t" 2>&1)" &&
    printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then
    return 0
  fi
  printf 'research-entry-point northstar leg failed: %s\n%s\n' "$t" "$out" >&2
  return 1
}

# Extract one named Playwright test block from a spec: from its `test("…"`
# line to the next test declaration, so an assertion in another test cannot
# satisfy a leg.
block() {
  local file="$1" name="$2"
  awk -v needle_dq="test(\"$name\"" -v needle_sq="test('$name'" '
    function is_test(line) {
      return line ~ /^[[:space:]]*test[[:space:]]*\(/
    }
    !found && is_test($0) && (index($0, needle_dq) || index($0, needle_sq)) {
      found = 1; print; next
    }
    found && is_test($0) { exit }
    found { print }
  ' "$file"
}

has() {
  grep -qF -- "$2" <<<"$1"
}

spec=shell/ui/tests/research-entry.spec.ts
spec_out=""
ui_ok=0

# One Playwright run covers all three named tests, so the preview server starts
# once and a lane running the same harness cannot race us on every test.
for attempt in 1 2; do
  if out="$(cd shell/ui && pnpm exec playwright test tests/research-entry.spec.ts 2>&1)" &&
    printf '%s\n' "$out" | grep -q ' 3 passed'; then
    spec_out="$out"
    ui_ok=1
    break
  fi
  if [ "$attempt" -eq 1 ] &&
    printf '%s\n' "$out" | grep -qE 'Port 4173 is already in use|ERR_CONNECTION_REFUSED'; then
    sleep 3
    continue
  fi
  printf 'research-entry-point northstar leg failed: playwright research-entry.spec.ts\n%s\n' "$out" >&2
  break
done

passed_test() {
  local name="$1"
  [ "$ui_ok" -eq 1 ] &&
    printf '%s\n' "$spec_out" | grep -F "✓" | grep -qF "› $name"
}

# 1. Tray installs Research…, routes it to the panel composer while idle, and
#    disables it while a research job runs.
if rust_test tray::tests::research_menu_item_opens_the_panel_composer; then
  n=$((n + 1))
else
  printf 'research-entry-point northstar leg failed: tray Research… entry\n' >&2
fi

r2_block="$(block "$spec" "opens the composer and refuses an empty question")"
r3_block="$(block "$spec" "submits the trimmed question and enters the job")"
r4_block="$(block "$spec" "keeps the question on refusal and offers New research")"

# 2. Panel control opens a labelled composer and focuses the field, disabled
#    during a running job.
if passed_test "opens the composer and refuses an empty question" &&
  has "$r2_block" 'getByLabel("Research question")' &&
  has "$r2_block" '.toBeFocused()' &&
  has "$r2_block" '.toBeDisabled()'; then
  n=$((n + 1))
else
  printf 'research-entry-point northstar leg failed: panel composer focus and disabled state\n' >&2
fi

# 3. Empty or whitespace-only question refused inline and sends no command.
if passed_test "opens the composer and refuses an empty question" &&
  has "$r2_block" 'fill("   ")' &&
  has "$r2_block" 'getByRole("alert")' &&
  has "$r2_block" 'filter((call) => call.cmd === "research_start")).toHaveLength(0)'; then
  n=$((n + 1))
else
  printf 'research-entry-point northstar leg failed: empty question refused inline\n' >&2
fi

# 4. Non-empty trimmed question invokes research_start and clears the prior
#    answer only after the shell accepts.
if passed_test "submits the trimmed question and enters the job" &&
  has "$r3_block" 'toEqual({ question: "What is the cap?" })' &&
  has "$r3_block" 'Prior answer from the last ask.' &&
  has "$r3_block" 'toHaveCount(0)' &&
  has "$r3_block" 'toBeDisabled()'; then
  n=$((n + 1))
else
  printf 'research-entry-point northstar leg failed: trimmed submit and prior-answer clearing\n' >&2
fi

# 5. A shell refusal keeps the question and shows its sentence.
if passed_test "keeps the question on refusal and offers New research" &&
  has "$r4_block" 'toHaveValue("  Does offline still cite?  ")' &&
  has "$r4_block" 'toHaveText("brain offline")' &&
  has "$r4_block" 'getByRole("alert")'; then
  n=$((n + 1))
else
  printf 'research-entry-point northstar leg failed: refusal keeps question and shows sentence\n' >&2
fi

# 6. The PRD's visual evidence image exists and is referenced by the PRD.
image="docs/evidence/2026-12-24/research-entry-point/ui-research-entry.png"
if [ -s "$image" ] && grep -qF "]($image)" docs/prd/research-entry-point.md; then
  n=$((n + 1))
else
  printf 'research-entry-point northstar leg failed: PRD does not carry %s\n' "$image" >&2
fi

echo "$n"
test "$n" -eq 6
