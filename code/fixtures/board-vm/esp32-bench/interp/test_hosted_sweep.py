"""hosted_sweep.py for an engine with two modes, the flasher and host faked.

    python3 -I interp/test_hosted_sweep.py

interp/wasm/test_sweep.py covers the one-mode engines and every check of a
cell; this covers what an engine with a source and a compiled form adds: one
image per form and workload, and the controls run in the first form.
"""

from __future__ import annotations

import contextlib
import hashlib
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


hosted = _load("hosted_sweep", HERE / "hosted_sweep.py")
fixtures = _load("control_fixtures", HERE / "control_fixtures.py")

FACTS = fixtures.sealed("#BVMFACTS load_cycles=9\n")
BOOT = (
    "#BVMBOOT board=esp32 mode={mode} wl={wl} cpu_hz=240000000 core=1 "
    "int_bits=64 flash_hz=80000000 flash_mode=qio"
)


class TwoModes(unittest.TestCase):
    def test_each_form_has_its_own_images_and_the_controls_run_first(self):
        with tempfile.TemporaryDirectory() as d:
            images, run_dir = Path(d) / "images", Path(d) / "run"
            directories = [
                f"{v}-{w}"
                for v in ("source", "luac")
                for w in ("toggle", "mix", "pulse")
            ] + ["control-mix255", "control-nomask"]
            lines = []
            for directory in directories:
                (images / directory / "image").mkdir(parents=True)
                for f in hosted.FLASHED_FILES["esp32"]:
                    data = f"{directory} {f}".encode()
                    (images / directory / "image" / f).write_bytes(data)
                    digest = hashlib.sha256(data).hexdigest()
                    lines.append(f"{digest}  {directory}/image/{f}")
            listing = ("\n".join(lines) + "\n").encode()
            (images / "images.sha256").write_bytes(listing)
            (images / "firmware.sha256").write_text(
                hashlib.sha256(listing).hexdigest() + "\n"
            )
            (images / "footprint.txt").write_text(
                "engine=lua\nopt_flags=x\nidf_version=none\nflash_hz=80000000\n"
                "flash_mode=qio\ndispatch_region=flash\n"
            )
            host = Path(d) / "bvm-bench"
            host.write_bytes(b"host")
            flashed = []

            def fake(command, **_):
                if command[0].endswith("flash.sh"):
                    flashed.append(Path(command[2]).parent.name)
                if command[1:2] == ["collect"]:
                    mode, wl, out = command[4], command[5], Path(command[-1])
                    boot = BOOT.format(mode=mode, wl=wl)
                    if out.parent.name == "controls":
                        name = out.stem.rsplit("-", 1)[1]
                        text = fixtures.control_collect(name, "esp32", mode, 2, boot)
                    else:
                        text = boot + "\n#SUM 1\n"
                    out.write_text(text + FACTS)
                return subprocess.CompletedProcess(command, 0, "", "")

            argv = ["sweep.py", "lua", "esp32", "PORT", "240000000", "2"]
            argv += [str(images), str(run_dir)]
            with contextlib.redirect_stdout(io.StringIO()):
                code = hosted.main(
                    argv, ("lua",), "usage", fake, {"BVM_BENCH_HOST": str(host)}
                )
            meta = json.loads((run_dir / "meta.json").read_text())
            raw = sorted(p.name for p in (run_dir / "raw").iterdir())
        self.assertEqual((code, meta["status"]), (0, "complete"), meta["failures"])
        self.assertEqual(flashed[:2], ["control-mix255", "control-nomask"])
        self.assertEqual(sorted(flashed), sorted(directories))
        self.assertEqual(len(raw), 6)
        self.assertIn("lua_luac-mix.txt", raw)
        self.assertEqual(sorted(meta["controls"]), ["mix255", "nomask"])


if __name__ == "__main__":
    unittest.main()
