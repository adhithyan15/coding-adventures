"""Application wiring and independent model-free replay process controls."""
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import core
from .cli import main
from .test_assets import SOURCES, spec


class CliTests(unittest.TestCase):
    def setUp(self):
        target = Path(__file__).resolve().parents[4] / "packages/rust/target/debug"
        self.native = ["--cli", str(target / "adj-lang-cli"), "--verify", str(target / "adj-verify")]
        if not all(Path(self.native[i]).is_file() for i in (1, 3)):
            self.skipTest("native ADJ executables are required")

    def test_cli_install_case_replay_and_revision_with_no_neural_runtime(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            specification = root / "spec.json"
            source = root / "policy.txt"
            note = root / "note.txt"
            completion = root / "completion.json"
            specification.write_bytes(core.canonical(spec()))
            source.write_bytes(SOURCES["policy"])
            note.write_bytes(b"CP current")
            item = {"kind": "fact", "subject": "patient", "predicate": "symptom", "value": "chest_pain",
                    "polarity": "affirmed", "certainty": "certain", "time": "current", "quote": "CP current", "occurrence": 0}
            completion.write_bytes(core.canonical({"items": [item], "discards": []}))
            identity = main(["install", str(root / "cas"), str(specification), str(source), "--source-id", "policy"])["asset"]
            args = ["case", str(root / "cas"), str(root / "case"), "--note", str(note), "--completion", str(completion),
                    "--asset", identity, "--allow-candidate", *self.native]
            self.assertTrue(main(args)["fully_verified"])
            result = main(["replay", str(root / "cas"), str(root / "case"), *self.native])
            self.assertEqual(result["model_calls"], 0)
            # A fresh process proves this without mocking or unloading modules.
            completed = subprocess.run([sys.executable, "-m", "pointer.cli", "replay", str(root / "cas"),
                                        str(root / "case"), *self.native], capture_output=True, check=True, timeout=30)
            self.assertFalse(json.loads(completed.stdout)["neural_runtime_loaded"])
            completion.write_bytes(core.canonical({"items": [{**item, "polarity": "denied"}], "discards": []}))
            revised = main(["revise", str(root / "cas"), str(root / "corrected"), "--original", str(root / "case"),
                            "--completion", str(completion), "--reason", "Test-only corrected interpretation", *self.native])
            self.assertTrue(revised["fully_verified"])
            empty_suite = main(["check", str(root / "cas"), str(root / "checks"), "--asset", identity, *self.native])
            self.assertFalse(empty_suite["passed"])


if __name__ == "__main__":
    unittest.main()
