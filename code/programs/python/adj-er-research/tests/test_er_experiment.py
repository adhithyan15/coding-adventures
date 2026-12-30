import json
import os
import subprocess
import sys
import tempfile
import unittest
from hashlib import sha256
from pathlib import Path

from adj_er_research import adj
from adj_er_research.notes import generate
from adj_er_research.schema import VALUES, candidates


class ERCorpusTests(unittest.TestCase):
    def test_split_phrases_and_candidate_offsets(self):
        phrases = {}
        for split in ("train", "dev", "test"):
            catalog = set()
            for row in generate(split, 300):
                raw = row["input"].encode("utf-8")
                spans = set(candidates(raw))
                for fact in row["facts"]:
                    start, end = fact["span"]
                    self.assertIn((start, end), spans, row["id"])
                    self.assertIn(fact["value"], VALUES[fact["field"]])
                    catalog.add(raw[start:end].decode("utf-8"))
            phrases[split] = catalog
        self.assertTrue(phrases["train"].isdisjoint(phrases["dev"] | phrases["test"]))
        self.assertTrue(phrases["dev"].isdisjoint(phrases["test"]))


@unittest.skipUnless(
    os.environ.get("ADJ_LANG_CLI"), "set ADJ_LANG_CLI for native ER integration"
)
class ERReplayTests(unittest.TestCase):
    def setUp(self):
        workspace = tempfile.TemporaryDirectory()
        self.addCleanup(workspace.cleanup)
        self.directory = Path(workspace.name)
        self.cli = Path(os.environ["ADJ_LANG_CLI"]).resolve()

    def test_cpu_counterfactual_and_cold_replay(self):
        report = adj.counterfactual(self.directory, self.cli)
        self.assertEqual(report["model_calls"], 0)
        self.assertEqual(
            report["before"]["results"],
            {
                "hypothesis": [],
                "uncertainty": ["missing_glucose"],
                "follow_up": ["document_glucose"],
            },
        )
        after = report["after"]
        self.assertEqual(after["results"]["hypothesis"], ["possible_hypoglycemia"])
        proof = after["proof"][0]["answers"][0]
        self.assertEqual(
            {(c["source"], c["locator"]) for c in proof["citations"]},
            {
                ("intake.txt#f0", "confusion=13:26"),
                ("addendum.txt#f0", "glucose=0:34"),
            },
        )
        for source, digest in after["sources"].items():
            self.assertEqual(
                sha256((self.directory / "after" / source).read_bytes()).hexdigest(),
                digest,
            )
        argv = [
            sys.executable,
            "-S",
            "-m",
            "adj_er_research.adj",
            "--adj-cli",
            str(self.cli),
            "replay",
            after["program_file"],
        ]
        replayed = json.loads(subprocess.check_output(argv))
        self.assertEqual(
            replayed,
            {"model_calls": 0, "results": after["results"], "proof": after["proof"]},
        )

    def test_sensitivity_resolves_missing_glucose_and_detects_drift(self):
        adj.counterfactual(self.directory, self.cli)
        base = self.directory / "before"
        report = adj.sensitivity(base, self.directory / "alternatives", self.cli)
        self.assertEqual(report["model_calls"], 0)
        self.assertEqual(
            {
                trial["assumed_value"]: trial["added_hypotheses"]
                for trial in report["counterfactual_trials"]
            },
            {"low": ["possible_hypoglycemia"], "not_low": []},
        )
        note = base / "intake.txt"
        original = note.read_bytes()
        note.write_bytes(original + b" ")
        with self.assertRaisesRegex(ValueError, "source bytes changed"):
            adj.sensitivity(base, self.directory / "alternatives", self.cli)
        note.write_bytes(original)
        program = base / "case.adj"
        program.write_bytes(program.read_bytes().replace(b"\n", b"\r\n"))
        with self.assertRaisesRegex(ValueError, "differs"):
            adj.sensitivity(base, self.directory / "alternatives", self.cli)

    def test_duplicate_and_reserved_names_are_rejected_before_writing(self):
        for names in (("same.txt", "same.txt"), ("case.adj", "other.txt")):
            with self.subTest(names=names):
                with self.assertRaises(ValueError):
                    adj.execute(
                        self.directory / "case",
                        [(name, b"", []) for name in names],
                        self.cli,
                    )
                self.assertFalse((self.directory / "case").exists())


if __name__ == "__main__":
    unittest.main()
