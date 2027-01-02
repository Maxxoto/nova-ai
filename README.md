# 🌌 Ruoxi — point at anything, then ask

<p align="center">
<img src="assets/ruoxi.png" alt="Ruoxi" style="border-radius:24px; width:220px">
</p>

**A menu-bar AI companion for your screen**

Ruoxi lives in the menu bar. Press a shortcut and box a part of the screen. Hold
one key and say what you want to know. The answer appears in a panel beside your
work, and it cites the capture it came from. Speech recognition and speech
synthesis run on this Mac, and the brain under the panel is a pure-Python agent
loop that you can read from end to end.

Ruoxi has no account and no cloud sync. It captures nothing that you did not ask
for. A cloud model is optional, you name the endpoint, and Offline mode removes
it entirely.

---

## 🎬 Demo

<p align="center">
  <a href="docs/demo/ruoxi-demo.mp4">
    <img src="docs/demo/ruoxi-demo.webp" alt="Ruoxi demo: the panel opens ready, you hold to talk, and the answer arrives beside your work" width="900">
  </a>
  <br>
  <sub>Click the preview for the full-quality MP4 (19.5 s, 1920×1080). Each frame is a real screenshot of an app window.</sub>
</p>

The clip shows the loop in less than 20 seconds. The result panel opens **Ready**
and holds your capture as its context. You hold <kbd>⌥⇧V</kbd> and speak. Ruoxi
transcribes the question, then writes the answer beside your work with the
citation attached. The speech, voice and language-model choices stay on this Mac.

---

## ✨ What it does

| | |
|---|---|
| **Capture** | <kbd>⌥⇧R</kbd> boxes a region. <kbd>⌥⇧W</kbd> takes the frontmost window. <kbd>⌥⇧F</kbd> takes the whole screen. You can rebind all three keys in Settings. |
| **Ask by voice** | Hold <kbd>⌥⇧V</kbd>, or hold the pill in the panel, and speak. Ruoxi transcribes the question on this Mac with Whisper or Parakeet. |
| **The panel** | The panel opens **Ready** with your capture as its context. It then shows **Listening**, **Transcribing**, **Thinking**, **Writing** and **Complete**. The answer cites its capture. On the desktop the panel is a **44 px mini mark**. Double-click it to expand. Double-click the header to collapse it. Drag the card from any point except the buttons. |
| **Never in the way** | The panel floats above other apps and follows you across Spaces. It never takes keyboard focus from your work. |
| **Cancel or dismiss** | <kbd>Esc</kbd> cancels a running ask and stops the read-aloud. <kbd>Esc</kbd> never dismisses the panel. <kbd>⌥⇧D</kbd> dismisses the panel. |
| **Read aloud** | Kokoro runs on this Mac. You can also select the macOS system voice. The panel shows a speaking state, and <kbd>Esc</kbd> stops the audio. |
| **Keep it** | Each capture goes into a local store, sharded by date, with sha256 dedupe. The Timeline window shows the store. **Save to memory** keeps an answer and its capture as provenance. A second save says *Already saved* and offers a 4 s Undo. Settings, **Memory** lists, searches, archives and restores each remembered item. |
| **Meetings** | One tray command records both sides of a call, transcribes it, and files the note in your Obsidian vault. |
| **Your call** | Offline mode is on for a fresh install (`offline: true` in `shell/src-tauri/src/settings.rs`), so nothing leaves the Mac until you turn it off. Auto-capture is off for each app by default. |

---

## 🖥 The app surfaces

| Surface | What it is |
|---|---|
| **Result panel** | The floating answer card. It holds the orb, the state label, the trust chip (`Local Only`, `Sending to Cloud` or `Offline`), the capture context row, the hold-to-talk pill, the answer with its citation, and `Save to memory` and `Read aloud`. |
| **Region overlay** | The dim-and-box overlay for <kbd>⌥⇧R</kbd>. It shows a sharp selection, corner handles, a live `w × h` chip and an `Esc` hint below the notch. |
| **Setup** | The first-run ritual in six steps: **Welcome, Access, Capture, Defaults, Models, Ready**. Each permission row gives its reason. The ritual includes one guided capture and the model choices. You can run it again from Settings, Permissions, *Run setup again*. |
| **Settings** | Voice & answers, **Models** (speech-to-text, text-to-speech, language model), Permissions, Displays, theme and hotkeys. |
| **Timeline** | Each capture that you made, by day. It shows thumbnails and statistics, and it deletes captures. |
| **Menu bar** | `Capture Region`, `Capture Window`, `Capture Whole Screen`, `Timeline`, `Pause Captures`, `Offline Mode`, `Settings…` and `Quit Ruoxi`. A status glyph shows the listening and paused states. |

