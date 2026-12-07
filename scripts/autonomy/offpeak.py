#!/usr/bin/env python3
"""Off-peak gate for the nova-ai autonomy loop.

OpenCode seats are cheap (or free) outside peak hours. This host may only run
automation inside those windows, in Asia/Jakarta (WIB, UTC+7):

    17:01 - 07:59  WIB
    11:01 - 12:59  WIB

Exit 0 when the current WIB time is inside a window, exit 1 when it is not.
Both cases print one human-readable line on stdout: the precheck log in Orca
run history is the only place an operator sees why a fire was skipped.
"""

from __future__ import annotations

import sys
from datetime import datetime, timedelta, timezone

WIB = timezone(timedelta(hours=7))

# Minute-of-day windows on the WIB clock.
WINDOWS = (
    (17 * 60 + 1, 24 * 60, "17:01-24:00"),
    (0, 7 * 60 + 59, "00:00-07:59"),
    (11 * 60 + 1, 12 * 60 + 59, "11:01-12:59"),
)


def now_wib(now: datetime | None = None) -> datetime:
    return (now or datetime.now(timezone.utc)).astimezone(WIB)


def inside(minute: int) -> bool:
    return any(start <= minute <= end for start, end, _ in WINDOWS)


def window_for(minute: int) -> str | None:
    for start, end, label in WINDOWS:
        if start <= minute <= end:
            return label
    return None


def minutes_until_open(minute: int) -> int:
    for start, _end, _label in sorted(WINDOWS, key=lambda w: w[0]):
        gap = (start - minute) % (24 * 60)
        if gap:
            return gap
    return 0


def main() -> int:
    current = now_wib()
    minute = current.hour * 60 + current.minute
    stamp = current.strftime("%H:%M WIB")
    if inside(minute):
        print(f"offpeak: {stamp} is inside {window_for(minute)} - allowed")
        return 0
    print(
        f"offpeak: {stamp} is peak time - skip, "
        f"next window in {minutes_until_open(minute)}m"
    )
    return 1


if __name__ == "__main__":
    sys.exit(main())
