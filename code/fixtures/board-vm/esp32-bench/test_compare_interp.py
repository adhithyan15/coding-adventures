"""Tests for compare_interp.py, on synthetic, correctly sealed traces.

Each test writes a BVM20 run and a BVM21 run as the board would send them
(chunks sealed with their FNV-1a sums), with the oracle's own effects, then
breaks one thing and checks the comparison refuses it.

Run: python3 test_compare_interp.py
"""

from __future__ import annotations

import copy
import functools
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

import compare_interp as ci
import oracle
import publish_copy

_spec = importlib.util.spec_from_file_location(
    "control_fixtures",
    Path(__file__).resolve().parent / "interp" / "control_fixtures.py",
)
fixtures = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(fixtures)

COMMIT = "0123456789abcdef0123456789abcdef01234567"
# The made-up runs are short, to keep these tests quick: the number a real
# comparison needs is injected, and Trials below checks the real default.
T = 3
compare_runs = functools.partial(ci.compare, trials_required=T)
compare_main = functools.partial(ci.main, trials_required=T)
fnv1a = ci.analyze.fnv1a


def sealed(text: str) -> str:
    return f"{text}#SUM {fnv1a(text.encode('latin-1'))}\n"


FLASH = " flash_hz=80000000 flash_mode=qio"
FOOT = (
    "flash_hz=80000000\nflash_mode=qio\nopt_flags=c:-Os\nidf_version=5.5.6\n"
    "dispatch_region=flash\n"
)


