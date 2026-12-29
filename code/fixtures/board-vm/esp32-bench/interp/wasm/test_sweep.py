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
import json
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("wasm_sweep", HERE / "sweep.py")
sweep = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sweep)
spec = importlib.util.spec_from_file_location(
    "control_fixtures", HERE.parent / "control_fixtures.py"
)
fixtures = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fixtures)

BOOT = (
    "#BVMBOOT board=uno_r4 mode=wasm3_interp wl={wl} cpu_hz={hz} core={core}"
    "{flash}{extra}\n#SUM 1\n"
)
# What a hosted build sends after its trials.
FACTS = fixtures.sealed(
    "#BVMFACTS board=uno_r4 mode=wasm3_interp wl=x load_cycles=5000\n"
)
FLASH = " flash_hz=unknown flash_mode=unknown"
BUILD = {"engine": "wasm3", "flash_hz": "unknown", "flash_mode": "unknown"}


class FakeRun:
    """Stands in for subprocess.run: records commands, writes outputs."""

    def __init__(
        self, hz=48000000, after="", fail=None, flash=FLASH, core=1, facts=FACTS
    ):
        self.hz, self.after, self.fail, self.commands = hz, after, fail, []
        self.flash, self.core, self.facts = flash, core, facts

    def __call__(self, command, **_):
        self.commands.append(command)
        verb = Path(command[0]).name if command[0].endswith(".sh") else command[1]
        if verb == self.fail:
            return subprocess.CompletedProcess(command, 1, "", f"{verb} broke")
        if verb == "collect":
            boot = BOOT.format(
                wl=command[5],
                hz=self.hz,
                core=self.core,
                flash=self.flash,
                extra="",
            )
            out = Path(command[-1])
            if out.parent.name == "controls":
                text = fixtures.control_collect(
                    "mix255",
                    "uno_r4",
                    "wasm3_interp",
                    int(command[-2]),
                    boot.partition("\n")[0],
                )
            else:
                text = boot
            out.write_text(text + self.facts)
        if verb == "info":
            Path(command[-1]).write_text(
                BOOT.format(
                    wl="x",
                    hz=self.hz,
                    core=self.core,
                    flash=self.flash,
                    extra=self.after,
                )
            )
        return subprocess.CompletedProcess(command, 0, "", "")


GOOD_AFTER = " stack_overflow_bytes=0 bench_stack_bytes=2048 bench_stack_used=900"


