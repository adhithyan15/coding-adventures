"""BVM21: sweep.py's checks, with the flasher and the host tool faked.

    python3 -I test_sweep.py

No board and no host tool: `run` is replaced by a fake that records each
command and writes the files a real collect or info would. Checks that a
cell flashes only the image build_wasm.sh hashed, and fails (never passes)
when the image changed after the build, the board reports another clock,
the after-run facts show a stack that ran out, or a command fails.
"""

from __future__ import annotations

import hashlib
import importlib.util
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("wasm_sweep", HERE / "sweep.py")
sweep = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sweep)

BOOT = "#BVMBOOT board=uno_r4 mode=wasm3_interp wl={wl} cpu_hz={hz}{extra}\n#SUM 1\n"


class FakeRun:
    """Stands in for subprocess.run: records commands, writes outputs."""

    def __init__(self, hz=48000000, after="", fail=None):
        self.hz, self.after, self.fail, self.commands = hz, after, fail, []

    def __call__(self, command, **_):
        self.commands.append(command)
        verb = Path(command[0]).name if command[0].endswith(".sh") else command[1]
        if verb == self.fail:
            return subprocess.CompletedProcess(command, 1, "", f"{verb} broke")
        if verb == "collect":
            Path(command[-1]).write_text(
                BOOT.format(wl=command[5], hz=self.hz, extra="")
            )
        if verb == "info":
            Path(command[-1]).write_text(
                BOOT.format(wl="x", hz=self.hz, extra=self.after)
            )
        return subprocess.CompletedProcess(command, 0, "", "")


class TestSweep(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        self.images, self.run_dir = root / "images", root / "run"
        lines = []
        for wl in ("toggle", "mix", "pulse"):
            image = self.images / wl / "image" / "bvm_bench.ino.bin"
            image.parent.mkdir(parents=True)
            image.write_bytes(wl.encode())
            digest = hashlib.sha256(wl.encode()).hexdigest()
            lines.append(f"{digest}  {wl}/image/bvm_bench.ino.bin")
        (self.images / "images.sha256").write_text("\n".join(lines) + "\n")
        (self.run_dir / "raw").mkdir(parents=True)
        (self.run_dir / "after").mkdir()

    def tearDown(self):
        self.tmp.cleanup()

    def cell(self, run, workload="toggle"):
        return sweep.run_cell(
            "bvm-bench",
            "uno_r4",
            "PORT",
            48000000,
            5,
            self.images,
            self.run_dir,
            "wasm3_interp",
            workload,
            sweep.expected_images(self.images),
            run,
        )

    def test_a_good_cell_flashes_collects_and_asks_after(self):
        run = FakeRun(
            after=" stack_overflow_bytes=0 bench_stack_bytes=2048 bench_stack_used=900"
        )
        self.assertIsNone(self.cell(run))
        verbs = [c[1] if c[1] in ("collect", "info") else "flash" for c in run.commands]
        self.assertEqual(verbs, ["flash", "collect", "info"])
        self.assertTrue(run.commands[0][2].endswith("toggle/image"))

    def test_boards_without_stack_marks_are_not_asked_after(self):
        run = FakeRun(hz=240000000)
        got = sweep.run_cell(
            "bvm-bench",
            "esp32",
            "PORT",
            240000000,
            5,
            self.images,
            self.run_dir,
            "wasm3_interp",
            "toggle",
            sweep.expected_images(self.images),
            run,
        )
        self.assertIsNone(got)
        self.assertEqual([c[1] for c in run.commands[1:]], ["collect"])

    def test_an_image_changed_after_the_build_is_never_flashed(self):
        (self.images / "mix" / "image" / "bvm_bench.ino.bin").write_bytes(b"other")
        run = FakeRun()
        self.assertEqual(self.cell(run, "mix")[0], "image differs from images.sha256")
        self.assertEqual(run.commands, [])

    def test_another_clock_fails_the_cell(self):
        self.assertIn("not 48000000", self.cell(FakeRun(hz=120000000))[0])

    def test_a_stack_that_ran_out_fails_the_cell(self):
        over = self.cell(FakeRun(after=" stack_overflow_bytes=8"))
        self.assertIn("ran 8 bytes past", over[0])
        full = self.cell(FakeRun(after=" bench_stack_bytes=2048 bench_stack_used=2048"))
        self.assertIn("used to its end", full[0])

    def test_a_failed_command_fails_the_cell(self):
        for verb in ("flash.sh", "collect", "info"):
            with self.subTest(verb=verb):
                self.assertEqual(
                    self.cell(FakeRun(fail=verb))[0],
                    f"{verb.removesuffix('.sh')} failed",
                )


if __name__ == "__main__":
    unittest.main()
