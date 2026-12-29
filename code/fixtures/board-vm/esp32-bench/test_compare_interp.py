"""Tests for compare_interp.py, on synthetic, correctly sealed traces.

Each test writes a BVM20 run and a BVM21 run as the board would send them
(chunks sealed with their FNV-1a sums), with the oracle's own effects, then
breaks one thing and checks the comparison refuses it.

Run: python3 test_compare_interp.py
"""

from __future__ import annotations

import json
import tempfile
import unittest
from pathlib import Path

import compare_interp as ci
import oracle

fnv1a = ci.analyze.fnv1a


def sealed(text: str) -> str:
    return f"{text}#SUM {fnv1a(text.encode('latin-1'))}\n"


FLASH = " flash_hz=80000000 flash_mode=qio"
FOOT = "flash_hz=80000000\nflash_mode=qio\nopt_flags=c:-Os\nidf_version=5.5.6\n"


def build_record(engine: str, **changes: str) -> dict:
    """A sweep's meta.json "build" entry."""
    build = {
        "engine": engine,
        "opt_flags": "interpreter:-O2",
        "idf_version": "5.5.2",
        "flash_hz": "80000000",
        "flash_mode": "qio",
    }
    build.update(changes)
    return build


def espruino_boot(mode: str) -> str:
    """What an Espruino board adds to its boot chunk, when all is well."""
    stock = mode.startswith("espruino_") and not mode.startswith("espruino_o2_")
    opt = "Og" if stock else "O2"
    variant = mode.rsplit("_", 1)[1]
    code = "flash" if variant == "flash" else "ram"
    return (
        f" impl=espruino opt={opt} ble=0 wifi=0 code={code} "
        f"tokens={int(variant == 'ram')}"
    )


def collect(
    board: str,
    mode: str,
    wl: str,
    hz: int,
    trials: int,
    gap: int,
    extra: str = "",
    flash: str = FLASH,
) -> str:
    """A collect file whose every trial follows the oracle, `gap` cycles apart."""
    events, (kind, value) = oracle.expected(wl)
    out = [f"#HOSTMETA board={board} mode={mode} wl={wl} trials={trials}\n"]
    out.append(
        sealed(
            f"#BVMBOOT board={board} mode={mode} wl={wl} cpu_hz={hz} trace_max=528"
            f"{flash}{extra}\n"
        )
    )
    for t in range(trials):
        header = (
            f"#BVMTRACE board={board} mode={mode} wl={wl} trial={t} status=0 kind={kind} "
            f"value={value} insns=0 call=1 n={len(events)} overflow=0\n"
        )
        lines = [header]
        clock = 1000
        for k, pin, arg in events:
            lines.append(f"{k} {pin} {arg} {clock} {clock + 10}\n")
            clock += 10 + gap
        out.append(sealed("".join(lines)))
    return "".join(out)


def write_runs(root: Path, hz20=240_000_000, hz21=240_000_000, board21="esp32"):
    a, b = root / "bvm20", root / "bvm21"
    (a / "raw").mkdir(parents=True)
    (b / "raw").mkdir(parents=True)
    for run in (a, b):
        meta = {"status": "complete", "dirty_files_at_start": 0, "finished": "t"}
        if run == b:
            meta["build"] = build_record("micropython")
        (run / "meta.json").write_text(json.dumps(meta))
    for m in ci.BVM20_MODES:
        for wl in ci.WORKLOADS:
            key = ci.analyze.footprint_key(m, wl)
            (a / "raw" / f"footprint-{key}.txt").write_text(FOOT)
    gaps = {"live": 5000, "embedded": 5000, "native": 60, "handwritten": 60}
    gaps.update({"mpy_bytecode": 1200, "mpy_native": 800, "mpy_viper": 400})
    mpy = ci.common.modes("micropython")
    for wl in ci.WORKLOADS:
        for m in ci.BVM20_MODES:
            (a / "raw" / f"{m}-{wl}.txt").write_text(
                collect("esp32", m, wl, hz20, 3, gaps[m])
            )
        for m in mpy:
            (b / "raw" / f"{m}-{wl}.txt").write_text(
                collect(board21, m, wl, hz21, 3, gaps[m])
            )
    return a, b