---

## 🧠 Architecture overview

Ruoxi is two processes and two stores.

```
   ┌────────────────────────────────────────────────────────────┐
   │  Tauri shell (Rust)                                        │
   │                                                            │
   │  tray · hotkeys · capture · overlay · panel                │
   │  microphone (cpal) · speech to text (whisper.cpp)          │
   │  text to speech (Kokoro / say) · capture store             │
   └──────────────┬─────────────────────────────────────────────┘
                  │  stdio JSON-RPC
                  │  → session.ask · session.abort · memory.*
                  │  ← panel:token · panel:tool_step · panel:complete
   ┌──────────────▼─────────────────────────────────────────────┐
   │  Brain sidecar (pure Python)                               │
   │  tool loop · tool registry · LiteLLM adapter · memory      │
   │  citation guard · routing between the text and vision model│
   └──────────────┬─────────────────────────────────────────────┘
                  │  HTTPS, only when offline mode is off
   ┌──────────────▼─────────────────────────────────────────────┐
   │  Any OpenAI-compatible endpoint (optional)                 │
   └────────────────────────────────────────────────────────────┘
```

The split follows one rule. **Rust owns anything that touches macOS.** That is
the tray, the global hotkeys, the screen, the microphone, the speaker and the
Keychain. **Python owns reasoning.** That is the tool loop, the model choice, the
memory writes and the citation check.

The two talk over one stdio JSON-RPC channel. The shell starts the sidecar, sends
`session.ask`, and receives the answer as a stream of `panel:*` events:
`listening`, `transcribing`, `transcript`, `token`, `tool_step`, `complete`,
`error`, `ask_cancelled`. The shell never parses an answer. It renders events.

Three properties come out of that shape, and each one is the reason to keep it:

- **The brain is replaceable.** It is plain Python behind a port. A test runs the
  same loop against a scripted client with no network.
- **The shell stays small.** No prompt text and no model logic lives in Rust.
- **A crash in one half is visible.** The supervisor restarts the sidecar and
  logs the generation. The panel keeps its state.

| Path | What lives there |
|---|---|
| `shell/` | The desktop app. `src-tauri/` holds the Rust code: tray, hotkeys, capture, windows, models, text-to-speech and speech-to-text. `ui/` holds the React and Tailwind surfaces. |
| `src/` | The Python brain: agent loop, tools, memory, model router, sidecar |
| `docs/` | `DESIGN.md` (the design system), `SYSTEM_FLOW.md`, `rfc/` (the RFCs), `prd/` (the backlog) |
| `scripts/` | Design-token verification, tray-icon export and helper scripts |
| `tests/` | The Python test suite. The Rust tests live next to the shell code. |

The React UI in `shell/ui` renders each surface against the design tokens in
[`docs/DESIGN.md`](docs/DESIGN.md). `python3 scripts/verify_design_md.py`
re-validates the tokens.

### 🎙 Speech to text

The microphone path is `voice.rs`. It opens the device through `cpal` while you
hold the key, resamples to **16 kHz mono**, and closes the device on release. One
mutex owns the microphone slot, so the global push-to-talk route and the panel's
ask route can never open the input twice.

