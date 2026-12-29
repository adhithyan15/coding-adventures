"""Tests for w0_summary.py: it must refuse what it cannot trust.

Each test writes a small W0 run directory as `bvm-bench w0` would, with sealed
board chunks, then damages one thing and checks the summary refuses it (or,
with the flag, counts what it left out).

Run: python3 test_w0_summary.py
"""

from __future__ import annotations

import contextlib
import io
import tempfile
import unittest
from pathlib import Path

import analyze
import w0_summary


def sealed(text: str) -> str:
    return f"{text}#SUM {analyze.fnv1a(text.encode())}\n"


def boot(mode: str, features: str | None = "none", board: str = "esp32") -> str:
    field = "" if features is None else f" extra_features={features}"
    return sealed(f"#BVMBOOT board={board} mode={mode} cpu_hz=240000000{field}\n")


CLOCK = sealed("#BVMW0 clock\nt n=1000 empty=11000 millis=235000 hook=307000\n")
IPS = "#HOSTW0 ips program=spin trial=0 budget=5 insns=2000 elapsed_ms=1000 host_us=1 status=x\n"


def log(body: str, mode: str = "w0", **kwargs) -> str:
    return f"#HOSTW0 part=x board=esp32\n{boot(mode, **kwargs)}{body}#HOSTW0 done\n"


FEET = {"w0": "none", "live": "none", "live-small": "small-endpoint"}


def write_run(
    root: Path,
    logs: dict[str, str] | None = None,
    feet: dict | None = None,
    recorded: bool = True,
):
    raw = root / "raw" / "esp32"
    raw.mkdir(parents=True)
    kwargs = {} if recorded else {"features": None}
    files = {
        "w0-stack": log("", **kwargs),
        "w0-clock": log(CLOCK, **kwargs),
        "live-ips": log(IPS, "live", **kwargs),
    }
    files.update(logs or {})
    for name, text in files.items():
        (raw / f"{name}.log").write_bytes(text.encode())
    every = {k: (v if recorded else None) for k, v in FEET.items()}
    every.update(feet or {})
    for variant, features in every.items():
        build = root / "build" / f"esp32-{variant}"
        build.mkdir(parents=True)
        line = f"extra_features={features}\n" if features else ""
        (build / "footprint.txt").write_text(
            f"{line}program_bytes=10\nstatic_ram_bytes=20\n"
        )


class W0Summary(unittest.TestCase):
    def summarise(self, *flags, **kwargs):
        """(exit status, stdout, stderr) for a run written with `kwargs`."""
        out, err = io.StringIO(), io.StringIO()
        with tempfile.TemporaryDirectory() as d:
            write_run(Path(d), **kwargs)
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                code = w0_summary.main([d, *flags])
        return code, out.getvalue(), err.getvalue()

    def test_a_clean_run_is_summarised(self):
        code, out, err = self.summarise()
        self.assertEqual((code, err), (0, ""))
        self.assertIn("Rejected chunks: 0", out)
        self.assertIn("| instructions/s, spin | 2,000", out)

    def test_a_corrupted_chunk_is_left_out_counted_and_fails(self):
        damaged = log(CLOCK).replace("millis=235000", "millis=135000")
        code, out, err = self.summarise(logs={"w0-clock": damaged})
        self.assertEqual(code, 1)
        self.assertIn("Rejected chunks: 1", out)
        self.assertNotIn("port_millis", out)
        self.assertIn("esp32/w0-clock.log: #BVMW0", err)
        code, out, _ = self.summarise(
            "--allow-rejected-chunks", logs={"w0-clock": damaged}
        )
        self.assertEqual(code, 0)
        self.assertIn("| chunks rejected for a bad #SUM | 1 |", out)

    def test_a_chunk_that_lost_its_sum_line_is_rejected(self):
        cut = log(CLOCK.rsplit("#SUM", 1)[0])
        code, out, _ = self.summarise(logs={"w0-clock": cut})
        self.assertEqual(code, 1)
        self.assertIn("Rejected chunks: 1", out)

    def test_a_cut_log_is_refused(self):
        code, out, err = self.summarise(logs={"live-ips": log(IPS)[:-30]})
        self.assertEqual((code, out), (1, ""))
        self.assertIn("cut short", err)

    def test_a_missing_field_is_a_refusal_not_a_traceback(self):
        short = log(sealed("#BVMW0 clock\nt n=1000 empty=11000\n"))
        code, _, err = self.summarise(logs={"w0-clock": short})
        self.assertEqual(code, 1)
        self.assertIn("KeyError", err)

    def test_a_zero_divisor_is_a_refusal_not_a_traceback(self):
        zero = log(sealed("#BVMW0 clock\nt n=0 empty=1 millis=1 hook=1\n"))
        code, _, err = self.summarise(logs={"w0-clock": zero})
        self.assertEqual(code, 1)
        self.assertIn("ZeroDivisionError", err)

    def test_every_footprint_must_be_the_intended_image(self):
        for feet in (
            {"w0": "small-endpoint"},
            {"live": "small-endpoint"},
            {"live-small": "none"},
        ):
            code, out, err = self.summarise(feet=feet)
            self.assertEqual((code, out), (1, ""), feet)
            self.assertIn("expected", err, feet)

    def test_every_boot_line_must_be_from_a_plain_image(self):
        # A small-endpoint w0 image must not size anything, whatever its
        # footprint claims, and the flag for old runs does not excuse it.
        for name, text in (
            ("w0-clock", log(CLOCK, features="small-endpoint")),
            ("live-ips", log(IPS, "live", features="small-endpoint")),
        ):
            for flags in ((), ("--allow-unrecorded-features",)):
                code, out, err = self.summarise(*flags, logs={name: text})
                self.assertEqual((code, out), (1, ""), name)
                self.assertIn("extra_features=small-endpoint", err)

    def test_a_log_from_the_wrong_image_or_with_none_is_refused(self):
        code, _, err = self.summarise(logs={"w0-clock": log(CLOCK, "live")})
        self.assertEqual(code, 1)
        self.assertIn("not the esp32 w0 image", err)
        bare = "#HOSTW0 part=x board=esp32\n#HOSTW0 done\n"
        code, _, err = self.summarise(logs={"w0-tick": bare})
        self.assertEqual(code, 1)
        self.assertIn("image is unknown", err)

    def test_an_unrecorded_field_needs_the_flag_and_labels_every_row(self):
        code, _, err = self.summarise(recorded=False)
        self.assertEqual(code, 1)
        self.assertIn("records no extra_features", err)
        code, out, _ = self.summarise("--allow-unrecorded-features", recorded=False)
        self.assertEqual(code, 0)
        rows = [
            line
            for line in out.split("\n")
            if line.startswith("| ")
            and not line.startswith(("| quantity", "| ---", "| chunks"))
        ]
        self.assertTrue(rows)
        for row in rows:
            if "not measured" not in row and "not reported" not in row:
                self.assertIn("extra_features not recorded", row)

    def test_only_the_rows_resting_on_an_unrecorded_log_are_labelled(self):
        old = log(CLOCK, features=None)
        code, out, _ = self.summarise(
            "--allow-unrecorded-features", logs={"w0-clock": old}
        )
        self.assertEqual(code, 0)
        self.assertIn(
            "port_millis, cycles (pair cost removed) (extra_features not recorded)", out
        )
        self.assertIn("| instructions/s, spin |", out)
        self.assertIn("| cpu_hz |", out)


if __name__ == "__main__":
    unittest.main()