def write_espruino_run(
    root: Path, hz=240_000_000, extra=espruino_boot, engine="espruino"
):
    c = root / engine
    (c / "raw").mkdir(parents=True)
    meta = {"status": "complete", "dirty_files_at_start": 0, "finished": "t"}
    meta["interpreter"] = engine
    meta["build"] = build_record(engine)
    (c / "meta.json").write_text(json.dumps(meta))
    for wl in ci.WORKLOADS:
        for m in ci.common.modes(engine):
            (c / "raw" / f"{m}-{wl}.txt").write_text(
                collect("esp32", m, wl, hz, 3, 9000, extra(m))
            )
    return c


class CompareInterp(unittest.TestCase):
    def test_a_complete_pair_of_runs_compares(self):
        with tempfile.TemporaryDirectory() as d:
            rows, problems = ci.compare(*write_runs(Path(d)))
        self.assertEqual(problems, [])
        self.assertEqual(len(rows), 21)
        toggle = {r["mode"]: r for r in rows if r["workload"] == "toggle"}
        self.assertEqual(toggle["native"]["x_native"], 1.0)
        self.assertGreater(
            toggle["mpy_bytecode"]["x_native"], toggle["mpy_viper"]["x_native"]
        )
        self.assertEqual(toggle["mpy_viper"]["gap_cycles"]["median"], 400)

    def test_a_different_clock_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            _, problems = ci.compare(*write_runs(Path(d), hz21=160_000_000))
        self.assertTrue(any("different clocks" in p for p in problems))

    def test_a_different_board_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            _, problems = ci.compare(*write_runs(Path(d), board21="pico"))
        self.assertTrue(any("different boards" in p for p in problems))

    def test_a_missing_cell_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            (b / "raw" / "mpy_viper-mix.txt").unlink()
            _, problems = ci.compare(a, b)
        self.assertIn("mpy_viper mix: no traces (mpy_viper-mix.txt)", problems)

    def test_a_trial_off_the_oracle_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            path = b / "raw" / "mpy_native-toggle.txt"
            # Re-seal a trace whose first write has the wrong level: intact,
            # but not what the workload must do.
            text = path.read_text().replace("\n2 2 1 ", "\n2 2 0 ", 1)
            path.write_text(reseal(text))
            _, problems = ci.compare(a, b)
        self.assertTrue(
            any(p.startswith("mpy_native toggle: 2 of 3") for p in problems), problems
        )

    def test_a_corrupt_trial_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            path = b / "raw" / "mpy_bytecode-pulse.txt"
            # One flipped digit, the sum left as it was: corrupt in transit.
            path.write_text(path.read_text().replace(" 100 ", " 101 ", 1))
            _, problems = ci.compare(a, b)
        self.assertTrue(
            any(p.startswith("mpy_bytecode pulse: 2 of 3") for p in problems), problems
        )

    def test_a_refused_file_is_named_without_its_absolute_path(self):
        # Reports may be published; the operator's run directory (a home
        # path, a user name) must not be in them.
        with tempfile.TemporaryDirectory() as d:
            root = Path(d).resolve()
            a, b = write_runs(root)
            path = b / "raw" / "mpy_viper-pulse.txt"
            path.write_text("no boot chunk here\n")
            _, problems = ci.compare(a, b)
            out = root / "report.md"
            self.assertEqual(ci.main(["x", str(a), str(b), "--out", str(out)]), 1)
            report = out.read_text() + out.with_suffix(".json").read_text()
        self.assertIn(
            "mpy_viper pulse: bvm21/raw/mpy_viper-pulse.txt: no intact #BVMBOOT chunk,"
            " so no clock to time it by",
            problems,
        )
        self.assertIn("mpy_viper-pulse.txt", report)
        self.assertNotIn(str(root), report)

    def test_a_run_without_its_record_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            (b / "meta.json").unlink()
            _, problems = ci.compare(a, b)
        self.assertIn(
            "bvm21: no meta.json, so not known to be complete or clean", problems
        )

    def test_an_unfinished_or_dirty_run_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            (b / "meta.json").write_text(
                json.dumps(
                    {
                        "status": "failed",
                        "dirty_files_at_start": 1,
                        "dirty_at_start": [" M core/bench_core.c"],
                    }
                )
            )
            _, problems = ci.compare(a, b)
        self.assertIn("bvm21: run status is failed", problems)
        self.assertIn(
            "bvm21: made from a tree with uncommitted files:  M core/bench_core.c",
            problems,
        )

    def test_main_exits_non_zero_on_a_problem_and_zero_without(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            self.assertEqual(ci.main(["x", str(a), str(b)]), 0)
            (b / "raw" / "mpy_viper-pulse.txt").unlink()
            self.assertEqual(ci.main(["x", str(a), str(b)]), 1)


class CompareEspruino(unittest.TestCase):
    def test_both_interpreters_beside_bvm20(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            rows, problems = ci.compare(a, b, write_espruino_run(Path(d)))
        self.assertEqual(problems, [])
        self.assertEqual(len(rows), 30)
        toggle = {r["mode"]: r for r in rows if r["workload"] == "toggle"}
        self.assertEqual(toggle["espruino_ram"]["gap_cycles"]["median"], 9000)
        self.assertGreater(toggle["espruino_source"]["x_native"], 1)

    def test_espruino_alone_compares(self):
        with tempfile.TemporaryDirectory() as d:
            a, _ = write_runs(Path(d))
            rows, problems = ci.compare(a, write_espruino_run(Path(d)))
        self.assertEqual(problems, [])
        self.assertEqual(len(rows), 21)

    def test_a_boot_chunk_that_is_not_the_cell_asked_for_is_refused(self):
        changes = [
            (" ble=0", " ble=1", "ble=1, not 0"),
            (" wifi=0", " wifi=1", "wifi=1, not 0"),
            (" impl=espruino ", " impl=espruino-linux ", "impl=espruino-linux"),
            (" code=flash", " code=ram", "code=ram, not flash"),
            (" tokens=1", " tokens=0", "tokens=0, not 1"),
            (" code=ram", "", "code=?, not ram"),
        ]
        for old, new, why in changes:
            with self.subTest(why), tempfile.TemporaryDirectory() as d:
                a, _ = write_runs(Path(d))
                c = write_espruino_run(
                    Path(d),
                    extra=lambda m, o=old, n=new: espruino_boot(m).replace(o, n),
                )
                _, problems = ci.compare(a, c)
                self.assertTrue(any(why in p for p in problems), problems)

    def test_espruino_at_160_mhz_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, _ = write_runs(Path(d))
            _, problems = ci.compare(a, write_espruino_run(Path(d), hz=160_000_000))
        self.assertTrue(any("different clocks" in p for p in problems))

    def test_a_missing_espruino_cell_and_a_second_run_are_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, _ = write_runs(Path(d))
            c = write_espruino_run(Path(d))
            (c / "raw" / "espruino_flash-mix.txt").unlink()
            _, problems = ci.compare(a, c, c)
        self.assertIn(
            "espruino_flash mix: no traces (espruino_flash-mix.txt)", problems
        )
        self.assertIn("espruino: a second run of espruino", problems)


def reseal(text: str) -> str:
    """Recompute every chunk's #SUM after an edit."""
    out, chunk = [], []
    for line in text.splitlines(keepends=True):
        if line.startswith("#HOST"):
            out.append(line)
        elif line.startswith("#SUM "):
            body = "".join(chunk)
            out.append(f"#SUM {fnv1a(body.encode('latin-1'))}\n")
            chunk = []
        else:
            out.append(line)
            chunk.append(line)
    return "".join(out)


if __name__ == "__main__":
    unittest.main()
