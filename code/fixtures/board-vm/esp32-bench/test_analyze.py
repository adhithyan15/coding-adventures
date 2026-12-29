#!/usr/bin/env python3
"""Tests for the net-of-hook timings in analyze.py.

Run: python3 test_analyze.py

A trial's gross region includes the time spent inside each hook, from its
entry (t_in) to its effect completing (t_out). That work is the same in
every mode, so it pulls every ratio between modes toward 1; analyze.py
also reports each region net of it. These tests build a toggle trial with
known numbers (every hook 10 cycles, every gap between hooks 30) and check
both figures, across the 32-bit counter's wrap.
"""

from __future__ import annotations

import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import analyze
import oracle

HOOK = 10  # cycles from t_in to t_out, every hook
GAP = 30  # cycles from one hook's t_out to the next one's t_in
OVERHEAD = 1000  # call cycles outside the effect region
START = 0xFFFF_FF00  # the counter wraps inside the region
CPU_HZ = 1_000_000  # one cycle per microsecond, so microseconds are cycles


def sealed(lines: list[str]) -> str:
    body = "".join(line + "\n" for line in lines)
    return body + f"#SUM {analyze.fnv1a(body.encode())}\n"


def toggle_trial(extra_after: bool) -> tuple[str, int, int]:
    """A sealed native toggle trial, and its expected gross and net region.

    With `extra_after`, a clock read (kind 6, not an effect) follows the
    last effect: it is inside the call region but not the effect region."""
    events, (kind, value) = oracle.expected("toggle")
    lines, t = [], START
    for k, pin, arg in events:
        t_in, t_out = t, (t + HOOK) & 0xFFFF_FFFF
        lines.append(f"{k} {pin} {arg} {t_in} {t_out}")
        t = (t_out + GAP) & 0xFFFF_FFFF
    if extra_after:
        lines.append(f"6 0 0 {t} {(t + HOOK) & 0xFFFF_FFFF}")
    n = len(events)
    region = n * HOOK + (n - 1) * GAP
    call = region + OVERHEAD + (HOOK if extra_after else 0)
    header = f"#BVMTRACE status=0 kind={kind} value={value} call={call} n={len(lines)}"
    return sealed([header, *lines]), region, call


class NetOfHookTimings(unittest.TestCase):
    def test_in_hook_cycles_counts_only_events_inside_the_span(self):
        events = [(2, 2, 1, 100, 110), (2, 2, 0, 140, 150), (6, 0, 0, 200, 210)]
        self.assertEqual(analyze.in_hook_cycles(events), 30)
        self.assertEqual(analyze.in_hook_cycles(events, 100, 150), 20)
        # One that starts inside and ends outside is not wholly inside.
        self.assertEqual(analyze.in_hook_cycles(events, 100, 145), 10)
        # Across the wrap.
        wrapped = [(2, 2, 1, 0xFFFF_FFF0, 0x0000_0004)]
        self.assertEqual(analyze.in_hook_cycles(wrapped, 0xFFFF_FFF0, 0x10), 20)

    def test_a_cell_reports_gross_and_net_regions(self):
        for extra_after in (False, True):
            trial, region, call = toggle_trial(extra_after)
            events = len(oracle.expected("toggle")[0])
            with tempfile.TemporaryDirectory() as root:
                path = Path(root) / "native-toggle.txt"
                path.write_text(
                    "#HOSTMETA board=esp32 mode=native wl=toggle trials=1\n"
                    + sealed(
                        [f"#BVMBOOT board=esp32 mode=native wl=toggle cpu_hz={CPU_HZ}"]
                    )
                    + trial
                )
                cell = analyze.analyse_cell(path, "native", "toggle")
            self.assertEqual(cell["match"], 1, extra_after)
            self.assertEqual(cell["effect_region_us"]["median"], region)
            self.assertEqual(cell["effect_region_net_us"]["median"], (events - 1) * GAP)
            self.assertEqual(cell["call_us"]["median"], call)
            hooks = events * HOOK + (HOOK if extra_after else 0)
            self.assertEqual(cell["call_net_us"]["median"], call - hooks)


if __name__ == "__main__":
    unittest.main()
