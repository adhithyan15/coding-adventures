"""Host test of the BVM21 Espruino workloads and sweep.

Each workload exists twice (plain, and marked "ram") and must do exactly what
the independent oracle (../../oracle.py) says every BVM20 build does. The
board runs them under Espruino; this test runs the same source under Node,
so a wrong edit fails here before it costs a flash and a run. Node has no
Espruino, so the test supplies `require("bvmbench")` as a fake that records
effects. What it cannot check is Espruino itself (its 32-bit integers, its
library, its Storage): test_espruino_linux.py runs the same files under the
real interpreter.

It also tests sweep.py with a fake host tool: that a cell is refused when its
boot chunk does not show what was asked for, and that the run's record says
so.

Run: python3 test_workloads.py    (needs `node` on PATH)
"""

from __future__ import annotations

import contextlib
import importlib.util
import io
import json
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


def _load(name: str, path: Path):
    # Loaded from its file, so no import path is changed for anyone else.
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


oracle = _load("oracle", HERE.parents[1] / "oracle.py")
sweep = _load("espruino_sweep", HERE / "sweep.py")
fixtures = _load("control_fixtures", HERE.parent / "control_fixtures.py")

WORKLOADS = ("toggle", "mix", "pulse")

# Runs one workload function under Node with a fake bvmbench that records
# effects as the bench core numbers them and refuses what the module refuses.
HARNESS = r"""
const [source, entry] = process.argv.slice(1);
const events = [], open = new Map();
const refuse = () => { throw new Error("refused"); };
const bvmbench = {
  gpio_open(pin, mode) {
    if (open.has(pin) || (mode !== 1 && mode !== 2)) refuse();
    open.set(pin, mode); events.push([1, pin, mode]);
  },
  gpio_write(pin, level) {
    if (open.get(pin) !== 1) refuse();
    events.push([2, pin, level ? 1 : 0]);
  },
  gpio_read(pin) {
    if (open.get(pin) !== 2) refuse();
    events.push([3, pin, 1]); return 1;
  },
  gpio_close(pin) {
    if (!open.has(pin)) refuse();
    open.delete(pin); events.push([4, pin, 0]);
  },
  sleep_ms(ms) { events.push([5, 0, ms]); },
};
const need = (name) => {
  if (name !== "bvmbench") throw new Error("the board has no module " + name);
  return bvmbench;
};
const fn = new Function("require", source + "\nreturn " + entry + ";")(need);
const result = fn();
console.log(JSON.stringify({ events, result: result === undefined ? null : result,
                             open: open.size }));
"""


def run_source(source: str, entry: str) -> dict:
    # Only this repository's workload files (and edits of them made here) are
    # run, never input from outside.
    r = subprocess.run(
        ["node", "-e", HARNESS, "--", source, entry],
        capture_output=True,
        text=True,
        check=True,
        timeout=60,
    )
    return json.loads(r.stdout)


def observed(source: str, entry: str):
    """(effects, return) of one variant, in the oracle's terms."""
    out = run_source(source, entry)
    events = [tuple(e) for e in out["events"]]
    ret = (0, 0) if out["result"] is None else (4, out["result"])
    return events, ret


def source_of(workload: str) -> str:
    return (HERE / "workloads" / f"{workload}.js").read_text()


@unittest.skipUnless(shutil.which("node"), "node is not on PATH")
class Workloads(unittest.TestCase):
    def test_both_bodies_match_the_oracle_and_close_every_pin(self):
        for wl in WORKLOADS:
            for entry in ("workload", "workload_ram"):
                with self.subTest(workload=wl, entry=entry):
                    self.assertEqual(
                        observed(source_of(wl), entry), oracle.expected(wl)
                    )
                    self.assertEqual(run_source(source_of(wl), entry)["open"], 0)

    def test_the_ram_body_is_the_plain_body_marked_ram(self):
        for wl in WORKLOADS:
            src = source_of(wl)
            plain = src.split("function workload() {\n")[1].split("\n}\n")[0]
            ram = src.split('function workload_ram() {\n  "ram";\n')[1]
            self.assertEqual(ram.split("\n}\n")[0], plain, wl)

    def test_a_changed_workload_is_caught(self):
        # Negative control: one edited constant must fail the oracle check.
        src = source_of("mix").replace("1664525", "1664526", 1)
        self.assertNotEqual(observed(src, "workload"), oracle.expected("mix"))

    def test_a_workload_cannot_require_what_the_board_lacks(self):
        with self.assertRaises(subprocess.CalledProcessError):
            run_source('require("fs");\nfunction w() {}', "w")