The engine is **whisper.cpp 1.9.4** through `whisper-rs`, with a vendored
`whisper-rs-sys` that also carries the parakeet library. Two model families are
available: Whisper Base and Whisper Small, which are multilingual, and Parakeet
TDT 0.6B v2, which is English only. Files, sizes and quantizations are in
[Models](#-models).

The language is a closed set, not a free string: `auto`, `en` or `id`. An
unrecognised value becomes `auto` at the single place the setting is read, because
an engine handed a language it cannot serve transcribes anyway instead of failing.
Parakeet cannot serve `id` at all, and the model list refuses the combination
before a recording starts. That refusal is what stops an Indonesian meeting from
coming back as fluent English text.

Two more details matter for continuous use:

- **Auto-stop.** A hands-free take ends after speech has been heard and 1200 ms of
  quiet follows. A take that never hears speech stops at 8 s. Any take stops at
  30 s. The threshold is an RMS of 0.015, measured on the resampled stream.
- **A measured backend, not a belief.** `stt_backend` accepts `auto`, `metal` or
  `blas`. Every build compiles the Metal path (the crate's default feature), so
  `stt_backend = "metal"` needs no special build; `--no-default-features` makes a
  CPU-only one. `auto` resolves once, at engine start, from three inputs: whether
  this build compiled the Metal feature, the verdict recorded from the benchmark,
  and whether Low Power Mode is on. The verdict is per engine family — Whisper's
  measurement prefers Metal, Parakeet's the CPU — so `auto` runs Metal for
  Whisper and BLAS for Parakeet. `examples/stt_bench.rs` produces that verdict
  with real-time factor, percentiles and resident memory.

Model files download on first use, with a size shown before the download starts,
a progress event, and the sha256 of what arrived written beside the file. They land
in the app data directory. You can also drop a file into `models/` by hand.

### 🔊 Text to speech

Two engines, one interface. **Kokoro** through `kokoro-micro` is the primary
engine. It runs an ONNX model on this Mac, and `rodio` plays the samples. The
**macOS system voice** is the always-available fallback, driven by `say` and
listed by parsing `say -v ?`. A voice name can contain spaces, so the locale is
read as the last hyphenated token on the line.

Playback lives in `tts.rs` and it can be cut. Each speech takes a generation
number, and `stop_speaking` raises that number, then kills the `say` child or
drops the Kokoro sink. <kbd>Esc</kbd>, hiding the panel and the next answer each
cut the current speech at once. The panel shows a speaking state while a voice is
audible, so a long answer never looks finished while it is still talking.

### 💬 The language model

The brain talks to models through `LLMClientPort`, and the only adapter in the
shipping path is LiteLLM. Every call goes to the **OpenAI-compatible endpoint you
enter in Settings**. A local host, a proxy and a hosted API are one code path,
because the endpoint is a base URL and a model name.

Three clients stack on that port:

- **`RoutingLLMClient`** sends a request with an image to the vision model and a
  text-only request to the text model.
- **`ResilientLLMClient`** retries down a capability ladder when a provider
  rejects a request shape: tools plus image, then image, then text. The failure
  stays in the log instead of ending the ask.
- **`ScriptedLLMClient`** returns recorded responses for tests, with no network.

Four behaviours are worth knowing before you read the code:

- **The key is not in the tree.** Settings store the endpoint, the model names and
  the rest as plain JSON. The API key lives in the Keychain under
  `com.ruoxi.shell`. The shell injects it as `RUOXI_LLM_API_KEY` when it spawns
  the sidecar, so the key exists in the child's environment and never on disk.
  The Keychain read is bounded at 3 s: an unanswered prompt cannot starve the
  supervisor, and the key lands on the next brain generation without an app
  restart.
- **An image is scaled before it leaves the machine.** A capture is downscaled to
  a maximum edge near 1568 px with `sips`, and the original file stays untouched
  on disk. A full-screen capture at 3024 px wide would otherwise cost about four
  times the vision budget on every ask.
- **A citation must be one the model was shown.** Every capture id and memory id a
  tool returned during the loop is recorded. After the answer arrives, the guard
  strips any citation that is not in that set and logs the count. The provenance
  row on the panel therefore points at something real.
- **Offline mode is a kill switch, not a banner.** A fresh install starts with
  offline mode on, so nothing leaves the Mac until you turn it off on purpose.
  While it is on, cloud calls are refused with a retry hint, web search and web
  fetch are not registered as tools at all, and an ask answers from local memory
  only.

The loop itself is `application/services/tool_loop.py` and it is transport-free,
so the terminal chat and the sidecar run the same code. It builds context from
memory, calls the model with tools, runs the tools the model asked for, feeds the
results back, and repeats until the model answers. A tool budget bounds the loop,
and a spent budget ends with one instruction: *answer now from what you already
have*.

Tools available to the loop:

| Tool | What it reads |
|---|---|
| `memory_search` | The memory store, by query |
| `memory_lookup` | One memory entry, by id |
| `capture_lookup` | One capture, by id |
| `timeline_query` | The capture store, filtered by day and app |
| File and shell tools | A workspace directory, sandboxed |
| Web search and fetch | The network, and absent while offline |

### 📸 Capture, storage and meetings

A capture comes from `xcap` at physical pixels, in three scopes: region, window,
or fullscreen display under the cursor. The store keeps the image as a
date-sharded file with a JSON sidecar, plus a derived SQLite index that you can
rebuild from the files. Ids are ULIDs, dedupe is exact sha256, and retention can
delete one day or everything.

Memory is the same shape and a different subject. Entries are Markdown with front
matter, typed episodic, semantic or procedural, with a rebuildable SQLite FTS
index. The files are the source of truth and the index is a cache, so a corrupt
index never costs you a memory.

A meeting reads both sides of a call. The microphone arrives through `cpal` and
the other side through ScreenCaptureKit, at whatever rate each device chose.
`mixer.rs` downmixes both to mono, resamples to 16 kHz, and sums them under a soft
limiter so two people talking at once stay inside ±1. If Screen Recording is
refused, the recorder still runs on the microphone alone and says so.

---

## 🧩 Models

Every downloaded model below is a file the app fetches once, after it shows the
size, and keeps with the sha256 it computed beside it. The macOS system voice is
the one exception, because it uses the voices already on your Mac. The ids and the
exact byte counts are in [`shell/src-tauri/src/models.rs`](shell/src-tauri/src/models.rs).

### 🎙 Speech to text

The engine is **whisper.cpp 1.9.4**, vendored into
`shell/src-tauri/vendor/whisper-rs-sys` and reached through `whisper-rs` 0.16.0 and
`whisper-rs-sys` 0.15.0. ggml is **0.23.0**. That one build carries the parakeet
library too (`whisper.cpp/src/parakeet.cpp`), which is how a single engine serves
both model families.

| Model | Version | File | Size | Quantization | Languages |
|---|---|---|---|---|---|
| **Whisper Base** (default) | whisper.cpp 1.9.4 ggml | `ggml-base-q5_1.bin` | 59.7 MB | q5_1 | Multilingual, `auto` / `en` / `id` |
| **Whisper Small** | whisper.cpp 1.9.4 ggml | `ggml-small-q5_1.bin` | 190.1 MB | q5_1 | Multilingual, `auto` / `en` / `id` |
| **NVIDIA Parakeet TDT 0.6B** | v2 | `ggml-parakeet-tdt-0.6b-v2-q5_0.bin` | 427.5 MB | q5_0 | English only, `auto` / `en` |

Whisper weights come from [ggerganov/whisper.cpp on
Hugging Face](https://huggingface.co/ggerganov/whisper.cpp). The Parakeet GGML
file comes from
[JoaoZaokk/parakeet-tdt-0.6b-v2-ggml](https://huggingface.co/JoaoZaokk/parakeet-tdt-0.6b-v2-ggml).

**For Indonesian, select a Whisper model.** Parakeet is an English-only model: it
does not support Indonesian, and it returns English text for Indonesian speech.
Whisper `base` and Whisper `small` are multilingual, and Ruoxi asks Whisper to
detect the language for each transcription.

### 🔊 Text to speech

| Model | Version | File | Size | Voices |
|---|---|---|---|---|
| **Kokoro 82M** (default) | FP32 ONNX export | `kokoro-tiny.onnx` | 325.5 MB | 54 |
| **Kokoro voicepacks** | v1.0 | `voices-v1.0.bin` | 28.2 MB | required by the model |
| **macOS system voice** | the voices installed on your Mac | none | 0 | every voice in `say -v ?` |

Kokoro runs through `kokoro-micro` 1.3.0, and `rodio` 0.22.2 plays the samples.
The system voice path uses `/usr/bin/say` and needs no download.

The `kokoro-tiny.onnx` name comes from the export repo,
[`8b-is/kokoro-tiny`](https://github.com/8b-is/kokoro-tiny), not from a quantized
build: `TTS_CATALOG` fetches the full FP32 export of the 82M model from
`models/0.onnx` there and saves it under that name, which is where the 325.5 MB
comes from. The voicepack comes from `thewh1teagle/kokoro-onnx`, release
`model-files-v1.1`.

### 💬 Language model

Ruoxi ships no language-model weights. You name the endpoint and the models.

| Piece | What you provide |
|---|---|
| Base URL | Any OpenAI-compatible endpoint |
| Text model | One model name |
| Vision model | A model name for requests that carry a capture |

---

## 🚀 Install and run

**Prerequisites:** macOS for the tray shell. Python 3.11 or later with
[`uv`](https://docs.astral.sh/uv/). Node and `pnpm`, and a Rust toolchain, for the
desktop shell.

Run the `make` targets from the repo root:

| Command | What it does |
|---------|--------------|
| `make shell` | Installs the dependencies, builds the UI and starts the tray app from a static build. There is no hot reload. |
| `make shell-dev` | Starts the same app in dev mode. Vite serves with hot reload on `:5173`, and a Rust change triggers a rebuild and relaunch. |
| `make run-cli` | Starts the terminal chat (`uv run nova`). |
| `make test` | Runs the Python test suite (`uv run pytest`). |
| `make shell-test` | Runs the Rust shell test suite. |

The desktop shell starts the Python brain as a sidecar over stdio JSON-RPC and
supervises it. You do not start a second command.

To build a release:

```bash
scripts/build-brain.sh      # freeze the Python brain into the bundle resource
make shell-package          # check the staged brain, then bundle the .dmg
# → shell/src-tauri/target/release/bundle/dmg/Ruoxi_0.1.0_aarch64.dmg
```

Shell details are in [`shell/README.md`](shell/README.md). That file covers the dev
URLs, the `index.html?view=panel|overlay|setup|settings|timeline` harness and the
packaging notes.

### 📦 Run the unsigned DMG on another Mac

The build uses ad-hoc signing and has no notarization. Gatekeeper does not know
the app. `make shell-package` bundles the frozen brain staged by
`scripts/build-brain.sh` as the app resource, and the shell defaults to that
binary when `sidecar_command` is untouched. On the target Mac:

1. Copy the DMG to the Mac. Drag `Ruoxi.app` into `/Applications`.
2. Remove the quarantine flag that Gatekeeper adds to a copied binary. Without
   this step macOS reports the app as *damaged and can't be opened*:
   ```bash
   xattr -dr com.apple.quarantine /Applications/Ruoxi.app
   ```
   A right-click and then *Open* also works for a plain unidentified-developer
   warning. The `xattr` command always works for an ad-hoc build.
3. Start the app. On a clean install the setup ritual opens. Grant **Screen
   Recording**, **Microphone** and **Accessibility** when the ritual asks. Each
   row gives its reason. The speech and voice model weights download on first
   use. If you denied a permission before, reset it first:
   ```bash
   tccutil reset ScreenCapture com.ruoxi.shell && tccutil reset Microphone com.ruoxi.shell
   ```
4. Expect two prompts one time on a freshly built binary. The first is a Keychain
   dialog: click *Always Allow*. The second is the first model download for
   speech-to-text and for voice. The row shows the size before the download
   starts.
5. Add your model key in **Settings, Models**. Offline mode is already on from
   the first start. Leave it on to stay fully on-device, and turn it off only when
   you want cloud answers.

Signing with notarization remains open (there is no Apple Developer account yet);
the frozen brain is staged separately with `scripts/build-brain.sh` before
`make shell-package`. Work item W6 tracks the packaging path.

### 🔐 Permissions and why each one exists

| Permission | Why Ruoxi asks for it | How Ruoxi uses it |
|---|---|---|
| **Screen Recording** | Ruoxi must see the part of the screen that you point at, and no other part. | Without this permission macOS gives the app an image of the wallpaper only. |
| **Microphone** | Push-to-talk needs your voice. | Ruoxi opens the microphone only while you hold the key. It discards the audio after transcription. |
| **Accessibility** | The global hotkeys need it. | Ruoxi reads keyboard events only. It never clicks and never types. |

---

## 🧭 Entry points

| Entry point | Command | File | Use case |
|---|---|---|---|
| **Desktop tray companion** | `make shell` or `make shell-dev` | `shell/` | The app in this README. It starts and supervises the brain sidecar. |
| **Brain sidecar** | `python -m app.interfaces.sidecar` | `src/app/interfaces/sidecar/` | The stdio JSON-RPC brain. The desktop shell starts it. Do not start it by hand. |
| **CLI chat** | `nova` or `uv run nova` | `src/app/interfaces/cli/app.py` | Interactive terminal chat |

For the CLI, copy `.env.example` to `.env`. Set `LITE_LLM_API_KEY`, and set
`BRAVE_API_KEY` if you want web search. `langgraph.json` is stale and Ruoxi does
not use it.

---

## ✅ Status

**Working today**

- The tray app captures a region, the frontmost window or the whole screen. It
  also has the region overlay and a capture store with sha256 dedupe.
- The voice-ask panel works end to end: `Ready → Listening → Transcribing →
  Thinking → Writing → Complete`. The capture is the context, and the answer
  cites its capture.
- The panel floats above other apps, fullscreen apps included, and does not take
  focus. <kbd>Esc</kbd> cancels an ask or stops the read-aloud. <kbd>⌥⇧D</kbd>
  dismisses the panel.
- Speech-to-text runs on this Mac with Whisper or Parakeet. Text-to-speech runs
  with Kokoro or the system voice. Ruoxi manages the model downloads.
- A cloud language model over any OpenAI-compatible endpoint. The key is in the
  Keychain, and Offline mode blocks the cloud.
- The six-step setup ritual, Settings and the Timeline.
- Local memory with a citation guard, and memory-grounded answers while offline.
- Meeting capture: the tray command records a meeting, writes its transcript,
  and files a note in the Obsidian vault.

**Known gaps**

- The `.dmg` does not bundle a Python runtime. The brain needs a Python with the
  repo dependencies. Set `sidecar_command` to your virtualenv. See
  [Run the unsigned DMG on another Mac](#-run-the-unsigned-dmg-on-another-mac).
- Builds are unsigned. Expect a Gatekeeper warning, and one Keychain prompt the
  first time that a freshly built binary starts.
- Parakeet is English only. Select Whisper for Indonesian.
- Speech inference runs on the CPU. The default build has no Metal path, and a
  benchmark verdict decides whether `auto` may select one. RFC-0012 records the
  decision to measure it.
- A running meeting has no indicator on the screen and no confirmation before it
  starts. The tray menu item changes to a stop command, and that is the only
  sign. A PRD proposes an on-screen indicator and a consent prompt.

---

## 🔗 Documentation

- [Design system](docs/DESIGN.md): tokens, type and motion. Run
  `python3 scripts/verify_design_md.py` to re-validate.
- [System flow](docs/SYSTEM_FLOW.md): how capture, panel, brain and memory
  exchange data.
- [Demo video](docs/demo): the HyperFrames composition behind the clip, rendered
  over real captures.
- [Shell README](shell/README.md): the dev harness, packaging and permissions.
- [RFCs](docs/rfc): RFC-0002 platform shell, RFC-0004 voice, RFC-0007 memory,
  RFC-0012 speech on the GPU.
- [PRDs](docs/prd): the backlog that the feature loop builds one requirement at
  a time.

---

## 🛠 How a change lands

Each change goes on its own branch, cut from `stage`. The branch carries a
conventional commit with a scope and the `Owner: Maxxoto` trailer. A pull request
to `stage` carries the proof. [`AGENTS.md`](AGENTS.md) is the contract for the
branch, the commit and the pull request.
