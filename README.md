# 🌌 Ruoxi — point at anything, then ask

<div style="text-align:center">

<p align="center">
<img src="assets/ruo-2.png" alt="Ruoxi" style="border-radius:24px; width:220px">
</p>

**A menu-bar AI companion for your screen**

Ruoxi lives in the menu bar. Press a shortcut and box a part of the screen. Hold
one key and say what you want to know. The answer appears in a panel beside your
work. The answer cites the capture it came from. The voice and the models run on
this Mac. The brain under the panel is a pure-Python agent loop that you can read
from end to end.

Ruoxi has no account and no cloud sync. It captures nothing that you did not ask
for.

</div>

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
**Transcribes** your question and writes the answer beside your work. The answer
cites the capture that you made. The clip ends on the six-step setup. The speech,
voice and language-model choices stay on this Mac.

The clip is a [HyperFrames](https://github.com/heygen-com/hyperframes)
composition. HTML goes in and a deterministic MP4 comes out. To rebuild it:

```bash
cd docs/demo && npx hyperframes render -o ruoxi-demo.mp4
```

The composition, its fonts and the source captures live in
[`docs/demo/`](docs/demo/).

---

## ✨ What it does

| | |
|---|---|
| **Capture** | <kbd>⌥⇧R</kbd> boxes a region. <kbd>⌥⇧W</kbd> takes the frontmost window. <kbd>⌥⇧F</kbd> takes the whole screen. You can rebind all three keys in Settings. |
| **Ask by voice** | Hold <kbd>⌥⇧V</kbd>, or hold the pill in the panel, and speak. Ruoxi transcribes the question on this Mac with Whisper or Parakeet. |
| **The panel** | The panel opens **Ready** with your capture as its context. It then shows **Listening**, **Transcribing**, **Thinking**, **Writing** and **Complete**. The answer cites its capture. On the desktop the panel is a **44 px mini mark**. Double-click it to expand. Double-click the header to collapse it. Drag the card from any point except the buttons. |
| **Never in the way** | The panel floats above other apps and follows you across Spaces. It never takes keyboard focus from your work. |
| **Cancel or dismiss** | <kbd>Esc</kbd> cancels a running ask and stops the read-aloud. <kbd>Esc</kbd> never dismisses the panel. <kbd>⌥⇧D</kbd> dismisses the panel. |
| **Read aloud** | Kokoro runs on this Mac. You can also select the macOS system voice. The panel shows a speaking state. <kbd>Esc</kbd> stops the audio. |
| **Keep it** | Each capture goes into a local store, sharded by date, with sha256 dedupe. The Timeline window shows the store. **Save to memory** keeps an answer and its capture as provenance. A second save says *Already saved* and offers a 4 s Undo. Settings, **Memory** lists, searches, archives and restores each remembered item. |
| **Your call** | Offline mode keeps all data on this Mac. Cloud answers are not available while offline mode is on. Auto-capture is off for each app by default. |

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
cd shell/src-tauri && npx --yes @tauri-apps/cli@2 build
# → target/release/bundle/dmg/Ruoxi_0.1.0_aarch64.dmg
```

Shell details are in [`shell/README.md`](shell/README.md). This file covers the
dev URLs, the `index.html?view=panel|overlay|setup|settings|timeline` harness and
the packaging notes.

### 📦 Run the unsigned DMG on another Mac

The build uses ad-hoc signing and has no notarization. Gatekeeper does not know
the app. The brain sidecar is **not bundled** and needs a Python with this
repo's dependencies. On the target Mac:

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
   row gives its reason. The brain ships inside the app. The speech and voice
   model weights download on first use. If you denied a permission before,
   reset it first:
   ```bash
   tccutil reset ScreenCapture com.ruoxi.shell && tccutil reset Microphone com.ruoxi.shell
   ```
4. Expect two prompts one time on a freshly built binary. The first is a Keychain
   dialog: click *Always Allow*. Ruoxi reads the API key through the Keychain.
   The second is the first model download for speech-to-text and for voice. The
   row shows the size before the download starts.
5. Add your model key in **Settings, Models**. Ruoxi accepts any
   OpenAI-compatible endpoint and uses DeepSeek by default. To stay fully
   on-device, turn on **Offline mode** instead.

Two packaging gaps remain: signing with notarization (there is no Apple
Developer account yet) and a bundled frozen Python runtime. Work item W6 tracks
both.

### 🔐 Permissions and why each one exists

| Permission | Why Ruoxi asks for it | How Ruoxi uses it |
|---|---|---|
| **Screen Recording** | Ruoxi must see the part of the screen that you point at, and no other part. | Without this permission macOS gives the app an image of the wallpaper only. |
| **Microphone** | Push-to-talk needs your voice. | Ruoxi opens the microphone only while you hold the key. It discards the audio after transcription. |
| **Accessibility** | The global hotkeys need it. | Ruoxi reads keyboard events only. It never clicks and never types. |

### 🧩 Models: on this Mac, or on a cloud that you choose

| Choice | Options | Runs |
|---|---|---|
| **Speech to text** | Whisper `base` or `small` (multilingual), or Parakeet TDT 0.6B (**English only**) | On this Mac |
| **Text to speech** | Kokoro, or the macOS system voice | On this Mac |
| **Language model** | Any OpenAI-compatible endpoint, DeepSeek by default | Cloud, or on this Mac with Offline mode |

**For Indonesian, select a Whisper model.** Parakeet is an English-only model:
it does not support Indonesian, and it returns English text for Indonesian
speech. Whisper `base` and Whisper `small` are multilingual. Ruoxi asks Whisper
to detect the language for each transcription.

---

## 🧠 How it is put together

```
   ┌──────────────────────────────────────────────────────────┐
   │  Tauri shell (Rust)                                      │
   │  tray · global hotkeys · capture · overlay · panel       │
   │  windows · capture store (files + index, sha256 dedupe)   │
   └───────────────┬──────────────────────────────────────────┘
                   │  stdio JSON-RPC (session.ask / session.abort,
                   │  streamed back as panel:* events)
   ┌───────────────▼──────────────────────────────────────────┐
   │  Brain sidecar (pure Python)                             │
   │  AgentLoop · tool registry · LiteLLM adapter · memory     │
   └──────────────────────────────────────────────────────────┘
```

The React UI in `shell/ui` renders each surface against the design tokens in
[`docs/DESIGN.md`](docs/DESIGN.md). `python3 scripts/verify_design_md.py`
re-validates the tokens.

| Path | What lives there |
|---|---|
| `shell/` | The desktop app. `src-tauri/` holds the Rust code: tray, hotkeys, capture, windows, models, text-to-speech and speech-to-text. `ui/` holds the React and Tailwind surfaces. |
| `src/` | The Python brain: agent loop, tools, memory, model router, sidecar |
| `docs/` | `DESIGN.md` (the design system), `SYSTEM_FLOW.md`, `rfc/` (the RFCs), `prd/` (the backlog) |
| `docs/demo/` | The README demo video: a HyperFrames composition over real captures |
| `scripts/` | Design-token verification, tray-icon export and helper scripts |
| `tests/` | The Python test suite. The Rust tests live next to the shell code. |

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
  repo dependencies; set `sidecar_command` to your virtualenv. See
  [Run the unsigned DMG on another Mac](#-run-the-unsigned-dmg-on-another-mac).
- Builds are unsigned. Expect a Gatekeeper warning, and one Keychain prompt the
  first time that a freshly built binary starts.
- Parakeet is English only. Select Whisper for Indonesian.
- Speech inference runs on the CPU. The build does not include the Metal
  backend; RFC-0012 records the decision to measure it.
- A running meeting has no indicator on the screen and no confirmation before it
  starts. The tray menu item changes to a stop command, and that is the only
  sign. A PRD proposes an on-screen indicator and a consent prompt.

---

## 🔗 Documentation

- [Design system](docs/DESIGN.md): tokens, type and motion. Run
  `python3 scripts/verify_design_md.py` to re-validate.
- [System flow](docs/SYSTEM_FLOW.md): how capture, panel, brain and memory
  exchange data.
- [Shell README](shell/README.md): the dev harness, packaging and permissions.
- [RFCs](docs/rfc): RFC-0002 platform shell, RFC-0004 voice, RFC-0007 memory,
  RFC-0012 speech on the GPU.
- [PRDs](docs/prd): the backlog that the feature loop builds one requirement at
  a time.
- [Demo video project](docs/demo): the HyperFrames composition behind the clip
  above.

---

## 🛠 How a change lands

Each change goes on its own branch, cut from `stage`. The branch carries a
conventional commit with a scope and the `Owner: Maxxoto` trailer. A pull
request to `stage` carries the proof. [`AGENTS.md`](AGENTS.md) is the contract
for the branch, the commit and the pull request.
