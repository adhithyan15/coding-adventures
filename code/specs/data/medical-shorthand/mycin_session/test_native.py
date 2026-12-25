"""Actual native/CAS/prose/typed-answer/revision/offline integration controls.

Uses the already published reader fixture; no training or external service is
needed. It tests composition, not MYCIN extraction accuracy. The separately
recorded showcase evaluates the newly adapted MYCIN reader on fixed controls.
"""
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import core
from runtime import Native, write_files
from . import app


class NativeConsultationTests(unittest.TestCase):
    def test_immutable_consultation_replay_and_typed_followup(self):
        here = Path(__file__).parent.parent
        binaries = here.parents[2] / "packages/rust/target/debug"
        native = Native(binaries / "adj-lang-cli", binaries / "adj-verify")
        student = here / "evidence/synthetic-bootstrap-v1/demo-reader"
        common = ["--cli", str(native.paths["cli"]), "--verify", str(native.paths["verify"])]
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            write_files(root, {"note.txt": b"fever", "answer.txt": b"urinary", "unknown.txt": b"unknown",
                               "unavailable.txt": b"unavailable", "prose.txt": b"no fever",
                               "profile.json": core.canonical({"age_band": "adult", "exclusions_complete": True,
                                "exclusions": [], "risks_complete": True, "risks": [], "resistance_complete": True, "resistance": []})})
            app.main(common + ["create", str(root / "note.txt"), str(root / "initial"), str(student), str(here.parent / "mycin-2026"),
                               "--domain", "bacteremia", "--profile", str(root / "profile.json"),
                               "--catalog", str(here / "source_synth/catalog.json"), "--reader-mode", "clause_refine"])
            initial = json.loads((root / "initial/report.json").read_bytes())
            config = json.loads((root / "initial/config.json").read_bytes())
            self.assertEqual(config["catalog"], core.digest((here / "source_synth/catalog.json").read_bytes()))
            self.assertEqual(initial["new_model_calls"], 2)
            self.assertEqual(config["reader_mode"], "clause_refine")
            self.assertEqual(initial["therapy"]["status"], "withheld")
            question = next(q for q in initial["questions"] if q["field"] == "infection_source")
            app.main(common + ["add", str(root / "initial"), str(root / "answer.txt"), str(root / "answer"), "--question-id", question["id"]])
            answer = json.loads((root / "answer/report.json").read_bytes())
            self.assertEqual(answer["new_model_calls"], 0)
            self.assertEqual(answer["projection"]["accepted"]["infection_source"]["value"], "urinary")
            self.assertEqual(answer["therapy"]["status"], "unconfirmed_research_candidate")
            next_question = next(q for q in answer["questions"] if q["field"] == "neutropenia")
            unknown = app.extend(root / "answer", root / "unknown", native, note=root / "unknown.txt", question_id=next_question["id"])
            self.assertNotIn("neutropenia", unknown["projection"]["accepted"])
            question = next(q for q in unknown["questions"] if q["field"] == "neutropenia")
            unavailable = app.extend(root / "unknown", root / "unavailable", native, note=root / "unavailable.txt", question_id=question["id"])
            self.assertFalse(any(q["field"] == "neutropenia" for q in unavailable["questions"]))
            app.main(common + ["revise", str(root / "unavailable"), str(root / "baseline"), "baseline"])
            app.extend(root / "baseline", root / "revised", native, revision="dependency-corrected")
            result = app.main(common + ["replay", str(root / "revised")])
            self.assertTrue(result["replayed"])
            cold = subprocess.run([sys.executable, str(here / "offline.py"), sys.executable, "-m", "mycin_session.app",
                                   *common, "replay", str(root / "revised")], cwd=here, capture_output=True, check=True, timeout=120)
            self.assertFalse(json.loads(cold.stdout)["neural_runtime_loaded"])
            with self.assertRaises(core.Invalid):
                app.extend(root / "answer", root / "stale", native, note=root / "answer.txt", question_id="not-current")
            # The mutation is an isolated temporary fixture; immutable published
            # evidence is never edited to manufacture a passing replay.
            (root / "initial/report.json").write_bytes(b"{}\n")
            with self.assertRaises(core.Invalid):
                app.inspect(root / "initial", native)


if __name__ == "__main__":
    unittest.main()