class BootCode(unittest.TestCase):
    def test_each_variant_loads_and_serves_what_it_names(self):
        read = 'require("Storage").read("mix.js")'
        cases = {
            "source": (f"eval(E.toFlatString({read}));", "serve(workload, "),
            "ram": (f"eval(E.toFlatString({read}));", "serve(workload_ram, "),
            "flash": (f"eval({read});", "serve(workload, "),
        }
        for variant, (load, serve) in cases.items():
            code = sweep.boot_js("mix", variant)
            self.assertIn(load, code)
            self.assertIn(serve, code)
            self.assertIn(f'"mix", "{variant}"', code)
            self.assertNotIn("//", code)


class Sweep(unittest.TestCase):
    """sweep.py against a fake host tool that plays the board."""

    def sweep(
        self,
        root: Path,
        boot_extra,
        setup_fails=False,
        engine="espruino",
        foot=None,
        control_extra=None,
        put_says="espruino-put: took 1 attempt(s), 0 restart(s)\n",
    ):
        image = root / "image"
        image.mkdir()
        (image / "footprint.txt").write_text(FOOT.format(engine) if foot is None else foot)
        (image / "firmware.sha256").write_text("ab" * 32 + "  firmware.bin\n")
        host = root / "bvm-bench"
        host.write_text("fake")
        calls = []
        # What the board says while it runs the controls: by default what it
        # says for the cells, so each test breaks only what it names.
        control_extra = control_extra or boot_extra

        def fake(command, **_):
            calls.append(command[1])
            if command[1] == "espruino-setup" and setup_fails:
                return subprocess.CompletedProcess(command, 1, "", "no board")
            if command[1] == "collect":
                _, _, _, _, mode, wl, _, out = command
                variant = mode.rsplit("_", 1)[1]
                path = Path(out)
                control = path.parent.name == "controls"
                extra = (control_extra if control else boot_extra)(variant)
                boot = (
                    f"#BVMBOOT board=esp32 mode={mode} wl={wl} "
                    f"cpu_hz=240000000{extra}"
                )
                if control:
                    name = path.stem.rsplit("-", 1)[1]
                    path.write_text(
                        fixtures.control_collect(name, "esp32", mode, 3, boot)
                    )
                else:
                    path.write_text(boot + "\n")
            said = put_says if command[1] == "espruino-put" else ""
            return subprocess.CompletedProcess(command, 0, "", said)

        argv = ["sweep.py", "PORT", "240000000", "3", str(image), str(root / "run")]
        with contextlib.redirect_stdout(io.StringIO()):
            code = sweep.main(argv, run=fake, environ={"BVM_BENCH_HOST": str(host)})
        path = root / "run" / "meta.json"
        meta = json.loads(path.read_text()) if path.exists() else None
        return code, meta, calls

    def test_a_clean_sweep_runs_setup_once_and_nine_cells(self):
        with tempfile.TemporaryDirectory() as d:
            code, meta, calls = self.sweep(Path(d), good_boot)
        self.assertEqual(
            (code, meta["status"], meta["interpreter"]), (0, "complete", "espruino")
        )
        self.assertEqual(meta["failures"], [])
        # The two controls, then the nine cells.
        self.assertEqual(calls, ["espruino-setup"] + ["espruino-put", "collect"] * 11)
        self.assertEqual(sorted(meta["controls"]), ["mix255", "plus32"])
        # Both controls' uploads and the nine cells', by raw file.
        self.assertEqual(len(meta["uploads"]), 11)
        self.assertEqual(
            meta["uploads"]["espruino_ram-mix"], {"attempts": 1, "restarts": 0}
        )
        self.assertNotIn("PORT", json.dumps(meta))

    def test_each_uploads_attempts_and_restarts_are_recorded(self):
        said = "noise\nespruino-put: took 3 attempt(s), 2 restart(s)\n"
        with tempfile.TemporaryDirectory() as d:
            code, meta, _ = self.sweep(Path(d), good_boot, put_says=said)
        self.assertEqual(code, 0)
        self.assertEqual(
            set(map(json.dumps, meta["uploads"].values())),
            {'{"attempts": 3, "restarts": 2}'},
        )

    def test_an_upload_that_does_not_say_what_it_took_fails(self):
        one = "espruino-put: took 1 attempt(s), 0 restart(s)\n"
        for said in (
            "",
            "espruino-put: took 2 attempts\n",
            "espruino-put: took 0 attempt(s), 0 restart(s)\n",
            "espruino-put: took 2 attempt(s), 2 restart(s)\n",
            "espruino-put: took 1 attempt(s), 1 restart(s)\n",
            "espruino-put: took \u0662 attempt(s), 0 restart(s)\n",  # not [0-9]
            one + one,
        ):
            with self.subTest(said), tempfile.TemporaryDirectory() as d:
                code, meta, calls = self.sweep(Path(d), good_boot, put_says=said)
                self.assertEqual((code, meta["status"]), (1, "failed"))
                self.assertEqual(meta["uploads"], {})
                self.assertNotIn("collect", calls)

    def test_the_o2_image_is_its_own_engine(self):
        with tempfile.TemporaryDirectory() as d:
            code, meta, _ = self.sweep(
                Path(d),
                lambda v: good_boot(v).replace("opt=Og", "opt=O2"),
                engine="espruino_o2",
            )
            raw = sorted(p.name for p in (Path(d) / "run" / "raw").iterdir())
        self.assertEqual((code, meta["interpreter"]), (0, "espruino_o2"))
        self.assertIn("espruino_o2_ram-mix.txt", raw)
        self.assertEqual(meta["build"]["opt_flags"], "interpreter:-O2")

    def test_a_stock_board_is_not_the_o2_engine(self):
        with tempfile.TemporaryDirectory() as d:
            code, meta, _ = self.sweep(
                Path(d),
                good_boot,
                engine="espruino_o2",
                control_extra=lambda v: good_boot(v).replace("opt=Og", "opt=O2"),
            )
        self.assertEqual((code, len(meta["failures"])), (1, 9))

    def test_a_control_that_is_not_refused_stops_the_run(self):
        # A board that answers the controls with nothing but its boot line.
        with tempfile.TemporaryDirectory() as d:
            code, meta, calls = self.sweep(
                Path(d),
                good_boot,
                control_extra=lambda v: good_boot(v).replace("wifi=0", "wifi=1"),
            )
        self.assertEqual((code, meta["status"]), (1, "failed"))
        self.assertEqual(
            meta["failures"],
            [
                f"control {n}: boot chunk says wifi=1, not 0"
                for n in ("mix255", "plus32")
            ],
        )
        self.assertEqual(calls, ["espruino-setup"] + ["espruino-put", "collect"] * 2)

    def test_a_board_at_another_flash_clock_fails_every_cell(self):
        with tempfile.TemporaryDirectory() as d:
            code, meta, _ = self.sweep(
                Path(d),
                lambda v: good_boot(v).replace("80000000", "40000000"),
                control_extra=good_boot,
            )
        self.assertEqual((code, len(meta["failures"])), (1, 9))
        self.assertTrue(all("flash_hz=40000000" in f for f in meta["failures"]))

    def test_an_image_that_does_not_say_how_it_was_built_is_not_run(self):
        with tempfile.TemporaryDirectory() as d:
            code, meta, calls = self.sweep(
                Path(d), good_boot, foot="engine=espruino\n"
            )
        self.assertEqual((code, meta, calls), (2, None, []))

    def test_a_radio_left_on_fails_every_cell(self):
        with tempfile.TemporaryDirectory() as d:
            code, meta, _ = self.sweep(
                Path(d),
                lambda v: good_boot(v).replace("wifi=0", "wifi=1"),
                control_extra=good_boot,
            )
        self.assertEqual((code, meta["status"]), (1, "failed"))
        self.assertEqual(len(meta["failures"]), 9)

    def test_code_in_the_wrong_place_fails_that_variant(self):
        with tempfile.TemporaryDirectory() as d:
            code, meta, _ = self.sweep(
                Path(d),
                lambda v: good_boot(v).replace("code=flash", "code=ram"),
                control_extra=good_boot,
            )
        self.assertEqual(code, 1)
        self.assertEqual(len(meta["failures"]), 3)
        self.assertTrue(all("espruino_flash" in f for f in meta["failures"]))

    def test_a_failed_setup_runs_no_cell(self):
        with tempfile.TemporaryDirectory() as d:
            code, meta, calls = self.sweep(Path(d), good_boot, setup_fails=True)
        self.assertEqual((code, meta["status"]), (1, "failed"))
        self.assertEqual(calls, ["espruino-setup"])


def good_boot(variant: str) -> str:
    code = "flash" if variant == "flash" else "ram"
    return (
        " core=0 flash_hz=80000000 flash_mode=qio impl=espruino opt=Og "
        "ble=0 wifi=0 "
        f"code={code} tokens={int(variant == 'ram')}"
    )


FOOT = (
    "engine={}\nopt_flags=interpreter:-O2\nidf_version=4.4.8\n"
    "flash_hz=80000000\nflash_mode=qio\ndispatch_region=flash\n"
)


if __name__ == "__main__":
    unittest.main()
