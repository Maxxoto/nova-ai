# RFC-0014 §4.6 — the voicepack: 54 entries, 28 English, 10 offered

- **RFC:** [`docs/rfc/RFC-0014-one-voice-on-a-chosen-device.md`](../../../rfc/RFC-0014-one-voice-on-a-chosen-device.md) §4.6
- **PRD:** none yet (RFC-0014 §9 `R7` is the requirement this file measures)
- **Date:** 2026-12-11
- **Owner:** Maxxoto

## What this answers

> RFC-0014 §4.6 — the picker offers ten English voices out of the ones the pack
> actually contains. Which ten, out of how many, and is every one of them really
> in the file the app downloads?

## The pack

`voices-v1.0.bin` is an npz (zip) archive: one `<voice id>.npy` entry per voice,
which is what `kokoro-micro`'s `TtsEngine::voices()` reports (`src/lib.rs:316-318`)
and what `tts_kokoro_voices` returns unfiltered today (`tts.rs:305-315`).

```
$ cd "$HOME/Library/Application Support/com.ruoxi.shell/models"
$ python3 -c "import zipfile;print(len(zipfile.ZipFile('voices-v1.0.bin').namelist()))"
54
```

All 54, in the pack's own order:

```
$ python3 -c "import zipfile;print(sorted(n[:-4] for n in zipfile.ZipFile('voices-v1.0.bin').namelist()))"
['af_alloy', 'af_aoede', 'af_bella', 'af_heart', 'af_jessica', 'af_kore', 'af_nicole', 'af_nova', 'af_river', 'af_sarah', 'af_sky', 'am_adam', 'am_echo', 'am_eric', 'am_fenrir', 'am_liam', 'am_michael', 'am_onyx', 'am_puck', 'am_santa', 'bf_alice', 'bf_emma', 'bf_isabella', 'bf_lily', 'bm_daniel', 'bm_fable', 'bm_george', 'bm_lewis', 'ef_dora', 'em_alex', 'em_santa', 'ff_siwis', 'hf_alpha', 'hf_beta', 'hm_omega', 'hm_psi', 'if_sara', 'im_nicola', 'jf_alpha', 'jf_gongitsune', 'jf_nezumi', 'jf_tebukuro', 'jm_kumo', 'pf_dora', 'pm_alex', 'pm_santa', 'zf_xiaobei', 'zf_xiaoni', 'zf_xiaoxiao', 'zf_xiaoyi', 'zm_yunjian', 'zm_yunxi', 'zm_yunxia', 'zm_yunyang']
```

## English: 28 of the 54

The `a`/`b` prefixes are the English voices (US and UK respectively); every other
first letter is another language — `e` Spanish, `f` French, `h` Hindi, `i`
Italian, `j` Japanese, `p` Portuguese, `z` Mandarin.

```
$ python3 -c "import zipfile;print(sorted(n[:-4] for n in zipfile.ZipFile('voices-v1.0.bin').namelist() if n[0] in 'ab'))"
['af_alloy', 'af_aoede', 'af_bella', 'af_heart', 'af_jessica', 'af_kore', 'af_nicole', 'af_nova', 'af_river', 'af_sarah', 'af_sky', 'am_adam', 'am_echo', 'am_eric', 'am_fenrir', 'am_liam', 'am_michael', 'am_onyx', 'am_puck', 'am_santa', 'bf_alice', 'bf_emma', 'bf_isabella', 'bf_lily', 'bm_daniel', 'bm_fable', 'bm_george', 'bm_lewis']
```

| Group | Count | Ids |
| --- | --- | --- |
| `af_` American female | 11 | alloy, aoede, bella, heart, jessica, kore, nicole, nova, river, sarah, sky |
| `am_` American male | 9 | adam, echo, eric, fenrir, liam, michael, onyx, puck, santa |
| `bf_` British female | 4 | alice, emma, isabella, lily |
| `bm_` British male | 4 | daniel, fable, george, lewis |
| **English total** | **28** | |

Non-English, 26 entries: 8 Mandarin (`zf_`/`zm_`), 5 Japanese (`jf_`/`jm_`),
4 Hindi, 3 Spanish, 3 Portuguese, 2 Italian, 1 French.

## The ten the app offers

RFC-0014 §4.6 keeps five female and five male, four of them British-adjacent:

```
$ for v in af_heart af_bella af_nova af_sky bf_emma am_adam am_michael am_onyx am_puck bm_fable; do
>   python3 -c "import sys,zipfile;sys.exit(0 if '$v.npy' in zipfile.ZipFile('voices-v1.0.bin').namelist() else 1)" \
>     && echo "present $v" || echo "MISSING $v"
> done
present af_heart
present af_bella
present af_nova
present af_sky
present bf_emma
present am_adam
present am_michael
present am_onyx
present am_puck
present bm_fable
```

So `catalogue(engine_voices)` returns ten of ten on the shipping pack, and the
44 that disappear from the picker are still in the file — no download changes,
nothing to re-fetch when a later language group is enabled.

## What this does not prove

Whether any of the ten sounds like its one-line description. That is the owner's
listening check (RFC-0014 §7 question 5), not a measurement a script can make.