def build_record(engine: str, **changes: str) -> dict:
    """A sweep's meta.json "build" entry."""
    build = {
        "engine": engine,
        "opt_flags": "interpreter:-O2",
        "idf_version": "5.5.2",
        "flash_hz": "80000000",
        "flash_mode": "qio",
        "dispatch_region": "flash",
    }
    if engine == "micropython":
        build["managed_components"] = "espressif__mdns:" + "ab" * 32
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
    core: int = 1,
) -> str:
    """A collect file whose every trial follows the oracle, `gap` cycles apart."""
    events, (kind, value) = oracle.expected(wl)
    out = [f"#HOSTMETA board={board} mode={mode} wl={wl} trials={trials}\n"]
    out.append(
        sealed(
            f"#BVMBOOT board={board} mode={mode} wl={wl} cpu_hz={hz} trace_max=528"
            f" core={core}{flash}{extra}\n"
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
        if mode == "live":  # its result comes from the host's decoded frame
            out.append(
                f"#HOST trial={t} status=0 kind={kind} value={value} host_us=100\n"
            )
    return "".join(out)


def add_controls(run: Path, meta: dict, board: str = "esp32", trials=T) -> None:
    """The controls a sweep leaves, refused, and their record in `meta`."""
    (run / "controls").mkdir(exist_ok=True)
    meta["controls"] = {}
    for name in ci.common.controls.REQUIRED[meta["interpreter"]]:
        raw = f"controls/m-mix-{name}.txt"
        boot = f"#BVMBOOT board={board} core=1"
        (run / raw).write_text(fixtures.control_collect(name, board, "m", trials, boot))
        meta["controls"][name] = {"raw": raw, "sha256": ci.common.sha256(run / raw)}


def write_runs(
    root: Path, hz20=240_000_000, hz21=240_000_000, board21="esp32", trials=T
):
    a, b = root / "bvm20", root / "bvm21"
    (a / "raw").mkdir(parents=True)
    (b / "raw").mkdir(parents=True)
    for run in (a, b):
        meta = {"status": "complete", "dirty_files_at_start": 0, "finished": "t"}
        meta.update(trials=trials, commit=COMMIT)
        if run == b:
            meta["interpreter"] = "micropython"
            meta["board"] = board21
            meta["build"] = build_record("micropython")
            add_controls(run, meta, board21, trials)
        (run / "meta.json").write_text(json.dumps(meta))
    for m in ci.BVM20_MODES:
        for wl in ci.WORKLOADS:
            key = ci.analyze.footprint_key(m, wl)
            (a / "raw" / f"footprint-{key}.txt").write_text(FOOT)
    # What publish_copy.py leaves: the Board VM run compared is a published copy.
    (a / "REDACTIONS.md").write_text("# Redactions\n")
    gaps = {"live": 5000, "embedded": 5000, "native": 60, "handwritten": 60}
    gaps.update({"mpy_bytecode": 1200, "mpy_native": 800, "mpy_viper": 400})
    mpy = ci.common.modes("micropython")
    for wl in ci.WORKLOADS:
        for m in ci.BVM20_MODES:
            (a / "raw" / f"{m}-{wl}.txt").write_text(
                collect("esp32", m, wl, hz20, trials, gaps[m])
            )
        for m in mpy:
            (b / "raw" / f"{m}-{wl}.txt").write_text(
                collect(board21, m, wl, hz21, trials, gaps[m])
            )
    return a, b


def write_espruino_run(
    root: Path, hz=240_000_000, extra=espruino_boot, engine="espruino"
):
    c = root / engine
    (c / "raw").mkdir(parents=True)
    meta = {"status": "complete", "dirty_files_at_start": 0, "finished": "t"}
    meta.update(trials=T, commit=COMMIT)
    meta["interpreter"] = engine
    meta["board"] = "esp32"
    meta["build"] = build_record(engine)
    add_controls(c, meta)
    stems = [f"{m}-{wl}" for wl in ci.WORKLOADS for m in ci.common.modes(engine)]
    stems += [Path(x["raw"]).stem for x in meta["controls"].values()]
    meta["uploads"] = {s: {"attempts": 1, "restarts": 0} for s in stems}
    (c / "meta.json").write_text(json.dumps(meta))
    for wl in ci.WORKLOADS:
        for m in ci.common.modes(engine):
            (c / "raw" / f"{m}-{wl}.txt").write_text(
                collect("esp32", m, wl, hz, T, 9000, extra(m))
            )
    return c


class CompareInterp(unittest.TestCase):
    def test_a_complete_pair_of_runs_compares(self):
        with tempfile.TemporaryDirectory() as d:
            rows, problems = compare_runs(*write_runs(Path(d)))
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
            _, problems = compare_runs(*write_runs(Path(d), hz21=160_000_000))
        self.assertTrue(any("different clocks" in p for p in problems))

    def test_a_different_board_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            _, problems = compare_runs(*write_runs(Path(d), board21="pico"))
        self.assertTrue(any("different boards" in p for p in problems))

    def test_a_missing_cell_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            (b / "raw" / "mpy_viper-mix.txt").unlink()
            _, problems = compare_runs(a, b)
        self.assertIn("mpy_viper mix: no traces (mpy_viper-mix.txt)", problems)

    def test_a_trial_off_the_oracle_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            path = b / "raw" / "mpy_native-toggle.txt"
            # Re-seal a trace whose first write has the wrong level: intact,
            # but not what the workload must do.
            text = path.read_text().replace("\n2 2 1 ", "\n2 2 0 ", 1)
            path.write_text(reseal(text))
            _, problems = compare_runs(a, b)
        self.assertTrue(
            any(p.startswith(f"mpy_native toggle: {T - 1} of {T}") for p in problems),
            problems,
        )

    def test_a_corrupt_trial_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            path = b / "raw" / "mpy_bytecode-pulse.txt"
            # One flipped digit, the sum left as it was: corrupt in transit.
            path.write_text(path.read_text().replace(" 100 ", " 101 ", 1))
            _, problems = compare_runs(a, b)
        self.assertTrue(
            any(p.startswith(f"mpy_bytecode pulse: {T - 1} of {T}") for p in problems),
            problems,
        )

    def test_a_refused_file_is_named_without_its_absolute_path(self):
        # Reports may be published; the operator's run directory (a home
        # path, a user name) must not be in them.
        with tempfile.TemporaryDirectory() as d:
            root = Path(d).resolve()
            a, b = write_runs(root)
            path = b / "raw" / "mpy_viper-pulse.txt"
            path.write_text("no boot chunk here\n")
            _, problems = compare_runs(a, b)
            out = root / "report.md"
            self.assertEqual(compare_main(["x", str(a), str(b), "--out", str(out)]), 1)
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
            _, problems = compare_runs(a, b)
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
            _, problems = compare_runs(a, b)
        self.assertIn("bvm21: run status is failed", problems)
        self.assertIn(
            "bvm21: made from a tree with uncommitted files:  M core/bench_core.c",
            problems,
        )

    def test_main_exits_non_zero_on_a_problem_and_zero_without(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            self.assertEqual(compare_main(["x", str(a), str(b)]), 0)
            (b / "raw" / "mpy_viper-pulse.txt").unlink()
            self.assertEqual(compare_main(["x", str(a), str(b)]), 1)


class CompareEspruino(unittest.TestCase):
    def test_both_interpreters_beside_bvm20(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            rows, problems = compare_runs(a, b, write_espruino_run(Path(d)))
        self.assertEqual(problems, [])
        self.assertEqual(len(rows), 30)
        toggle = {r["mode"]: r for r in rows if r["workload"] == "toggle"}
        self.assertEqual(toggle["espruino_ram"]["gap_cycles"]["median"], 9000)
        self.assertGreater(toggle["espruino_source"]["x_native"], 1)

    def test_espruino_alone_compares(self):
        with tempfile.TemporaryDirectory() as d:
            a, _ = write_runs(Path(d))
            rows, problems = compare_runs(a, write_espruino_run(Path(d)))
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
                _, problems = compare_runs(a, c)
                self.assertTrue(any(why in p for p in problems), problems)

    def test_espruino_at_160_mhz_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, _ = write_runs(Path(d))
            _, problems = compare_runs(a, write_espruino_run(Path(d), hz=160_000_000))
        self.assertTrue(any("different clocks" in p for p in problems))

    def test_a_missing_espruino_cell_and_a_second_run_are_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, _ = write_runs(Path(d))
            c = write_espruino_run(Path(d))
            (c / "raw" / "espruino_flash-mix.txt").unlink()
            _, problems = compare_runs(a, c, c)
        self.assertIn(
            "espruino_flash mix: no traces (espruino_flash-mix.txt)", problems
        )
        self.assertIn("espruino: a second run of espruino", problems)


def edit_meta(run: Path, edit) -> None:
    path = run / "meta.json"
    meta = json.loads(path.read_text())
    edit(meta)
    path.write_text(json.dumps(meta))


class Admission(unittest.TestCase):
    """BVM21a, "The check that fails closed": what admits a row."""

    def compare(self, edit):
        """(rows, problems) of a good pair of runs after `edit(a, b)`."""
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            edit(a, b)
            return compare_runs(a, b)

    def assertRefused(self, mode: str, why: str, rows, problems):
        self.assertTrue(any(why in p for p in problems), problems)
        self.assertIn(f"{mode}: rows withheld", problems)
        self.assertEqual([r for r in rows if r["mode"] == mode], [])

    def rewrite(self, path: Path, old: str, new: str, count: int = -1) -> None:
        text = path.read_text()
        self.assertIn(old, text)
        path.write_text(reseal(text.replace(old, new, count)))

    def test_the_digest_is_over_behaviour_and_not_over_time(self):
        events, (kind, value) = oracle.expected("mix")
        good = [(0, kind, value, events)] * 3
        base = ci.digest("mix", good)
        self.assertEqual(base, ci.oracle_digest("mix", 3))
        other = copy.deepcopy(events)
        other[0] = (other[0][0], other[0][1], other[0][2] + 1)
        for changed in (
            ci.digest("toggle", good),
            ci.digest("mix", good[:2]),
            ci.digest("mix", [*good[:2], (1, kind, value, events)]),
            ci.digest("mix", [*good[:2], (0, kind, value ^ 1, events)]),
            ci.digest("mix", [*good[:2], (0, kind, value, other)]),
            ci.digest("mix", [*good[:2], (0, kind, value, events[:-1])]),
        ):
            self.assertNotEqual(changed, base)
        with tempfile.TemporaryDirectory() as d:
            paths = [Path(d) / "a.txt", Path(d) / "b.txt"]
            for path, gap in zip(paths, (10, 9000), strict=True):
                path.write_text(collect("esp32", "native", "mix", 1, 3, gap))
            got = [ci.cell_digest(p, "native", "mix", 3) for p in paths]
        self.assertEqual(got, [base, base])

    def test_a_doctored_run_is_refused_and_prints_no_row_of_its_mode(self):
        def doctor(a, b):
            path = b / "raw" / "mpy_native-mix.txt"
            self.rewrite(path, "\n2 2 1 ", "\n2 2 0 ", 1)

        rows, problems = self.compare(doctor)
        self.assertRefused(
            "mpy_native", "mpy_native mix: digest differs", rows, problems
        )
        # Every workload of that mode goes; other modes stay.
        self.assertEqual(len(rows), 18)

    def test_a_wrong_trial_count_is_refused(self):
        def one_short(a, b):
            path = b / "raw" / "mpy_viper-toggle.txt"
            text = path.read_text()
            path.write_text(text[: text.rindex("#BVMTRACE")])

        rows, problems = self.compare(one_short)
        self.assertRefused(
            "mpy_viper", f"{T - 1} trials in the file, {T} asked", rows, problems
        )

        def fewer_everywhere(a, b):
            path = b / "raw" / "mpy_viper-toggle.txt"
            path.write_text(collect("esp32", "mpy_viper", "toggle", 240_000_000, 2, 9))

        rows, problems = self.compare(fewer_everywhere)
        self.assertRefused(
            "mpy_viper", f"collected 2 trials, the run says {T}", rows, problems
        )

    def test_a_board_vm_run_with_another_count_admits_nothing(self):
        def edit(a, b):
            edit_meta(a, lambda m: m.update(trials=T + 1))

        rows, problems = self.compare(edit)
        self.assertEqual(rows, [])
        self.assertTrue(any(f"the run says {T + 1}" in p for p in problems), problems)

    def test_a_wrong_workload_name_is_refused(self):
        for old, new, why in (
            ("wl=mix trial=0 ", "wl=toggle trial=0 ", "trial 0 ran workload toggle"),
            ("wl=mix trials", "wl=toggle trials", "collected as workload toggle"),
            ("trial=1 ", "trial=0 ", "trial 1 is numbered 0"),
        ):
            with self.subTest(why):
                rows, problems = self.compare(
                    lambda a, b, o=old, n=new: self.rewrite(
                        b / "raw" / "mpy_bytecode-mix.txt", o, n
                    )
                )
                self.assertRefused("mpy_bytecode", why, rows, problems)

    def test_without_board_vm_live_nothing_is_admitted(self):
        rows, problems = self.compare(
            lambda a, b: (a / "raw" / "live-pulse.txt").unlink()
        )
        self.assertEqual(rows, [])
        self.assertIn("live pulse: no Board VM run to compare with", problems)

    def test_the_live_result_is_the_hosts_line(self):
        def doctor(a, b):
            path = a / "raw" / "live-toggle.txt"
            path.write_text(
                path.read_text().replace(
                    "#HOST trial=0 status=0", "#HOST trial=0 status=1"
                )
            )

        rows, problems = self.compare(doctor)
        self.assertEqual(rows, [])
        self.assertTrue(any("is not the oracle's" in p for p in problems), problems)

    def test_the_compared_run_is_recorded(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            record: dict = {}
            _, problems = compare_runs(a, b, record=record)
            self.assertEqual(problems, [])
            sha = ci.common.sha256(a / "meta.json")
            raws = {p.name: ci.common.sha256(p) for p in (a / "raw").iterdir()}
            self.assertEqual(
                record,
                {
                    "run": "bvm20",
                    "commit": COMMIT,
                    "meta_sha256": sha,
                    "raw_sha256": raws,
                },
            )
            out = Path(d) / "t.md"
            self.assertEqual(compare_main(["x", str(a), str(b), "--out", str(out)]), 0)
            self.assertIn(sha, out.read_text())
            written = json.loads(out.with_suffix(".json").read_text())
            self.assertEqual(written["compared_with"], record)
            edit_meta(a, lambda m: m.pop("commit"))
            _, problems = compare_runs(a, b)
            self.assertIn("bvm20: meta.json names no commit", problems)

    def test_a_run_with_no_flashed_control_record_is_refused(self):
        _, problems = self.compare(
            lambda a, b: edit_meta(b, lambda m: m.pop("controls"))
        )
        for name in ("mix255", "plus32"):
            self.assertIn(
                f"bvm21: control {name}: no record that it was flashed and refused",
                problems,
            )
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            edit_meta(b, lambda m: m.pop("controls"))
            self.assertEqual(compare_main(["x", str(a), str(b)]), 1)

    def test_a_control_record_is_judged_again_from_its_raw_file(self):
        def passing(a, b):
            # A record that claims refusal over a trial that passed.
            path = b / "controls" / "m-mix-plus32.txt"
            self.rewrite(path, "status=100", "status=0")
            sha = ci.common.sha256(path)
            edit_meta(b, lambda m: m["controls"]["plus32"].update(sha256=sha))

        def changed(a, b):
            path = b / "controls" / "m-mix-mix255.txt"
            path.write_text(path.read_text() + "\n")

        def outside(a, b):
            edit_meta(b, lambda m: m["controls"]["mix255"].update(raw="../x.txt"))

        for edit, why in (
            (passing, "plus32: trial 0 did not show its refusal"),
            (changed, "is missing or not the file recorded"),
            (outside, "names no file of the run"),
        ):
            with self.subTest(why):
                _, problems = self.compare(edit)
                self.assertTrue(any(why in p for p in problems), problems)

    def test_a_boot_chunk_on_the_wrong_core_or_with_none_is_refused(self):
        for old, new, why in (
            (" core=1", " core=0", "core=0, not 1"),
            (" core=1", "", "no readable core"),
        ):
            for run, mode in ((0, "native"), (1, "mpy_native")):
                with self.subTest(why=why, mode=mode):
                    _, problems = self.compare(
                        lambda a, b, o=old, n=new, r=run, m=mode: self.rewrite(
                            (a, b)[r] / "raw" / f"{m}-mix.txt", o, n
                        )
                    )
                    self.assertTrue(
                        any(p.startswith(f"{mode} mix") and why in p for p in problems),
                        problems,
                    )

    def test_espruino_may_run_on_core_0(self):
        with tempfile.TemporaryDirectory() as d:
            a, _ = write_runs(Path(d))
            c = write_espruino_run(Path(d))
            for path in (c / "raw").iterdir():
                self.rewrite(path, " core=1", " core=0")
            rows, problems = compare_runs(a, c)
        self.assertEqual(problems, [])
        self.assertIn("0", {r["core"] for r in rows})

    def test_placement_must_be_recorded(self):
        _, problems = self.compare(
            lambda a, b: (a / "raw" / "footprint-native-mix.txt").write_text(
                FOOT.replace("dispatch_region=flash\n", "")
            )
        )
        self.assertIn("native mix: no dispatch placement recorded", problems)


class Records(unittest.TestCase):
    """What a run's own record must say, and nothing absent is assumed."""

    def problems(self, run: int, edit, **options):
        with tempfile.TemporaryDirectory() as d:
            runs = write_runs(Path(d))
            edit_meta(runs[run], edit)
            return compare_runs(*runs, **options)[1]

    def test_a_record_with_a_field_missing_is_refused(self):
        for run, name in ((0, "bvm20"), (1, "bvm21")):
            for field, why in (
                ("status", ": run status is not recorded"),
                ("dirty_files_at_start", ": meta.json records no dirty_files_at_start"),
                ("commit", ": meta.json names no commit"),
                ("trials", ": meta.json's trials is not a positive whole number: None"),
            ):
                with self.subTest(run=name, field=field):
                    # "finished" is there: it says nothing about success.
                    got = self.problems(run, lambda m, f=field: m.pop(f))
                    self.assertIn(name + why, got)
        got = self.problems(1, lambda m: m.pop("interpreter"))
        self.assertIn("bvm21: meta.json names no interpreter", got)
        got = self.problems(1, lambda m: m.update(interpreter=["micropython"]))
        self.assertIn("bvm21: meta.json names no interpreter", got)

    def test_trials_that_are_not_a_number_are_a_problem_not_a_crash(self):
        for run, name in ((0, "bvm20"), (1, "bvm21")):
            for value in ("3", 3.0, True, -3):
                with self.subTest(run=name, value=value):
                    got = self.problems(run, lambda m, v=value: m.update(trials=v))
                    self.assertIn(
                        f"{name}: meta.json's trials is not a positive whole "
                        f"number: {value!r}",
                        got,
                    )

    def test_a_published_comparison_needs_30_trials(self):
        self.assertEqual(ci.TRIALS_REQUIRED, 30)
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))  # 3 trials
            rows, problems = ci.compare(a, b)
            self.assertEqual(rows, [])
            for name in ("bvm20", "bvm21"):
                self.assertIn(
                    f"{name}: 3 trials per cell, a published comparison needs 30",
                    problems,
                )
            self.assertEqual(ci.main(["x", str(a), str(b)]), 1)
            out = Path(d) / "t.md"
            args = ["x", str(a), str(b), "--out", str(out), "--not-for-publication"]
            self.assertEqual(ci.main(args), 0)
            lines = [x for x in out.read_text().split("\n") if x.startswith("| ")]
            body = [
                x for x in lines if not x.startswith(("| Workload", "| Build", "| -"))
            ]
            self.assertGreater(len(body), 21)
            for line in body:
                self.assertIn("NOT FOR PUBLICATION", line.split("|")[1])
            written = json.loads(out.with_suffix(".json").read_text())
            for row in written["rows"] + written["builds"]:
                self.assertIs(row["not_for_publication"], True)

    def test_30_trials_publish(self):
        with tempfile.TemporaryDirectory() as d:
            rows, problems = ci.compare(*write_runs(Path(d), trials=30))
        self.assertEqual(problems, [])
        self.assertEqual(len(rows), 21)
        self.assertNotIn("NOT FOR PUBLICATION", ci.table(rows))

    def test_two_boot_chunks_in_one_cell_are_refused(self):
        for run, mode in ((0, "live"), (1, "mpy_native")):
            with self.subTest(mode), tempfile.TemporaryDirectory() as d:
                runs = write_runs(Path(d))
                path = runs[run] / "raw" / f"{mode}-mix.txt"
                text = path.read_text()
                start = text.index("#BVMBOOT")
                end = text.index("\n", text.index("#SUM ", start)) + 1
                path.write_text(text[:end] + text[start:end] + text[end:])
                rows, problems = compare_runs(*runs)
                self.assertIn(f"{mode} mix: 2 boot chunks, not one", problems)
                self.assertEqual([r for r in rows if r["mode"] == mode], [])

    def test_a_dispatch_region_outside_the_list_is_refused(self):
        for region in ("psram", "none"):
            with self.subTest(region):
                got = self.problems(
                    1, lambda m, r=region: m["build"].update(dispatch_region=r)
                )
                self.assertIn(f"mpy_native mix: dispatch_region={region}", got)

    def test_only_a_published_copys_hashes_are_printed(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            record: dict = {}
            compare_runs(a, b, record=record)
            raw = a / "raw" / "live-mix.txt"
            self.assertEqual(record["raw_sha256"][raw.name], ci.common.sha256(raw))
            # 12 cells and 10 footprints.
            self.assertEqual(len(record["raw_sha256"]), 22)
            # The same run with the host's log beside it is not the copy.
            (a / "bench.log").write_text("MAC: 02:00:aa:00:00:01\n")
            _, problems = compare_runs(a, b, record=record)
            self.assertTrue(any("not a publish_copy.py copy" in p for p in problems))
            out = Path(d) / "t.md"
            args = ["x", str(a), str(b), "--out", str(out), "--not-for-publication"]
            self.assertEqual(compare_main(args), 0)
            text = out.read_text() + out.with_suffix(".json").read_text()
            for path in (a / "meta.json", raw):
                self.assertNotIn(ci.common.sha256(path), text)

    def test_publish_copys_output_is_a_published_copy(self):
        with tempfile.TemporaryDirectory() as d:
            a, b = write_runs(Path(d))
            (a / "bench.log").write_text("built\n")
            copy = Path(d) / "published"
            publish_copy.make_copy(a, copy, "/Users/someone", "somehost")
            record: dict = {}
            _, problems = compare_runs(copy, b, record=record)
        self.assertEqual(problems, [])
        self.assertIn("raw_sha256", record)


class RecordedCosts(unittest.TestCase):
    def test_uploads_are_shown_and_a_cell_without_one_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            a, _ = write_runs(Path(d))
            c = write_espruino_run(Path(d))
            key = "espruino_ram-mix"
            edit_meta(c, lambda m: m["uploads"][key].update(attempts=3, restarts=2))
            out = Path(d) / "t.md"
            self.assertEqual(compare_main(["x", str(a), str(c), "--out", str(out)]), 0)
            text = out.read_text()
            self.assertIn("| espruino_ram mix | 3 | 2 |", text)
            # The one retried cell is marked in the main table, and kept.
            marked = [x for x in text.split("\n") if x.startswith("| mix † ")]
            self.assertEqual(len(marked), 1, text)
            self.assertIn("| espruino_ram |", marked[0])
            self.assertIn("† Uploading this cell took more than one attempt", text)
            for entry in (None, {}, {"attempts": 0, "restarts": 0},
                          {"attempts": "1", "restarts": 0},
                          {"attempts": 2, "restarts": 2}):  # fmt: skip
                with self.subTest(entry):
                    edit_meta(c, lambda m, e=entry: m["uploads"].update({key: e}))
                    rows, problems = compare_runs(a, c)
                    self.assertIn("espruino_ram mix: no record of its upload", problems)
                    self.assertNotIn("espruino_ram", {r["mode"] for r in rows})

    def test_clean_uploads_are_not_marked(self):
        with tempfile.TemporaryDirectory() as d:
            a, _ = write_runs(Path(d))
            rows, problems = compare_runs(a, write_espruino_run(Path(d)))
        self.assertEqual(problems, [])
        self.assertNotIn(ci.RETRIED, ci.table(rows))

    def test_every_controls_upload_must_be_recorded(self):
        for name in ("mix255", "plus32"):
            with self.subTest(name), tempfile.TemporaryDirectory() as d:
                a, _ = write_runs(Path(d))
                c = write_espruino_run(Path(d))
                edit_meta(c, lambda m, n=name: m["uploads"].pop(f"m-mix-{n}"))
                _, problems = compare_runs(a, c)
                self.assertIn(
                    f"espruino: control {name}: no record of its upload", problems
                )

    def test_a_run_names_its_board_and_its_cells_agree(self):
        for board, why in (
            (None, "bvm21: meta.json names no board"),
            ("pico", "mpy_native mix: its boot chunk is not from the board"),
        ):
            with self.subTest(board), tempfile.TemporaryDirectory() as d:
                a, b = write_runs(Path(d))
                edit_meta(b, lambda m, n=board: m.update(board=n))
                edit_meta(b, lambda m: m["build"].pop("managed_components"))
                _, problems = compare_runs(a, b)
                self.assertTrue(any(why in p for p in problems), problems)

    def test_micropythons_esp32_build_must_hash_its_components(self):
        for named, why in (
            (None, "build record lacks managed_components"),
            ("espressif__mdns:abc", "has an unreadable managed_components"),
        ):
            with self.subTest(named), tempfile.TemporaryDirectory() as d:
                a, b = write_runs(Path(d))
                edit_meta(b, lambda m, n=named: m["build"].update(managed_components=n))
                _, problems = compare_runs(a, b)
                self.assertTrue(any(why in p for p in problems), problems)
        with tempfile.TemporaryDirectory() as d:
            image = Path(d)
            foot = "".join(
                f"{k}={v}\n"
                for k, v in build_record("micropython").items()
                if k != "managed_components"
            )
            (image / "footprint.txt").write_text(foot)
            with self.assertRaisesRegex(ValueError, "lacks managed_components"):
                ci.common.read_build(image, "micropython", "esp32")
            self.assertTrue(ci.common.read_build(image, "micropython", "pico"))


class CompareHosted(unittest.TestCase):
    """A hosted engine: its boot line's width, load_cycles and call region."""

    def write(self, root: Path, engine: str, int_bits: str, facts: bool = True):
        c = root / engine
        (c / "raw").mkdir(parents=True)
        meta = {"status": "complete", "dirty_files_at_start": 0, "finished": "t"}
        meta.update(trials=T, commit=COMMIT, interpreter=engine, board="esp32")
        meta["build"] = build_record(engine)
        add_controls(c, meta)
        (c / "meta.json").write_text(json.dumps(meta))
        for wl in ci.WORKLOADS:
            for mode in ci.common.modes(engine):
                text = collect(
                    "esp32", mode, wl, 240_000_000, T, 500, f" int_bits={int_bits}"
                )
                if facts:
                    text += sealed(
                        f"#BVMFACTS board=esp32 mode={mode} wl={wl} load_cycles=777\n"
                    )
                (c / "raw" / f"{mode}-{wl}.txt").write_text(text)
        return c

    def compare(self, **kwargs):
        with tempfile.TemporaryDirectory() as d:
            a, _ = write_runs(Path(d))
            return compare_runs(a, self.write(Path(d), **kwargs))

    def test_a_hosted_row_leaves_trial_1_out_of_its_call_region(self):
        rows, problems = self.compare(engine="lua", int_bits="64")
        self.assertEqual(problems, [])
        hosted = [r for r in rows if r["mode"].startswith("lua_")]
        self.assertEqual({r["call_us"]["n"] for r in hosted}, {T - 1})
        self.assertEqual({r["load_cycles"] for r in hosted}, {777})
        native = next(r for r in rows if r["mode"] == "native")
        self.assertEqual(native["call_us"]["n"], T)
        self.assertIn("leaves trial 1 out", ci.table(rows))

    def test_another_width_than_the_modes_is_refused(self):
        for engine, width in (("lua", "32"), ("lua32", "64"), ("jerry", "64")):
            with self.subTest(engine):
                _, problems = self.compare(engine=engine, int_bits=width)
                self.assertTrue(
                    any(f"int_bits={width}" in p for p in problems), problems
                )

    def test_a_hosted_cell_without_load_cycles_is_refused(self):
        _, problems = self.compare(engine="lua", int_bits="64", facts=False)
        self.assertTrue(any("no intact load_cycles" in p for p in problems), problems)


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
