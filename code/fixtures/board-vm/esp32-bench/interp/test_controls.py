"""Tests of the controls themselves and of judge().

python3 -I interp/test_controls.py     (needs node for the JS control)
"""

from __future__ import annotations

import copy
import importlib.util
import shutil
import tempfile
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent


def _load(name: str, path: Path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


fixtures = _load("control_fixtures", HERE / "control_fixtures.py")
controls, analyze, oracle = fixtures.controls, fixtures.analyze, fixtures.oracle
mpy = _load("mpy_workloads", HERE / "micropython" / "test_workloads.py")
js = _load("js_workloads", HERE / "espruino" / "test_workloads.py")

MPY = (HERE / "micropython" / "workloads" / "mix.py").read_text()
JS = (HERE / "espruino" / "workloads" / "mix.js").read_text()
EFFECTS, (_, RESULT) = oracle.expected("mix")
SHORT_EFFECTS, (_, SHORT_RESULT) = oracle.mix(255)


def trials(control: str, requested: int = 3) -> list[dict]:
    text = fixtures.control_collect(control, "esp32", "m", requested, "#BVMBOOT x=1")
    with tempfile.TemporaryDirectory() as d:
        path = Path(d) / "c.txt"
        path.write_text(text)
        return analyze.parse_collect(path)[2]


class Sources(unittest.TestCase):
    def shows(self, name: str, events: list, result: int):
        want = (SHORT_EFFECTS, SHORT_RESULT) if name == "mix255" else None
        self.assertEqual((events, result), want or (EFFECTS, RESULT + 2**32))

    def test_the_micropython_controls_do_what_they_are_named_for(self):
        for name in ("mix255", "plus32"):
            with self.subTest(name):
                board = mpy.FakeBoard()
                source = controls.source_control("micropython", name, MPY)
                result = mpy.load_source(source, board)["workload_bytecode"]()
                self.shows(name, board.events, result)

    @unittest.skipUnless(shutil.which("node"), "needs node")
    def test_the_espruino_controls_do_what_they_are_named_for(self):
        for name in ("mix255", "plus32"):
            with self.subTest(name):
                source = controls.source_control("espruino", name, JS)
                out = js.run_source(source, "workload")
                self.shows(name, [tuple(e) for e in out["events"]], out["result"])

    def test_a_workload_that_changed_is_not_silently_its_own_control(self):
        for language, source in (("micropython", MPY), ("espruino", JS)):
            for name, old in (("mix255", "256"), ("plus32", "return")):
                changed = source.replace(old, "gone")
                with self.subTest(language=language, name=name):
                    self.assertRaises(
                        ValueError, controls.source_control, language, name, changed
                    )

    def test_every_interpreter_has_controls_and_mix255_is_one(self):
        sweeps = _load("sweep_common", HERE / "sweep_common.py")
        for interpreter in sweeps.INTERPRETERS:
            base = interpreter.removesuffix("_o2")
            self.assertIn("mix255", controls.REQUIRED.get(interpreter, ()), base)


class Judge(unittest.TestCase):
    def test_each_control_is_accepted_as_the_board_refuses_it(self):
        for name in ("mix255", "plus32", "nomask"):
            with self.subTest(name):
                self.assertEqual(controls.judge(name, trials(name), 3), [])

    def test_a_board_that_ran_the_workload_itself_shows_nothing(self):
        good = trials("mix255")
        for t in good:
            t["hdr"]["value"] = str(RESULT)
            t["events"] = [(*e, 0, 1) for e in EFFECTS]
        self.assertEqual(len(controls.judge("mix255", good, 3)), 3)
        # A result cut to 32 bits instead of refused.
        cut = trials("plus32")
        for t in cut:
            t["hdr"].update(status="0", value=str(RESULT))
        self.assertEqual(len(controls.judge("plus32", cut, 3)), 3)

    def test_a_run_that_stopped_early_or_elsewhere_shows_nothing(self):
        base = trials("plus32")
        for edit in (
            lambda t: t["events"].pop(),
            lambda t: t["hdr"].update(status="1"),  # a fault of another kind
            lambda t: t["hdr"].pop("status"),
            lambda t: t.update(intact=False),
        ):
            doctored = copy.deepcopy(base)
            edit(doctored[1])
            self.assertEqual(len(controls.judge("plus32", doctored, 3)), 1)

    def test_the_trial_count_must_be_the_one_asked_for(self):
        for got, asked in ((2, 3), (3, 2), (0, 0)):
            with self.subTest(got=got, asked=asked):
                self.assertTrue(controls.judge("mix255", trials("mix255", got), asked))

    def test_an_unknown_control_is_refused(self):
        self.assertTrue(controls.judge("mix0", trials("plus32"), 3))


if __name__ == "__main__":
    unittest.main()
