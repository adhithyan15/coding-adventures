"""sweep.py against a fake host tool that plays a MicroPython board.

python3 -I interp/micropython/test_sweep.py
"""

from __future__ import annotations

import contextlib
import importlib.util
import io
import json
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


def _load(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


sweep = _load("mpy_sweep", HERE / "sweep.py")
fixtures = _load("control_fixtures", HERE.parent / "control_fixtures.py")

FOOT = (
    "engine=micropython\nopt_flags=interpreter:-O2\nidf_version=5.5.2\n"
    "flash_hz=80000000\nflash_mode=qio\ndispatch_region=flash\n"
    "managed_components=espressif__mdns:" + "ab" * 32 + "\n"
)


class Sweep(unittest.TestCase):
    def sweep(self, root: Path, core=1, refuse=("mix255", "plus32")):
        """Run the sweep. `refuse` names the controls the board refuses; to
        any other it answers as if it ran a passing workload."""
        image = root / "image"
        image.mkdir()
        (image / "footprint.txt").write_text(FOOT)
        (image / "firmware.sha256").write_text("ab" * 32 + "  firmware.bin\n")
        host = root / "bvm-bench"
        host.write_text("fake")
        uploads = []

        def fake(command, **_):
            if command[1] == "mpy-put":
                module = command[4].partition("=")[2]
                uploads.append(Path(module).read_text())
            if command[1] == "collect":
                mode, wl, out = command[4], command[5], Path(command[-1])
                boot = (
                    f"#BVMBOOT board=esp32 mode={mode} wl={wl} cpu_hz=240000000 "
                    f"flash_hz=80000000 flash_mode=qio core={core}"
                )
                if out.parent.name != "controls":
                    out.write_text(boot + "\n")
                else:
                    name = out.stem.rsplit("-", 1)[1]
                    text = fixtures.control_collect(name, "esp32", mode, 3, boot)
                    if name not in refuse:
                        text = text.replace("status=100", "status=0")
                        text = text.replace("status=0 ", "status=1 ")
                    out.write_text(text)
            return subprocess.CompletedProcess(command, 0, "", "")

        run_dir = root / "run"
        argv = ["sweep.py", "esp32", "PORT", "240000000", "3"]
        argv += [str(image), str(run_dir)]
        with contextlib.redirect_stdout(io.StringIO()):
            code = sweep.main(argv, run=fake, environ={"BVM_BENCH_HOST": str(host)})
        return code, json.loads((run_dir / "meta.json").read_text()), uploads

    def test_the_controls_run_first_and_are_recorded(self):
        with tempfile.TemporaryDirectory() as d:
            code, meta, uploads = self.sweep(Path(d))
        self.assertEqual((code, meta["status"]), (0, "complete"), meta["failures"])
        self.assertEqual(sorted(meta["controls"]), ["mix255", "plus32"])
        self.assertEqual(len(uploads), 2 + 9)
        self.assertIn("range(255)", uploads[0])
        self.assertIn("state + 4294967296", uploads[1])

    def test_one_control_not_refused_stops_the_run(self):
        for refused in ("mix255", "plus32"):
            with self.subTest(refused=refused), tempfile.TemporaryDirectory() as d:
                code, meta, uploads = self.sweep(Path(d), refuse=(refused,))
                self.assertEqual((code, meta["status"]), (1, "failed"))
                self.assertEqual(list(meta["controls"]), [refused])
                self.assertEqual(len(uploads), 2)

    def test_the_wrong_core_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            code, meta, _ = self.sweep(Path(d), core=0)
        self.assertEqual(code, 1)
        self.assertIn("core=0, not 1", meta["failures"][0])


if __name__ == "__main__":
    unittest.main()
