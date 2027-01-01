"""BVM_BENCH_EXTRA_FEATURES never changes an image silently.

build.sh records it and refuses it where it does not apply; the board's boot
line carries it; and every comparison refuses images that differ in it.

build.sh is run here with a fake toolchain (a fake bench host, cargo, rustc
and binutils), so its own steps run for real without a board's compilers.

Run: python3 test_extra_features.py
"""

from __future__ import annotations

import contextlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import analyze
import compare
from test_compare_interp import compare_main, compare_runs, sealed, write_runs

HERE = Path(__file__).resolve().parent
FLASH_FIELDS = {"flash_hz": "80000000", "flash_mode": "qio"}
sys.path.insert(0, str(HERE / "interp" / "micropython"))
import sweep


def script(path: Path, body: str) -> Path:
    path.write_text("#!/bin/bash\n" + body)
    path.chmod(0o755)
    return path


def fake_toolchain(root: Path) -> dict[str, str]:
    """An environment in which `build.sh pico live` runs to its footprint."""
    path = root / "path"
    gcc = root / "arduino/packages/arduino/tools/arm-none-eabi-gcc/7-2017q4/bin"
    path.mkdir()
    gcc.mkdir(parents=True)
    host = script(
        path / "bvm-bench",
        'mkdir -p "$2" && : >"$2/bvm_native.h" && printf module >"$2/toggle.bvm"\n',
    )
    script(
        path / "cargo",
        'echo "$@" >"$FAKE_LOG"\n'
        'd="$CARGO_TARGET_DIR/thumbv6m-none-eabi/release"\n'
        'mkdir -p "$d" && echo elf >"$d/bvm-bench-pico"\n',
    )
    script(path / "rustc", "exit 1\n")
    script(
        gcc / "arm-none-eabi-objcopy",
        'head -c 300 /dev/zero >"${@: -1}"\n'
        'if [[ -n ${BVM_BENCH_EMBEDDED_MODULE:-} ]]; then '
        'cat "$BVM_BENCH_EMBEDDED_MODULE" >>"${@: -1}"; fi\n',
    )
    script(
        gcc / "arm-none-eabi-size",
        'if [[ $1 == -B ]]; then printf "h\\n1 2 3 6 6 x\\n"; '
        'else echo ".text 10 268435456"; fi\n',
    )
    script(gcc / "arm-none-eabi-nm", ":\n")
    # What placement.py reads: the live image's interpreter loop, in RAM.
    script(
        gcc / "arm-none-eabi-objdump",
        'printf "20000000 g     F .data\\t00000400 run_code_slice_with_const_pool\\n"\n'
        'if [[ -n ${FAKE_FAST_ADDRESS:-} ]]; then '
        'printf "%s g     F .fast\\t00000400 execute_fast\\n" "$FAKE_FAST_ADDRESS"; fi\n',
    )
    env = dict(os.environ)
    env.update(
        PATH=f"{path}:{env['PATH']}",
        BVM_BENCH_HOST=str(host),
        BVM_UNO_R4_ARDUINO=str(root / "arduino"),
        BVM_BENCH_TARGET_DIR=str(root / "target"),
        FAKE_LOG=str(root / "cargo.log"),
    )
    env.pop("BVM_BENCH_EXTRA_FEATURES", None)
    env.pop("BVM_BENCH_EMBEDDED_MODULE", None)
    env.pop("FAKE_FAST_ADDRESS", None)
    return env


def build(
    env: dict, mode: str, out: Path, features: str | None, board: str = "pico"
):
    if features is not None:
        env = {**env, "BVM_BENCH_EXTRA_FEATURES": features}
    return subprocess.run(
        [str(HERE / "build.sh"), board, mode, "toggle", str(out)],
        env=env,
        capture_output=True,
        text=True,
        timeout=120,
        check=False,
    )


