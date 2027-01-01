#!/usr/bin/env python3
"""The measurement rules of GitHub issue #24200, each with its negative control.

* Cycles per loop iteration: the effect region over the loop's iterations.
  The iteration count comes from the oracle, and a wrong count gives a wrong
  figure that these tests see.
* Flash clock and read mode: every image says them, images that differ are
  refused unless that is the declared variable (which then labels every
  table), an image that says nothing is refused whatever was declared, and
  "unknown" is compared with "unknown" only on request.
* The build-flags row: read from what was compiled, never assumed.

Run: python3 test_measurement.py
"""

from __future__ import annotations

import contextlib
import io
import json
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import analyze
import compare
import compare_interp
import oracle
import w0_summary
from test_compare_interp import (
    build_record,
    collect,
    compare_main,
    compare_runs,
    reseal,
    write_espruino_run,
    write_runs,
)

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE / "interp"))
import opt_flags
import sweep_common as common

FAST = {"flash_hz": "80000000", "flash_mode": "qio"}
SLOW = {"flash_hz": "40000000", "flash_mode": "dio"}
UNKNOWN = {"flash_hz": "unknown", "flash_mode": "unknown"}


def cell_of(wl: str, gap: int, **kwargs) -> dict:
    """analyse_cell on a synthetic trace: every effect 10 cycles, every gap
    `gap` cycles, three trials."""
    with tempfile.TemporaryDirectory() as d:
        path = Path(d) / f"native-{wl}.txt"
        path.write_text(collect("esp32", "native", wl, 240_000_000, 3, gap))
        return analyze.analyse_cell(path, "native", wl, **kwargs)


