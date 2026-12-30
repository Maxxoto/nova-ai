# humanize-the-read-aloud — evidence

The defect, reported from a live-context session: Read aloud spoke
`Live context … 14 s` and the literal citation ids (`[mem_…]`), and the panel's
prose repeated the provenance line the context row already shows with raw
bracketed ids in the middle of the sentence.

## Shell — Read aloud says the prose

`spoken_text` in `shell/src-tauri/src/tts.rs` drops the provenance lines
(`Live context:`, `Sources:`, `Refs:`), citation ids (`[mem_…]`, `[cap_…]`,
`[live:…]`), fenced code, table rules, headings/bullets/blockquotes, bare URLs
and emphasis, and writes out what a voice stumbles over (`14 s` → `14 seconds`,
`300 ms` → `300 milliseconds`, `%` → `percent`, `→` → `to`). Both read-aloud
paths (`speak_answer` and `tts_speak_text`) call `speak_text`, so both speak it.

```
$ cd shell/src-tauri && cargo test --lib -- tts::tests
running 8 tests
...
test tts::tests::an_answer_that_is_only_provenance_speaks_nothing ... ok
test tts::tests::read_aloud_says_the_answer_and_not_its_provenance_or_its_ids ... ok
test tts::tests::read_aloud_humanizes_units_and_drops_the_drawing ... ok
test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 455 filtered out
```

## UI — the panel states the source once

`answerProse` in `shell/ui/src/components/panel/answerText.ts` drops the leading
`Live context:` line from the rendered body (the context row keeps it), and
`renderInline` draws `[mem_…]` / `[cap_…]` as a muted chip (`mem · 01J8Z`) with
the full id in the title. The transcript and the sidecar answer keep both, so a
follow-up asks still knows the window and the citation id.

```
$ cd shell/ui && npx playwright test tests/panel-live-context-prose.spec.ts
  ✓  1 [chromium] › tests/panel-live-context-prose.spec.ts:86:1 › the panel states a live answer's source once, in the row, not in the prose
  1 passed
```

Red before the change: the same spec failed at
`expect(page.getByText(/^Live context:/)).toHaveCount(0)` (found 1 element) and
found the literal `[mem_…]` in the paragraph.

![panel in dawn theme](ui-panel-dawn.png)
![panel in night theme](ui-panel-night.png)