class Build(unittest.TestCase):
    def test_modes_with_no_features_refuse_the_variable(self):
        with tempfile.TemporaryDirectory() as d:
            env = fake_toolchain(Path(d))
            for mode in ("embedded", "native", "handwritten"):
                r = build(env, mode, Path(d) / mode, "small-endpoint")
                self.assertEqual(r.returncode, 2, mode)
                self.assertIn("unset it", r.stderr, mode)
                self.assertFalse((Path(d) / mode).exists(), mode)

    def test_embedded_fast_requires_an_allowed_board_and_fast_loop_in_ram(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            env = fake_toolchain(root)
            uno = build(env, "embedded", root / "uno", "embedded-fast", board="uno_r4")
            self.assertEqual(uno.returncode, 2, uno.stderr)
            self.assertIn("use the guarded embedded-fast deployment", uno.stderr)
            live = build(env, "live", root / "live", "embedded-fast")
            self.assertEqual(live.returncode, 2, live.stderr)

            flash = build(
                {**env, "FAKE_FAST_ADDRESS": "10000400"},
                "embedded",
                root / "flash",
                "embedded-fast",
            )
            self.assertNotEqual(flash.returncode, 0)
            self.assertIn("does not run entirely from ram", flash.stderr)

            out = root / "ram"
            ram = build(
                {**env, "FAKE_FAST_ADDRESS": "20000400"}, "embedded", out, "embedded-fast"
            )
            self.assertEqual(ram.returncode, 0, ram.stderr)
            facts = analyze.footprint(out / "footprint.txt")
            self.assertEqual(facts["extra_features"], "embedded-fast")
            self.assertEqual(facts["fast_dispatch_region"], "ram")
            config = (out / "src/bvm_bench/bench_config.h").read_text()
            self.assertIn("#define BVM_BENCH_EMBEDDED_FAST 1", config)
            self.assertIn("embedded,embedded-fast", (root / "cargo.log").read_text())

    def test_a_value_that_is_not_a_feature_list_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            r = build(fake_toolchain(Path(d)), "live", Path(d) / "out", 'x" y')
        self.assertEqual(r.returncode, 2)
        self.assertIn("feature names", r.stderr)

    def test_the_footprint_and_boot_config_record_the_features(self):
        for features, recorded in (
            (None, "none"),
            ("", "none"),
            ("small-endpoint", "small-endpoint"),
        ):
            with tempfile.TemporaryDirectory() as d:
                out = Path(d) / "out"
                r = build(fake_toolchain(Path(d)), "live", out, features)
                self.assertEqual(r.returncode, 0, r.stderr)
                self.assertIn(
                    "\ndispatch_region=ram\n", (out / "footprint.txt").read_text()
                )
                self.assertIn(
                    f"\nextra_features={recorded}\n",
                    (out / "footprint.txt").read_text(),
                )
                self.assertEqual(
                    analyze.footprint(out / "footprint.txt")["extra_features"], recorded
                )
                config = (out / "src/bvm_bench/bench_config.h").read_text()
                self.assertIn(
                    f'#define BVM_BENCH_EXTRA_FEATURES_NAME "{recorded}"', config
                )
                cargo = (Path(d) / "cargo.log").read_text()
                self.assertEqual("small-endpoint" in cargo, recorded != "none")


class Comparisons(unittest.TestCase):
    def test_analyze_refuses_a_run_whose_images_differ(self):
        def cell(mode, features):
            boot = {"extra_features": features} if features else {}
            boot.update(FLASH_FIELDS)
            return {
                "mode": mode,
                "workload": "mix",
                "boots": [boot],
                "missing": 0,
                "corrupt": [],
                "mismatch": [],
                "requested": 1,
            }

        cells = [cell("live", "small-endpoint"), cell("native", None)]
        with tempfile.TemporaryDirectory() as d:
            problems = analyze.run_problems(Path(d), cells, {})
            varied = analyze.run_problems(
                Path(d), cells, {}, vary=frozenset({"extra_features"})
            )
            footprints = analyze.run_problems(
                Path(d),
                [],
                {},
                {
                    "live": {"extra_features": "x", **FLASH_FIELDS},
                    "native-mix": dict(FLASH_FIELDS),
                },
            )
        self.assertTrue(any("extra_features" in p for p in problems))
        self.assertFalse(any("extra_features" in p for p in varied))
        self.assertTrue(any("extra_features" in p for p in footprints))

    def test_compare_refuses_runs_whose_images_differ(self):
        with tempfile.TemporaryDirectory() as d:
            runs = []
            for name, features in (("a", "none"), ("b", "small-endpoint")):
                run = Path(d) / name
                run.mkdir()
                summary = {
                    "cells": [],
                    "footprint": {"live": {"extra_features": features, **FLASH_FIELDS}},
                }
                (run / "summary.json").write_text(json.dumps(summary))
                (run / "meta.json").write_text(json.dumps({"commit": "c0"}))
                runs.append(str(run))
            err = io.StringIO()
            with (
                contextlib.redirect_stderr(err),
                contextlib.redirect_stdout(io.StringIO()),
            ):
                self.assertEqual(compare.main(runs), 1)
                self.assertEqual(
                    compare.main([*runs, "--variable", "extra_features"]), 0
                )
        self.assertIn("extra_features", err.getvalue())

    def test_compare_interp_refuses_images_that_differ(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            path = a / "raw" / "live-mix.txt"
            text = path.read_text()
            start = text.index("#BVMBOOT")
            end = text.index("#BVMTRACE")
            line = text[start:end].split("\n")[0] + " extra_features=small-endpoint\n"
            path.write_text(text[:start] + sealed(line) + text[end:])
            _, problems = compare_runs(a, b)
            _, varied = compare_runs(a, b, vary=frozenset({"extra_features"}))
        self.assertTrue(any("extra_features" in p for p in problems), problems)
        self.assertEqual(varied, [])

    def assert_on_every_table(self, text: str, *named: str):
        lines = text.split("\n")
        tables = [
            i
            for i, line in enumerate(lines)
            if line.startswith("|") and not lines[i - 1].startswith("|")
        ]
        self.assertTrue(tables, text)
        for i in tables:
            note = lines[i - 2]
            self.assertTrue(note.startswith("Declared variable extra_features"), note)
            for name in named:
                self.assertIn(name, note)

    def test_compare_says_which_runs_have_which_features(self):
        with tempfile.TemporaryDirectory() as d:
            runs = []
            for name, features in (("plain", "none"), ("small", "small-endpoint")):
                run = Path(d) / name
                run.mkdir()
                summary = {
                    "cells": [],
                    "footprint": {"live": {"extra_features": features, **FLASH_FIELDS}},
                }
                (run / "summary.json").write_text(json.dumps(summary))
                (run / "meta.json").write_text(json.dumps({"commit": "c0"}))
                runs.append(str(run))
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                compare.main([*runs, "--variable", "extra_features"])
        self.assert_on_every_table(
            out.getvalue(), "plain: none", "small: small-endpoint"
        )

    def test_analyze_summary_carries_the_declaration_beside_its_status(self):
        with tempfile.TemporaryDirectory() as d:
            run, _ = write_runs(Path(d))
            (run / "raw" / "footprint-live.txt").write_text(
                "extra_features=small-endpoint\nstatic_ram_bytes=1\n"
                "flash_hz=80000000\nflash_mode=qio\n"
            )
            subprocess.run(
                [
                    sys.executable,
                    str(HERE / "analyze.py"),
                    str(run),
                    "--variable",
                    "extra_features",
                ],
                capture_output=True,
                check=False,
                timeout=60,
            )
            text = (run / "summary.md").read_text()
            data = json.loads((run / "summary.json").read_text())
        status = text.split("## Run status")[1].split("##")[0]
        self.assertIn("footprint live: small-endpoint", status)
        self.assert_on_every_table(
            text, "footprint live: small-endpoint", "native mix: none"
        )
        self.assertIn("small-endpoint", data["declared_variables"])

    def test_compare_interp_table_carries_the_declaration(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            out = Path(d) / "t.md"
            with contextlib.redirect_stdout(io.StringIO()):
                compare_main(
                    [
                        "x",
                        str(a),
                        str(b),
                        "--variable",
                        "extra_features",
                        "--out",
                        str(out),
                    ]
                )
            text = out.read_text()
            data = json.loads(out.with_suffix(".json").read_text())
        self.assert_on_every_table(text, "live mix: none")
        self.assertIn("live mix", data["declared_variables"])

    def test_the_sweep_refuses_a_cell_that_names_features(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "cell.txt"
            path.write_bytes(b"#BVMBOOT board=pico extra_features=small-endpoint\n")
            self.assertIsNotNone(sweep.boot_feature_problem(path))
            path.write_bytes(b"#BVMBOOT board=pico\n")
            self.assertIsNone(sweep.boot_feature_problem(path))


if __name__ == "__main__":
    unittest.main()
