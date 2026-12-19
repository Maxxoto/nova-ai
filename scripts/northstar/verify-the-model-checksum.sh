#!/usr/bin/env bash
# Northstar for verify-the-model-checksum (docs/prd/verify-the-model-checksum.md).
#
# Prints one number on stdout: how many of the feature's five shipped guarantees
# hold — every downloadable row publishes a pinned digest, a mismatched download
# is discarded without leaving a model or part file, a matching download still
# becomes the model, a corrupted speech model is refused before the engine
# opens, and a corrupted Kokoro model or voicepack is refused the same way.
# Exits 0 only at the target (5). Each leg runs its exact named test and
# requires it to appear in the test list and report `1 passed; 0 failed`; a
# failed leg is named on stderr with its cargo output, and a `--list` failure
# stops before any leg runs, named once with cargo's own stderr.
set -uo pipefail

root="$(git rev-parse --show-toplevel)" || {
  echo 0
  exit 1
}
cd "$root" || {
  echo 0
  exit 1
}

list="$(cd shell/src-tauri && cargo test --lib -- --list 2>&1)"
listed=$?
if [ "$listed" -ne 0 ]; then
  printf 'verify-the-model-checksum northstar: cargo test --list failed (exit %s), so no rust leg ran\n%s\n' \
    "$listed" "$list" >&2
  echo 0
  exit 1
fi

n=0

passes() {
  local name="$1"
  if ! printf '%s\n' "$list" | grep -qx "$name: test"; then
    printf 'verify-the-model-checksum northstar leg test missing: %s\n' "$name" >&2
    return 1
  fi
  local out rc
  out="$(cd shell/src-tauri && cargo test --lib --quiet -- --exact "$name" 2>&1)"
  rc=$?
  if [ "$rc" -eq 0 ] && printf '%s\n' "$out" | grep -q 'test result: ok\. 1 passed; 0 failed'; then
    return 0
  fi
  printf 'verify-the-model-checksum northstar leg test failed: %s (exit %s)\n%s\n' \
    "$name" "$rc" "$out" >&2
  return 1
}

# 1. Every downloadable row publishes its digest at a pinned revision.
if passes models::tests::every_downloadable_row_publishes_its_digest; then
  n=$((n + 1))
else
  printf 'verify-the-model-checksum northstar leg failed: every downloadable row publishes its digest\n' >&2
fi

# 2. A download whose bytes mismatch its row is discarded, leaving no file.
if passes models::tests::a_download_that_mismatches_its_digest_is_discarded; then
  n=$((n + 1))
else
  printf 'verify-the-model-checksum northstar leg failed: mismatched download discarded\n' >&2
fi

# 3. A download whose bytes match its row still becomes the model.
if passes models::tests::a_download_that_matches_its_digest_becomes_the_model; then
  n=$((n + 1))
else
  printf 'verify-the-model-checksum northstar leg failed: matching download becomes the model\n' >&2
fi

# 4. A corrupted speech model is refused before the engine opens.
if passes voice::model_tests::a_corrupted_model_refuses_before_the_engine_opens; then
  n=$((n + 1))
else
  printf 'verify-the-model-checksum northstar leg failed: corrupted speech model refused\n' >&2
fi

# 5. A corrupted Kokoro model or voicepack is refused before the engine opens.
if passes tts::tests::a_corrupted_voice_model_refuses_before_the_engine_opens; then
  n=$((n + 1))
else
  printf 'verify-the-model-checksum northstar leg failed: corrupted Kokoro model or voicepack refused\n' >&2
fi

echo "$n"
test "$n" -eq 5