class PerIteration(unittest.TestCase):
    def test_the_figure_is_the_region_over_the_iterations(self):
        for wl, iterations in (("mix", 256), ("toggle", 500), ("pulse", 5)):
            with self.subTest(wl):
                events = len(oracle.expected(wl)[0])
                region = events * 10 + (events - 1) * 30
                cell = cell_of(wl, 30)
                self.assertEqual(cell["iterations"], iterations)
                self.assertEqual(
                    cell["cycles_per_iteration"]["median"], region / iterations
                )
                self.assertEqual(
                    cell["cycles_per_iteration_net"]["median"],
                    (region - events * 10) / iterations,
                )

    def test_a_mutated_iteration_count_gives_a_wrong_figure(self):
        right = cell_of("mix", 30)["cycles_per_iteration"]["median"]
        for wrong in (255, 257, 512):
            with self.subTest(wrong):
                got = cell_of("mix", 30, iterations=wrong)
                self.assertNotEqual(got["cycles_per_iteration"]["median"], right)

    def test_the_iteration_counts_are_the_loops_the_trace_shows(self):
        # Against the oracle's own effects, so a count edited alone fails.
        count = lambda wl, kind: sum(e[0] == kind for e in oracle.expected(wl)[0])
        self.assertEqual(oracle.iterations("mix"), count("mix", oracle.READ))
        self.assertEqual(oracle.iterations("toggle"), count("toggle", oracle.WRITE))
        self.assertEqual(oracle.iterations("pulse"), count("pulse", oracle.SLEEP) // 2)
        self.assertEqual(oracle.iterations("edit3"), count("edit3", oracle.WRITE))

    def test_the_iteration_counts_are_the_bytecodes(self):
        # And against the constants the modules are assembled from.
        source = (HERE / "host" / "src" / "workloads.rs").read_text()
        for name, workload in (
            ("MIX_ITERATIONS", "mix"),
            ("TOGGLE_WRITES", "toggle"),
            ("PULSES", "pulse"),
        ):
            value = re.search(rf"const {name}: \w+ = (\d+);", source)
            self.assertEqual(int(value[1]), oracle.iterations(workload), name)

    def test_mixs_median_gap_is_not_its_cost(self):
        # Two groups of gaps: the pooled median lands on one of them, while
        # the per-iteration figure carries both.
        events = oracle.expected("mix")[0]
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "native-mix.txt"
            text = collect("esp32", "native", "mix", 240_000_000, 1, 100)
            lines, clock, out = text.split("\n"), 1000, []
            for line in lines:
                parts = line.split()
                if len(parts) == 5 and parts[0].isdigit():
                    out.append(" ".join([*parts[:3], str(clock), str(clock + 10)]))
                    clock += 10 + (1000 if parts[0] == str(oracle.READ) else 100)
                else:
                    out.append(line)
            path.write_text(reseal("\n".join(out)))
            cell = analyze.analyse_cell(path, "native", "mix")
        self.assertEqual(cell["match"], 1)
        region = 10 * len(events) + 256 * 1000 + (len(events) - 1 - 256) * 100
        self.assertEqual(cell["cycles_per_iteration"]["median"], region / 256)
        self.assertLess(
            cell["median_gap_cycles"]["median"], cell["cycles_per_iteration"]["median"]
        )


class FlashRules(unittest.TestCase):
    def problems(self, a: dict, b: dict, vary=(), allow=False) -> list[str]:
        return analyze.image_problems([("a", a), ("b", b)], frozenset(vary), allow)

    def test_equal_clocks_compare(self):
        self.assertEqual(self.problems(FAST, FAST), [])

    def test_a_mismatched_clock_is_refused(self):
        problems = self.problems(FAST, {**FAST, "flash_hz": "40000000"})
        self.assertTrue(any("differ in flash_hz" in p for p in problems), problems)
        problems = self.problems(FAST, {**FAST, "flash_mode": "dio"})
        self.assertTrue(any("differ in flash_mode" in p for p in problems), problems)

    def test_a_mismatched_read_mode_is_refused_until_declared(self):
        for mode in ("qout", "dio", "dout", "fastrd", "slowrd"):
            with self.subTest(mode):
                other = {**FAST, "flash_mode": mode}
                problems = self.problems(FAST, other)
                self.assertTrue(
                    any("differ in flash_mode" in p for p in problems), problems
                )
                # Declaring the clock does not excuse the mode.
                self.assertTrue(self.problems(FAST, other, ("flash_hz",)))
                self.assertEqual(self.problems(FAST, other, ("flash_mode",)), [])
        note = analyze.variable_note(
            [("a", FAST), ("b", SLOW)], frozenset({"flash_mode"}), False
        )
        self.assertIn("flash_mode", note)
        self.assertIn("dio", note)

    def test_a_missing_read_mode_is_refused(self):
        hz_only = {"flash_hz": "80000000"}
        for vary in ((), ("flash_mode",)):
            problems = self.problems(FAST, hz_only, vary, True)
            self.assertIn(
                "no flash_mode recorded (b)", " ".join(problems), (vary, problems)
            )
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            set_flash(b, " flash_mode=qio", "", "mpy_viper-mix.txt")
            _, problems = compare_runs(a, b)
        self.assertIn(
            "no flash_mode recorded (mpy_viper mix); not comparable", problems
        )

    def test_a_declared_difference_is_allowed_and_only_that_one(self):
        self.assertEqual(self.problems(FAST, SLOW, ("flash_hz", "flash_mode")), [])
        left = self.problems(FAST, SLOW, ("flash_hz",))
        self.assertEqual(
            [p.split(" (")[0] for p in left], ["images differ in flash_mode"]
        )

    def test_a_missing_clock_is_refused_whatever_is_declared(self):
        for vary, allow in (((), False), (("flash_hz", "flash_mode"), True)):
            problems = self.problems(FAST, {}, vary, allow)
            self.assertTrue(any("no flash_hz recorded (b)" in p for p in problems))
            self.assertTrue(any("no flash_mode recorded (b)" in p for p in problems))

    def test_text_that_is_not_a_clock_is_refused(self):
        for bad in ("", "0", "80MHz", "²", "9" * 11):
            with self.subTest(bad):
                problems = self.problems(FAST, {**FAST, "flash_hz": bad}, ("flash_hz",))
                self.assertTrue(any("unreadable flash_hz" in p for p in problems))

    def test_unknown_is_compared_only_on_request(self):
        refused = self.problems(UNKNOWN, UNKNOWN)
        self.assertTrue(any("--allow-unknown-flash-hz" in p for p in refused))
        self.assertEqual(self.problems(UNKNOWN, UNKNOWN, allow=True), [])
        # Allowing unknown does not make it equal to a known clock.
        mixed = self.problems(UNKNOWN, FAST, allow=True)
        self.assertTrue(any("differ in flash_hz" in p for p in mixed), mixed)

    def test_a_readback_that_is_not_what_was_built_is_refused(self):
        cells = [{"mode": "live", "workload": "mix", "boots": [SLOW]}]
        problems = analyze.flash_readback_problems(cells, {"live": FAST})
        self.assertIn(
            "live mix: the image was built with flash_hz=80000000 but the board "
            "reads 40000000",
            problems,
        )
        self.assertEqual(analyze.flash_readback_problems(cells, {"live": SLOW}), [])

    def test_not_applicable_equals_only_itself_and_needs_no_flag(self):
        none = {"flash_hz": "n/a", "flash_mode": "n/a"}
        self.assertEqual(self.problems(none, none), [])
        for other in (FAST, UNKNOWN):
            problems = self.problems(none, other, allow=True)
            self.assertTrue(any("differ in flash_hz" in p for p in problems))
            self.assertTrue(any("differ in flash_mode" in p for p in problems))

    def test_a_cell_without_a_footprint_is_refused(self):
        cells = [{"mode": "native", "workload": "mix", "boots": [FAST]}]
        self.assertEqual(
            analyze.flash_readback_problems(cells, {"native-toggle": FAST}),
            ["native mix: no footprint (native-mix); not comparable"],
        )
        self.assertEqual(
            analyze.flash_readback_problems(cells, {"native-mix": FAST}), []
        )

    def test_pico_images_must_name_their_boot_stage_and_agree_on_the_ssi(self):
        one = {**FAST, "flash_boot2": "w25q080", "flash_boot2_sha256": "a" * 64}
        other = {**one, "flash_boot2_sha256": "b" * 64}
        ssi = {
            "ssi_baudr": "2",
            "ssi_ctrlr0": "6225920",
            "ssi_spi_ctrlr0": "536871448",
            "xip_ctrl": "1",
        }
        boot = {**FAST, **ssi, "cpu_hz": "125000000", "board": "pico"}

        def of(*records, vary=(), board="pico"):
            images = [(f"r{i}", r) for i, r in enumerate(records)]
            return analyze.image_problems(images, frozenset(vary), False, board=board)

        self.assertEqual(of(one, one, boot), [])
        self.assertEqual(tuple(ssi), analyze.XIP_REGISTERS)
        # With no boot record there are no registers to agree: refused.
        for images in ((), (one, one)):
            self.assertIn("no boot record with the Pico's XIP", " ".join(of(*images)))
        # The stage's hash is recorded, not compared (BVM21a); the four
        # registers it leaves behind, and the cache's, are.
        self.assertEqual(of(one, other, boot), [])
        for field in ssi:
            with self.subTest(field):
                self.assertIn(
                    f"differ in {field}", " ".join(of(boot, {**boot, field: "4"}))
                )
                without = {k: v for k, v in boot.items() if k != field}
                self.assertIn(
                    f"no {field} on the boot line (r1)", " ".join(of(boot, without))
                )
                self.assertIn(
                    f"unreadable {field}", " ".join(of({**boot, field: "0x4"}))
                )
        # Missing is refused on a Pico, declared or not, and wherever a stage
        # is named without its hash; a boot line never has one.
        self.assertIn("no flash_boot2_sha256 recorded (r1)", " ".join(of(one, FAST)))
        named = {**FAST, "flash_boot2": "w25q080"}
        self.assertIn("no flash_boot2_sha256", " ".join(of(named, board=None)))
        self.assertIn(
            "unreadable flash_boot2_sha256",
            " ".join(of({**one, "flash_boot2_sha256": "A" * 64})),
        )
        self.assertEqual(of(FAST, FAST, board=None), [])

    def test_the_flags_are_parsed_or_refused(self):
        self.assertEqual(
            analyze.take_flags(
                ["x", "--variable", "flash_hz", "--allow-unknown-flash-hz", "y"]
            ),
            (["x", "y"], frozenset({"flash_hz"}), True),
        )
        for bad in (["--variable"], ["--variable", "cpu_hz"]):
            with self.assertRaises(ValueError):
                analyze.take_flags(bad)


def set_flash(run: Path, old: str, new: str, files: str = "*.txt") -> None:
    """Rewrite one run's flash fields, keeping every chunk's sum right."""
    for path in (run / "raw").glob(files):
        if path.name.startswith("footprint-"):
            path.write_text(path.read_text().replace(old, new))
        else:
            path.write_text(reseal(path.read_text().replace(old, new)))


class Interpreters(unittest.TestCase):
    def test_a_contender_at_40_mhz_is_refused_then_labelled(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            set_flash(b, "flash_hz=80000000", "flash_hz=40000000")
            meta = json.loads((b / "meta.json").read_text())
            meta["build"] = build_record("micropython", flash_hz="40000000")
            (b / "meta.json").write_text(json.dumps(meta))
            _, problems = compare_runs(a, b)
            out = Path(d) / "t.md"
            with contextlib.redirect_stdout(io.StringIO()):
                code = compare_main(
                    ["x", str(a), str(b), "--variable", "flash_hz", "--out", str(out)]
                )
            text = out.read_text()
        self.assertTrue(any("differ in flash_hz" in p for p in problems), problems)
        self.assertEqual(code, 0, text)
        lines = text.split("\n")
        for i, line in enumerate(lines):
            if line.startswith("|") and not lines[i - 1].startswith("|"):
                self.assertTrue(lines[i - 2].startswith("Declared variable flash_hz"))
        self.assertIn("40000000", text)

    def test_a_declared_clock_still_holds_each_board_to_its_own_build(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            # The boards read 40 MHz; the run's record says it built 80.
            set_flash(b, "flash_hz=80000000", "flash_hz=40000000")
            _, problems = compare_runs(a, b, vary=frozenset({"flash_hz"}))
        self.assertIn(
            "mpy_viper mix: the image was built with flash_hz=80000000 but the "
            "board reads 40000000",
            problems,
        )

    def test_ratios_are_net_of_the_hooks_with_gross_beside(self):
        with tempfile.TemporaryDirectory() as d:
            rows, problems = compare_runs(*write_runs(Path(d)))
        self.assertEqual(problems, [])
        by = {(r["workload"], r["mode"]): r for r in rows}
        mine, base = by[("mix", "mpy_viper")], by[("mix", "native")]
        for ratio, key in (
            ("x_native_net", "cycles_per_iteration_net"),
            ("x_native", "cycles_per_iteration"),
        ):
            self.assertEqual(mine[ratio], mine[key]["median"] / base[key]["median"])
        # The same hook cost on both sides: gross is nearer 1 than net.
        self.assertNotEqual(mine["x_native"], 1)
        self.assertLess(abs(mine["x_native"] - 1), abs(mine["x_native_net"] - 1))
        head = compare_interp.table(rows).split("\n")[0]
        self.assertIn("× ejected, net", head)
        self.assertIn("× ejected, gross", head)

    def test_a_boot_line_without_a_flash_clock_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            set_flash(b, " flash_hz=80000000", "", "mpy_viper-mix.txt")
            _, problems = compare_runs(
                a, b, vary=frozenset({"flash_hz"}), allow_unknown=True
            )
        self.assertIn("no flash_hz recorded (mpy_viper mix); not comparable", problems)

    def test_a_run_without_a_build_record_or_footprint_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            meta = json.loads((b / "meta.json").read_text())
            del meta["build"]
            (b / "meta.json").write_text(json.dumps(meta))
            (a / "raw" / "footprint-live.txt").unlink()
            _, problems = compare_runs(a, b)
        self.assertIn("bvm21: no build record (flags, IDF, flash clock)", problems)
        self.assertIn("bvm20: no footprint for live", problems)

    def test_stock_and_o2_espruino_are_two_rows_with_their_flags(self):
        with tempfile.TemporaryDirectory() as d:
            a, _ = write_runs(Path(d))
            stock = write_espruino_run(Path(d))
            fast = write_espruino_run(Path(d), engine="espruino_o2")
            rows, problems = compare_runs(a, stock, fast)
            table = compare_interp.build_table(compare_interp.builds(a, stock, fast))
        self.assertEqual(problems, [])
        modes = {r["mode"] for r in rows}
        self.assertLessEqual({"espruino_ram", "espruino_o2_ram"}, modes)
        self.assertIn("| espruino | interpreter:-O2 |", table)
        self.assertIn("| espruino_o2 | interpreter:-O2 |", table)
        self.assertIn("| bvm20 live | c:-Os | 5.5.6 | 80000000 | qio |", table)

    def test_the_table_leads_with_cycles_per_iteration(self):
        with tempfile.TemporaryDirectory() as d:
            rows, _ = compare_runs(*write_runs(Path(d)))
        text = compare_interp.table(rows)
        self.assertLess(text.index("Cycles per iteration"), text.index("Gap, cycles"))


class AcrossBoards(unittest.TestCase):
    def run_dir(self, root: Path, name: str, board: str, flash: dict) -> str:
        run = root / name
        run.mkdir()
        (run / "meta.json").write_text(json.dumps({"board": board, "commit": "c0"}))
        boot = {**flash, "cpu_hz": "240000000", "board": board}
        if board == "pico":
            boot.update(dict.fromkeys(analyze.XIP_REGISTERS, "1"))
        cell = {"mode": "live", "workload": "mix", "boot": boot, "boots": [boot]}
        cell.update(trials=1, match=1, effect_region_us=None, call_us=None)
        cell.update(requested=1, corrupt=[])
        summary = {"cells": [cell], "footprint": {"live": flash}}
        (run / "summary.json").write_text(json.dumps(summary))
        return str(run)

    def compare(self, argv) -> tuple[int, str]:
        err, out = io.StringIO(), io.StringIO()
        with contextlib.redirect_stderr(err), contextlib.redirect_stdout(out):
            code = compare.main(argv)
        return code, err.getvalue() + out.getvalue()

    def test_boards_differ_but_one_board_must_not(self):
        with tempfile.TemporaryDirectory() as d:
            esp = self.run_dir(Path(d), "a", "esp32", FAST)
            pico = self.run_dir(
                Path(d),
                "b",
                "pico",
                {
                    "flash_hz": "62500000",
                    "flash_mode": "quad",
                    "flash_boot2_sha256": "a" * 64,
                },
            )
            slow = self.run_dir(Path(d), "c", "esp32", SLOW)
            self.assertEqual(self.compare([esp, pico])[0], 0)
            code, text = self.compare([esp, slow])
            self.assertEqual(code, 1)
            self.assertIn("differ in flash_hz", text)
            uno = self.run_dir(Path(d), "u", "uno_r4", UNKNOWN)
            self.assertEqual(self.compare([uno])[0], 1)
            code, text = self.compare([uno, "--allow-unknown-flash-hz"])
            self.assertEqual(code, 0)
            self.assertIn("Unknown flash clocks accepted", text)

    def test_a_run_with_cells_and_no_footprint_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            run = Path(d) / "a"
            run.mkdir()
            meta = {"board": "esp32", "commit": "c0"}
            (run / "meta.json").write_text(json.dumps(meta))
            boot = {**FAST, "cpu_hz": "240000000", "board": "esp32"}
            cell = {"mode": "native", "workload": "mix", "boot": boot, "boots": [boot]}
            summary = {"cells": [cell], "footprint": {}}
            (run / "summary.json").write_text(json.dumps(summary))
            code, text = self.compare([str(run)])
        self.assertEqual(code, 1)
        self.assertIn("a: native mix: no footprint (native-mix)", text)


class BoardText(unittest.TestCase):
    """A board's text reaches a terminal only escaped: ESC (OSC 52 writes the
    clipboard), U+009B (the one-byte CSI) and DEL."""

    BAD = "\x1b]52;c;aGk=\x07\x9b2J\x7f"
    LINE = (
        b"#BVMBOOT cpu_hz=1 flash_hz=80000000"
        + BAD.encode("latin-1")
        + (b" flash_mode=qio k" + BAD.encode("latin-1") + b"=1")
    )

    def assert_safe(self, text):
        self.assertTrue(all(c.isprintable() or c == "\n" for c in text), repr(text))
        for escape in ("\\x1b", "\\x9b", "\\x7f"):
            self.assertIn(escape, text)

    def test_the_boot_fields_are_escaped_and_still_refused(self):
        boot = analyze.fields(self.LINE.decode("latin-1"))
        self.assert_safe(" ".join([*boot, *boot.values()]))
        self.assertNotEqual(boot["flash_hz"], "80000000")
        refusal = analyze.value_mismatch(
            "flash_hz", [("a", boot["flash_hz"]), ("b", "80000000")]
        )
        self.assert_safe(refusal)
        problems = analyze.readback_problems("cell", FAST, [boot])
        self.assert_safe("\n".join(problems))

    def test_a_sweep_escapes_what_it_reads_and_what_it_prints(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "cell.txt"
            path.write_bytes(self.LINE + b"\n")
            boot = common.boot_fields(path)
            self.assert_safe(" ".join([*boot, *boot.values()]))
            self.assert_safe(common.boot_flash_problem(path, FAST))
            meta = {"interpreter": "wasm3", "board": "esp32"}
            out = io.StringIO()
            with contextlib.redirect_stdout(out):
                # A host tool's error text, quoting the board.
                common.run_cells(Path(d), meta, lambda *_: ("upload failed", self.BAD))
            self.assert_safe(out.getvalue())

    def test_a_summary_and_a_w0_log_are_escaped(self):
        cell = compare.escaped({"boots": [{self.BAD: self.BAD}]})
        ((key, value),) = cell["boots"][0].items()
        self.assert_safe(key)
        self.assert_safe(value)
        logs = w0_summary.Logs(Path("."), "esp32")
        # A log is read as UTF-8, so U+009B arrives as its two bytes.
        data = b"#HOSTW0 upload_over " + self.BAD.encode("utf-8")
        data += b"\n" + self.BAD.encode("latin-1") + b"\n#HOSTW0 done\n"
        self.assert_safe(logs.verify("live", data))
        self.assert_safe("\n".join(logs.rejected))


class BuildFacts(unittest.TestCase):
    def test_a_sweep_reads_a_complete_footprint_or_nothing(self):
        with tempfile.TemporaryDirectory() as d:
            foot = Path(d) / "footprint.txt"
            full = "".join(f"{k}=x\n" for k in common.BUILD_KEYS)
            foot.write_text(full)
            self.assertEqual(
                sorted(common.read_build(Path(d))), sorted(common.BUILD_KEYS)
            )
            for key in common.BUILD_KEYS:
                foot.write_text(full.replace(f"{key}=x\n", ""))
                with self.assertRaisesRegex(ValueError, key):
                    common.read_build(Path(d))

    def test_a_cell_must_read_back_the_clock_it_was_built_with(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "cell.txt"
            good = b"#BVMBOOT board=esp32 flash_hz=80000000 flash_mode=qio\n"
            path.write_bytes(good)
            self.assertIsNone(common.boot_flash_problem(path, FAST))
            for text in (
                b"",
                b"#BVMBOOT board=esp32\n",
                good.replace(b"80000000", b"40000000"),
                good + good.replace(b"qio", b"dio"),
            ):
                path.write_bytes(text)
                self.assertIsNotNone(common.boot_flash_problem(path, FAST), text)

    def test_the_last_optimisation_flag_is_the_one_reported(self):
        db = [{"file": "/x/src/a.c", "command": "gcc -Os -Og -c a.c"}]
        self.assertEqual(opt_flags.level(db, "src/a.c"), "-Og")
        for broken in (
            [],
            [{"file": "/x/src/a.c", "command": "gcc -c a.c"}],
            db + [{"file": "/y/src/a.c", "command": "gcc -O2 -c a.c"}],
        ):
            with self.assertRaises(ValueError):
                opt_flags.level(broken, "src/a.c")

    def test_the_pico_image_boots_with_the_quad_stage(self):
        # 03h at clk_sys / 2 is beyond the flash chip's limit.
        source = (HERE / "boards" / "pico" / "src" / "main.rs").read_text()
        chosen = re.findall(r"= rp2040_boot2::BOOT_LOADER_(\w+);", source)
        self.assertEqual(chosen, ["W25Q080"])

    def test_record_env_and_the_builders_parse(self):
        for script in (
            "build.sh",
            "record_env.sh",
            "interp/espruino/build_espruino.sh",
            "interp/micropython/build_mpy.sh",
            "interp/wasm/build_wasm.sh",
        ):
            subprocess.run(["bash", "-n", str(HERE / script)], check=True)


if __name__ == "__main__":
    unittest.main()
