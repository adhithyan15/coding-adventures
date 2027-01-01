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

import contextlib
import io
import json
import sys
import tempfile
import unittest
from pathlib import Path
from typing import ClassVar

sys.path.insert(0, str(Path(__file__).resolve().parent))
import analyze
import compare
import oracle

HOOK = 10  # cycles from t_in to t_out, every hook
GAP = 30  # cycles from one hook's t_out to the next one's t_in
OVERHEAD = 1000  # call cycles outside the effect region
START = 0xFFFF_FF00  # the counter wraps inside the region
CPU_HZ = 1_000_000  # one cycle per microsecond, so microseconds are cycles


def sealed(lines: list[str]) -> str:
    body = "".join(line + "\n" for line in lines)
    return body + f"#SUM {analyze.fnv1a(body.encode())}\n"


def toggle_trial(extra_after: bool, ran_in: str = "") -> tuple[str, int, int]:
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
    if ran_in:
        header += f" ran_in={ran_in}"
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


    def test_fast_cells_only_time_witnessed_fast_trials(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root) / "embedded-toggle.txt"
            path.write_text(
                "#HOSTMETA board=esp32 mode=embedded wl=toggle trials=3\n"
                + sealed(
                    [
                        f"#BVMBOOT board=esp32 mode=embedded wl=toggle cpu_hz={CPU_HZ}"
                        " extra_features=embedded-fast"
                    ]
                )
                + "".join(toggle_trial(False, ran_in)[0] for ran_in in ("fast", "stack", ""))
            )
            cell = analyze.analyse_cell(path, "embedded", "toggle")
        self.assertEqual(cell["match"], 1)
        self.assertEqual(cell["call_us"]["n"], 1)
        self.assertEqual([m["ran_in"] for m in cell["mismatch"]], ["stack", None])

    def test_fast_footprint_requires_matching_boot_features(self):
        problems = analyze.readback_problems(
            "embedded toggle", {"extra_features": "embedded-fast"}, [{}]
        )
        self.assertEqual(len(problems), 1)
        self.assertIn("extra_features", problems[0])


class NothingAbsentIsAssumed(unittest.TestCase):
    """analyze.py and compare.py refuse a record with a field missing."""

    GOOD: ClassVar[dict] = {
        "status": "complete",
        "dirty_files_at_start": 0,
        "finished": "t",
    }

    def run_problems(self, meta: dict) -> list[str]:
        with tempfile.TemporaryDirectory() as root:
            (Path(root) / "meta.json").write_text(json.dumps(meta))
            return analyze.run_problems(Path(root), [], {})

    def test_a_missing_status_or_dirty_count_is_refused(self):
        good = self.run_problems(self.GOOD)
        for why in ("run status", "uncommitted", "dirty_files_at_start"):
            self.assertFalse([p for p in good if why in p], good)
        for field, why in (
            # "finished" is still there: it says nothing about success.
            ("status", "run status is not recorded: no reason recorded"),
            ("dirty_files_at_start", "meta.json records no dirty_files_at_start"),
        ):
            with self.subTest(field):
                meta = {k: v for k, v in self.GOOD.items() if k != field}
                self.assertIn(why, self.run_problems(meta))

    def test_a_cell_with_no_number_of_trials_asked_for_is_refused(self):
        trial = toggle_trial(False)[0]
        boot = sealed([f"#BVMBOOT board=esp32 mode=native cpu_hz={CPU_HZ}"])
        for asked in ("", " trials=", " trials=0", " trials=x"):
            with self.subTest(asked), tempfile.TemporaryDirectory() as root:
                path = Path(root) / "native-toggle.txt"
                host = f"#HOSTMETA board=esp32 mode=native wl=toggle{asked}\n"
                path.write_text(host + boot + trial)
                with self.assertRaisesRegex(SystemExit, "no number of trials"):
                    analyze.analyse_cell(path, "native", "toggle")

    def test_a_run_that_names_no_commit_is_not_compared(self):
        with tempfile.TemporaryDirectory() as root:
            for meta, status in (({"commit": "c0"}, 0), ({}, 1), ({"commit": ""}, 1)):
                run = Path(root) / "a"
                run.mkdir(exist_ok=True)
                (run / "meta.json").write_text(json.dumps(meta))
                (run / "summary.json").write_text(
                    json.dumps({"cells": [], "footprint": {}})
                )
                out = io.StringIO()
                with self.subTest(meta=meta), contextlib.redirect_stderr(out):
                    with contextlib.redirect_stdout(out):
                        code = compare.main([str(run)])
                    self.assertEqual(code, status, out.getvalue())
                    self.assertEqual("names no commit" in out.getvalue(), bool(status))

    def test_a_summary_without_its_counts_is_not_compared(self):
        cell = {"mode": "live", "workload": "mix", "boot": {}, "trials": 1, "match": 1}
        with tempfile.TemporaryDirectory() as root:
            run = Path(root)
            (run / "meta.json").write_text(json.dumps({"commit": "c0"}))
            for key, has in (
                ("requested", {"corrupt": []}),
                ("corrupt", {"requested": 1}),
            ):
                summary = {"cells": [{**cell, **has}], "footprint": {}}
                (run / "summary.json").write_text(json.dumps(summary))
                out = io.StringIO()
                with self.subTest(key), contextlib.redirect_stderr(out):
                    with contextlib.redirect_stdout(out):
                        code = compare.main([str(run)])
                    self.assertEqual(code, 1, out.getvalue())
                    self.assertIn(
                        f"summary.json records no '{key}' for 1 cell(s)", out.getvalue()
                    )


if __name__ == "__main__":
    unittest.main()
