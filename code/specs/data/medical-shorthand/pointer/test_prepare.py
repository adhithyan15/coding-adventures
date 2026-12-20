"""Source-preserving preparation from the inherited MYCIN asset."""
import json
import tempfile
import unittest
from pathlib import Path

import core
from .prepare_demo import prepare
from .assets import validate_tests


class PrepareTests(unittest.TestCase):
    def test_existing_source_is_copied_exactly_and_tests_are_structural(self):
        inherited = Path(__file__).resolve().parents[2] / "mycin-2026/treatment/antibiotics/dose_caps.adj"
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "input"
            provenance = prepare(root, inherited)
            source = (root / "source.txt").read_bytes()
            self.assertEqual(core.digest(source), provenance["source_sha256"])
            self.assertIn(source.decode(), inherited.read_text())
            base = json.loads((root / "interface.json").read_bytes())
            tests = json.loads((root / "tests.json").read_bytes())
            validate_tests(base, tests)
            self.assertEqual(len(tests), 13)
            self.assertFalse(tests[-1]["expected"])


if __name__ == "__main__":
    unittest.main()
