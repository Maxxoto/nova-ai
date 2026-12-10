#!/usr/bin/env bash
# Regenerate the speech fixtures `examples/stt_bench.rs` measures against
# (PRD `gpu-speech-backend` R5, RFC-0012 §4.3).
#
#   bash shell/src-tauri/fixtures/stt/make-fixtures.sh [out-dir]
#
# Writes into <out-dir> (default: this directory):
#
#   ptt.wav                  3.2 s, one utterance, known text — committed, so a
#                            measurement does not need `say` to reproduce it
#   meeting_long.wav         297 s of continuous speech, eight paragraphs
#   meeting_chunk_NN.wav     ten consecutive chunks of it: nine at 30.0 s and
#                            the tenth at 27.3 s, the length the app's meeting
#                            path transcribes at a time
#
# The audio is spoken by macOS `say` and encoded by `afconvert`, then joined and
# cut by python3's own `wave` module — no other dependency, and no fixture in
# the repository larger than the 107 KB clip. Every file is 16 kHz mono 16-bit
# PCM, which is what `read_wav_mono_16k` expects, so a measurement does not
# silently exercise the resampler instead of the engine.
#
# The text is committed with the audio because the numbers only mean something
# next to a transcript that can be compared exactly (RFC-0012 §4.3, "a faster
# wrong transcript is worthless").
set -euo pipefail

OUT="${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)}"
mkdir -p "$OUT"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# ~175 words per minute, Samantha: the reference voice on the machine this was
# measured on. A different voice changes the numbers and not the shape.
VOICE="Samantha"
RATE="175"

PTT_TEXT="Set a reminder to call the dentist tomorrow morning at nine."

# Eight paragraphs of one meeting, in the order they are spoken, so that the
# ten 30 s chunks are consecutive slices of a single recording.
MEETING_TEXTS=(
	"Welcome everyone to the Tuesday planning meeting. Today we are reviewing the progress on the desktop companion and the speech pipeline that runs inside it. First, the capture system now records system audio alongside the microphone, so a meeting can be transcribed without asking anyone to install a virtual device. Second, the memory store was rebuilt so that a deleted capture no longer leaves a dangling reference in the index. Third, the panel can now answer a question with citations that survive a tool call, which means a follow up question does not lose the source. We spent most of last week on the tray behaviour, because the trim notice confused people when it appeared while a meeting was being recorded. The fix was to move the notice behind the recording state, so the two never overlap. Next week the plan is to finish the onboarding screen, then run the full packaging check on a clean machine. Please leave comments on the pull request before Friday, and remember that the review is blocking the release branch. The last item on the agenda is the language setting, which now reads the system locale instead of a hard coded default. That change is small, but it removes the most common complaint from the first run experience. Thank you all for joining, and I will send the notes this afternoon."
	"The second topic is the speech pipeline itself. Every transcription this app has done ran on the Central Processing Unit, because the build never asked for anything else. The build script defines the Metal flag as off unless the feature is enabled, so at engine start the backend search finds only the Basic Linear Algebra library and the processor, and prints that no graphics device was found. That line is honest, but it is also a decision that nobody made on purpose. On a machine with a capable graphics processor, a reader is right to ask whether the app is broken. It is not broken, it was simply never asked."
	"The third topic is the workload, which has changed since the first version shipped. A year ago a transcription was one short clip per question, maybe ten seconds of speech at a time. Since the meeting secretary and the start a meeting feature, a meeting is transcribed continuously, thirty seconds at a time, for an hour. That is the workload where a graphics processor is supposed to matter, and it is also the workload where a decision that was invisible per clip becomes a story about battery and heat per meeting. We should measure it rather than assume it."
	"The fourth topic is what we measure. For each backend and each workload we record the wall time, the real time factor, the resident memory of the process, whether the transcript is identical, and how many times the graphics path fell back to the processor for an operation it does not implement. A faster wrong transcript is worth nothing, and a silent fallback is worse than no graphics path at all, because it looks like success while it copies data between two devices. If the numbers do not justify the change, the value of the work is the recorded verdict and the ability to reverse it in one line."
	"To close, the action items are straightforward. Review the pull request, run the benchmark on your own machine, and post the numbers in the thread so we can compare. The release branch stays blocked until the review is complete, and the packaging check runs on a clean machine next Monday. Thanks again, and I will circulate these notes with the fixture and the commands so anyone can repeat the measurement without guessing."
	"There is one more item before we finish, and it is the one I expect the most discussion on. The memory surface has been rebuilt so that a deleted capture no longer leaves a dangling reference behind in the search index. That sounds like housekeeping, but the first symptom people reported was a citation that opened nothing, which made the assistant look unreliable even when the answer was correct. The rule we adopted is simple, a capture is either present and citable or gone and forgotten, and there is no state in between. The same rule now applies to the trim notice, which no longer appears while a recording is in progress. Those two fixes are what the next release notes will lead with."
	"Finally, a word about how we decide. A measurement is not an opinion, so the number that justifies turning the graphics path on has to be written down in the repository, next to the command that produced it. If the graphics path turns out to be slower on short clips, which is a real possibility because the first dispatch carries a cost, then the recorded verdict stays on the processor and the compiled feature stays unused. That is a perfectly good outcome, because the next person who reads the log and sees that no graphics device was found will find a decision instead of an accident, and they will be able to check the numbers themselves."
	"One more note on the fixture itself. The clip we measure with has to contain real speech whose text we know, because a tone tells us only how fast the model decodes silence. We commit the short clip and a script that regenerates the long recording, so the measurement can be repeated on another machine without shipping four minutes of audio in the repository. Everything else stays the same, the same model, the same build profile, the same number of passes, and the same machine, because a comparison across machines is a different question."
)

speak() { # speak <text> <out.wav>
	say -v "$VOICE" -r "$RATE" -o "$TMP/line.aiff" "$1"
	afconvert -f WAVE -d LEI16@16000 -c 1 "$TMP/line.aiff" "$2"
}

speak "$PTT_TEXT" "$OUT/ptt.wav"

for i in "${!MEETING_TEXTS[@]}"; do
	speak "${MEETING_TEXTS[$i]}" "$TMP/part_$i.wav"
done

python3 - "$TMP" "$OUT" <<'PY'
import sys, wave

tmp, out = sys.argv[1], sys.argv[2]
parts = [f"{tmp}/part_{i}.wav" for i in range(8)]
long_path = f"{out}/meeting_long.wav"

with wave.open(long_path, "wb") as dst:
    dst.setnchannels(1)
    dst.setsampwidth(2)
    dst.setframerate(16000)
    for path in parts:
        with wave.open(path) as src:
            dst.writeframes(src.readframes(src.getnframes()))

with wave.open(long_path) as src:
    rate, total = src.getframerate(), src.getnframes()
    chunk = rate * 30
    for index in range(10):
        start = index * chunk
        src.setpos(start)
        with wave.open(f"{out}/meeting_chunk_{index + 1:02d}.wav", "wb") as dst:
            dst.setnchannels(1)
            dst.setsampwidth(2)
            dst.setframerate(rate)
            dst.writeframes(src.readframes(min(chunk, total - start)))
    print(f"{long_path}: {total / rate:.2f} s, ten chunks of 30 s (the last is {(total - 9 * chunk) / rate:.2f} s)")
PY

echo "wrote $OUT/ptt.wav, $OUT/meeting_long.wav and $OUT/meeting_chunk_01.wav … _10.wav"