class TestSweep(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        self.images, self.run_dir = root / "images", root / "run"
        # Every file any board's flash.sh writes, for every workload.
        files = sorted({f for fs in sweep.FLASHED_FILES.values() for f in fs})
        lines = []
        for wl in ("toggle", "mix", "pulse", "control-mix255"):
            image = self.images / wl / "image"
            image.mkdir(parents=True)
            for f in files:
                data = f"{wl} {f}".encode()
                (image / f).write_bytes(data)
                lines.append(f"{hashlib.sha256(data).hexdigest()}  {wl}/image/{f}")
        listing = ("\n".join(lines) + "\n").encode()
        (self.images / "images.sha256").write_bytes(listing)
        (self.images / "firmware.sha256").write_text(
            hashlib.sha256(listing).hexdigest() + "\n"
        )
        (self.images / "footprint.txt").write_text(
            "engine=wasm3\nopt_flags=runtime:-O3\nidf_version=none\n"
            "flash_hz=unknown\nflash_mode=unknown\ndispatch_region=flash\n"
        )
        (self.run_dir / "raw").mkdir(parents=True)
        (self.run_dir / "after").mkdir()

    def tearDown(self):
        self.tmp.cleanup()

    def cell(self, run, workload="toggle", board="uno_r4", hz=48000000):
        return sweep.run_cell(
            "bvm-bench",
            board,
            "PORT",
            hz,
            5,
            self.images,
            self.run_dir,
            "wasm3_interp",
            workload,
            sweep.expected_images(self.images),
            BUILD,
            run,
        )

    def test_a_good_cell_flashes_collects_and_asks_after(self):
        run = FakeRun(after=GOOD_AFTER)
        self.assertIsNone(self.cell(run))
        verbs = [c[1] if c[1] in ("collect", "info") else "flash" for c in run.commands]
        self.assertEqual(verbs, ["flash", "collect", "info"])
        self.assertTrue(run.commands[0][2].endswith("toggle/image"))

    def test_boards_without_stack_marks_are_not_asked_after(self):
        run = FakeRun(hz=240000000)
        self.assertIsNone(self.cell(run, board="esp32", hz=240000000))
        self.assertEqual([c[1] for c in run.commands[1:]], ["collect"])

    def test_every_flashed_file_is_checked(self):
        # The Pico's flasher loads the ELF, the ESP32's writes four files:
        # a change to any of them stops the cell before the flasher runs.
        cases = [("pico", 125000000, "bvm_bench.elf")] + [
            ("esp32", 240000000, f) for f in sweep.FLASHED_FILES["esp32"]
        ]
        for board, hz, f in cases:
            with self.subTest(board=board, file=f):
                path = self.images / "mix" / "image" / f
                good = path.read_bytes()
                path.write_bytes(b"other")
                run = FakeRun(hz=hz)
                why = self.cell(run, "mix", board, hz)
                self.assertEqual(why[0], "image differs from images.sha256")
                self.assertEqual(run.commands, [])
                path.write_bytes(good)

    def test_a_flashed_file_missing_from_the_list_is_never_flashed(self):
        listing = self.images / "images.sha256"
        kept = [x for x in listing.read_text().splitlines() if "bootloader" not in x]
        listing.write_text("\n".join(kept) + "\n")
        run = FakeRun(hz=240000000)
        why = self.cell(run, board="esp32", hz=240000000)
        self.assertEqual(why[0], "no recorded hash for a flashed file")
        self.assertEqual(run.commands, [])

    def test_another_flash_clock_or_none_fails_the_cell(self):
        for flash, why in (
            (" flash_hz=40000000 flash_mode=unknown", "flash_hz=40000000"),
            (" flash_mode=unknown", "no flash_hz"),
        ):
            with self.subTest(why):
                got = self.cell(FakeRun(after=GOOD_AFTER, flash=flash))
                self.assertIn(why, got[0])

    def test_another_clock_fails_the_cell(self):
        self.assertIn("not 48000000", self.cell(FakeRun(hz=120000000))[0])

    def test_a_stack_that_ran_out_fails_the_cell(self):
        full = " bench_stack_bytes=2048 bench_stack_used="
        over = self.cell(FakeRun(after=full + "100 stack_overflow_bytes=8"))
        self.assertIn("ran 8 bytes past", over[0])
        used = self.cell(FakeRun(after=full + "2048 stack_overflow_bytes=0"))
        self.assertIn("used to its end", used[0])

    def test_missing_or_unreadable_stack_marks_fail_the_cell(self):
        for after in (
            "",  # no fields at all
            " stack_overflow_bytes=0 bench_stack_bytes=2048",  # one missing
            " stack_overflow_bytes=x1 bench_stack_bytes=2048 bench_stack_used=9",
            " stack_overflow_bytes=0 bench_stack_bytes=2048 bench_stack_used=\u0663",
        ):
            with self.subTest(after=after):
                why = self.cell(FakeRun(after=after))
                self.assertIn("no readable", why[0])

    def test_a_boot_line_on_another_core_fails_the_cell(self):
        run = FakeRun(hz=240000000, core=0)
        why = self.cell(run, board="esp32", hz=240000000)
        self.assertIn("core=0, not 1", why[0])

    def test_no_intact_load_cycles_fails_the_cell(self):
        for facts in ("", FACTS.replace("5000", "5001")):
            with self.subTest(facts=facts):
                run = FakeRun(after=GOOD_AFTER, facts=facts)
                self.assertIn("load_cycles", self.cell(run)[0])

    def test_a_run_records_its_refused_control(self):
        code, meta = self.run_main(FakeRun(after=GOOD_AFTER))
        self.assertEqual((code, meta["status"]), (0, "complete"), meta.get("failures"))
        record = meta["controls"]["mix255"]
        self.assertEqual((record["trials"], record["refused"]), (2, 2))
        self.assertEqual(record["raw"], "controls/wasm3_interp-mix-mix255.txt")

    def test_a_control_that_is_not_refused_stops_the_run(self):
        # A board that runs mix's 256 rounds when flashed with the control.
        good = FakeRun(after=GOOD_AFTER)

        def run(command, **kwargs):
            result = good(command, **kwargs)
            if command[-1].endswith("-mix255.txt"):
                path = Path(command[-1])
                text = fixtures.control_collect(
                    "mix255", "uno_r4", "wasm3_interp", 2, "#BVMBOOT core=1"
                )
                _, ret = fixtures.oracle.expected("mix")
                short = fixtures.oracle.mix(255)[1]
                blocks = text.replace(f"value={short[1]} ", f"value={ret[1]} ")
                path.write_text(
                    BOOT.format(wl="mix", hz=48000000, core=1, flash=FLASH, extra="")
                    + "".join(
                        fixtures.sealed(b[: b.index("#SUM ")])
                        for b in (
                            "#BVMTRACE" + x for x in blocks.split("#BVMTRACE")[1:]
                        )
                    )
                    + FACTS
                )
            return result

        code, meta = self.run_main(run)
        self.assertEqual((code, meta["status"]), (1, "failed"))
        self.assertEqual(meta["failures"], ["control mix255: control not refused"])
        self.assertEqual(meta["controls"], {})
        self.assertEqual([c[1] for c in good.commands[1:]], ["collect", "info"])

    def test_a_failed_command_fails_the_cell(self):
        for verb in ("flash.sh", "collect", "info"):
            with self.subTest(verb=verb):
                why = self.cell(FakeRun(after=GOOD_AFTER, fail=verb))
                self.assertEqual(why[0], f"{verb.removesuffix('.sh')} failed")

    def run_main(self, run):
        host = Path(self.tmp.name) / "bvm-bench"
        host.write_bytes(b"host")
        run_dir = Path(self.tmp.name) / "main-run"
        argv = ["sweep.py", "wasm3", "uno_r4", "PORT", "48000000", "2"]
        argv += [str(self.images), str(run_dir)]
        code = sweep.main(argv, run, {"BVM_BENCH_HOST": str(host)})
        return code, json.loads((run_dir / "meta.json").read_text())

    def test_a_list_that_changed_since_the_build_stops_the_run(self):
        listing = self.images / "images.sha256"
        listing.write_text(listing.read_text() + "\n")
        run = FakeRun(after=GOOD_AFTER)
        code, meta = self.run_main(run)
        self.assertEqual((code, meta["status"]), (1, "failed"))
        self.assertEqual(run.commands, [])

    def test_an_unreadable_list_fails_the_run(self):
        # firmware.sha256 is there (the run starts) but images.sha256 is not.
        (self.images / "images.sha256").unlink()
        run = FakeRun(after=GOOD_AFTER)
        code, meta = self.run_main(run)
        self.assertEqual((code, meta["status"]), (1, "failed"))
        self.assertIn("cannot read or copy images.sha256", meta["failures"][0])
        self.assertEqual(run.commands, [])

    def test_a_stand_in_build_is_never_flashed(self):
        # build_wasm.sh with BVM_BENCH_BUILD set writes this marker.
        (self.images / "firmware.sha256").write_text("test-stand-in-builder\n")
        run = FakeRun(after=GOOD_AFTER)
        code, meta = self.run_main(run)
        self.assertEqual((code, meta["status"]), (1, "failed"))
        self.assertIn("firmware.sha256 is not a SHA-256", meta["failures"][0])
        self.assertEqual(run.commands, [])

    def test_a_harness_error_fails_the_cell_and_finishes_the_run(self):
        # A file that cannot be read is an error in one cell; the run's
        # record still ends "failed", never "running".
        (self.images / "mix" / "image" / "bvm_bench.ino.bin").unlink()
        code, meta = self.run_main(FakeRun(after=GOOD_AFTER))
        self.assertEqual((code, meta["status"]), (1, "failed"))
        self.assertEqual(meta["failures"], ["wasm3_interp mix: harness error"])


if __name__ == "__main__":
    unittest.main()
