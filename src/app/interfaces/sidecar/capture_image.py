"""RFC-0003 §4.5 vision handoff: the model gets a scaled copy, the file stays put.

The RFC budgets the model-facing image at a "max edge ~1568 px class" and says
the original stays on disk untouched, but nothing enforced it: ``server.py``
base64ed ``abs_path`` unchanged. R1 made a region capture store the whole
display frame, so an ask on a 3024×1964 capture now attaches roughly four times
the budget in vision tokens — the cost RFC-0003 §4.5 warns is the one that
dominates a request.

The resize is done by ``/usr/bin/sips`` rather than in Python for two reasons,
both measured on this tree:

- The sidecar's dependency set is fixed (RFC-0003 has no image library in it,
  and the loop may not add a package), so Pillow is not available.
- A pure-Python PNG decode of one frame is seconds of blocking work on the ask
  path: an adaptive-filtered 24 MB frame has to be unfiltered byte by byte
  before a single pixel can be averaged.

``sips`` ships with macOS, the only platform the shell targets (it already calls
``/usr/sbin/screencapture``), so this adds no package and no network. When the
tool is missing or fails, the original bytes are returned unchanged and the
failure is logged rather than raised: a slightly fat image beats an ask that
cannot see the screen at all.
"""

from __future__ import annotations

import logging
import os
import shutil
import subprocess
import tempfile
from pathlib import Path

LOG = logging.getLogger(__name__)

#: RFC-0003 §4.5: "max edge ~1568 px class (vision-model friendly), preserving
#: aspect; original stays on disk untouched".
MAX_EDGE_PX = 1568

#: macOS' image resampler. Resolved once, so a missing tool is a logged miss and
#: not a traceback on the ask path.
SIPS = shutil.which("sips") or "/usr/bin/sips"

#: A resample of one frame is tens of milliseconds; a hung child must not hold
#: the ask open forever.
SIPS_TIMEOUT_S = 20.0

PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"


def png_dimensions(data: bytes) -> tuple[int, int] | None:
    """``(width, height)`` from a PNG's IHDR, without decoding the pixels.

    Same read as the shell's ``capture::png_dimensions``: the two big-endian u32
    fields after the signature, the chunk length and the ``IHDR`` tag. Anything
    that is not a PNG returns ``None`` instead of raising.
    """
    if len(data) < 24 or not data.startswith(PNG_SIGNATURE) or data[12:16] != b"IHDR":
        return None
    width = int.from_bytes(data[16:20], "big")
    height = int.from_bytes(data[20:24], "big")
    if width == 0 or height == 0:
        return None
    return width, height


def for_model(path: str, max_edge: int = MAX_EDGE_PX) -> bytes | None:
    """The bytes to attach for the capture at ``path``: scaled to ``max_edge``.

    Returns ``None`` when the file cannot be read, so a missing capture degrades
    to a text-only ask instead of failing it. The file itself is never written
    to — the timeline and the memory index keep reading the original.
    """
    try:
        original = Path(path).read_bytes()
    except OSError as exc:
        LOG.warning("capture image unreadable: %s (%s)", path, exc)
        return None

    size = png_dimensions(original)
    if size is None:
        LOG.warning("capture image is not a PNG, handed over as-is: %s", path)
        return original
    if max(size) <= max_edge:
        return original

    scaled = _resample(path, max_edge)
    if scaled is None:
        return original
    scaled_size = png_dimensions(scaled)
    if scaled_size is None or max(scaled_size) > max_edge:
        LOG.warning(
            "capture image still %s after resample, handed over as-is: %s",
            scaled_size,
            path,
        )
        return original
    LOG.info("capture image %s → %s for the model", size, scaled_size)
    return scaled


def for_model_bytes(data: bytes, max_edge: int = MAX_EDGE_PX) -> bytes | None:
    """The bytes to attach for a frame the shell holds in memory.

    A watched frame lives in the shell's ring buffer and never reaches disk
    (R3 of ``docs/prd/coach-the-game.md``), so an ask about a live window has no
    path to resample. This is the same budget as ``for_model`` — RFC-0003 §4.5's
    ``max_edge`` — measured from the PNG's own header, with ``sips`` reading a
    scratch copy that is gone before this returns. The bytes handed in are never
    modified, and a frame that cannot be resampled is attached as it is: a fat
    image beats an ask that cannot see the window at all.
    """
    size = png_dimensions(data)
    if size is None:
        LOG.warning("watched frame is not a PNG, handed over as-is")
        return data
    if max(size) <= max_edge:
        return data

    with tempfile.TemporaryDirectory(prefix="nova-model-") as scratch:
        path = os.path.join(scratch, "frame.png")
        try:
            Path(path).write_bytes(data)
        except OSError as exc:
            LOG.warning("watched frame unwritable: %s", exc)
            return data
        scaled = _resample(path, max_edge)
    if scaled is None:
        return data
    scaled_size = png_dimensions(scaled)
    if scaled_size is None or max(scaled_size) > max_edge:
        LOG.warning(
            "watched frame still %s after resample, handed over as-is", scaled_size
        )
        return data
    LOG.info("watched frame %s → %s for the model", size, scaled_size)
    return scaled


def _resample(path: str, max_edge: int) -> bytes | None:
    """``path`` resampled so neither edge exceeds ``max_edge``, as PNG bytes."""
    with tempfile.TemporaryDirectory(prefix="nova-model-") as scratch:
        out = os.path.join(scratch, "model.png")
        try:
            proc = subprocess.run(
                [SIPS, "--resampleHeightWidthMax", str(max_edge), path, "--out", out],
                capture_output=True,
                check=False,
                timeout=SIPS_TIMEOUT_S,
            )
        except (OSError, subprocess.SubprocessError) as exc:
            LOG.warning("capture image resample failed: %s (%s)", path, exc)
            return None
        if proc.returncode != 0 or not os.path.isfile(out):
            LOG.warning(
                "capture image resample exited %s: %s (%s)",
                proc.returncode,
                path,
                proc.stderr.decode("utf-8", "replace").strip()[:200],
            )
            return None
        return Path(out).read_bytes()


def resize_png(data: bytes, max_edge: int = MAX_EDGE_PX) -> bytes | None:
    """``data`` as the bytes to attach, scaled to ``max_edge`` like a capture.

    The live-context path (R2 of ``docs/prd/live-companion.md``) hands over PNG
    bytes the shell holds in memory, not a path, so there is no stored file to
    leave untouched — but the same budget applies, because a watched window is
    the whole screen and every frame is paid for at vision prices. ``sips``
    still does the work; the bytes are written to a scratch file only long
    enough to be resampled, and never to a capture path.

    Bytes that are not a PNG, or are already inside the budget, come back
    unchanged; a resample that fails degrades to the original bytes, exactly as
    :func:`for_model` does.
    """
    if not data:
        return None
    size = png_dimensions(data)
    if size is None or max(size) <= max_edge:
        return data

    with tempfile.TemporaryDirectory(prefix="nova-live-") as scratch:
        source = os.path.join(scratch, "frame.png")
        try:
            Path(source).write_bytes(data)
        except OSError as exc:
            LOG.warning("live frame unwritable for resample: %s", exc)
            return data
        scaled = _resample(source, max_edge)

    if scaled is None:
        return data
    scaled_size = png_dimensions(scaled)
    if scaled_size is None or max(scaled_size) > max_edge:
        LOG.warning(
            "live frame still %s after resample, handed over as-is", scaled_size
        )
        return data
    LOG.info("live frame %s → %s for the model", size, scaled_size)
    return scaled
