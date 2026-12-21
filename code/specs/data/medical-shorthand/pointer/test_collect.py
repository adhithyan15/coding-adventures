"""Synthetic adapter fixtures: test-only producer metadata excludes training."""
import json
import tempfile
import unittest
from pathlib import Path

import core
from .collect import collect


class Producer:
    metadata = {"kind": "test_only_fake", "weights_sha256": "0" * 64, "training_eligible": False}
    def __init__(self, raw):
        self.raw, self.calls = raw, 0
    def complete(self, *_args):
        self.calls += 1
        return self.raw


class CollectionTests(unittest.TestCase):
    def test_resume_keeps_returned_completion_and_does_not_call_producer_again(self):
        producer = Producer('{"text":"Current penicillin allergy"}')
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "bank"
            kwargs = {"root": root, "weights": Path("not-opened"), "count": 1, "seed": 0, "threads": 1,
                      "producer_factory": lambda *_: producer, "report": lambda _value: None}
            self.assertEqual(collect(**kwargs)["accepted_silver"], 1)
            self.assertEqual(collect(**kwargs)["accepted_silver"], 1)
            self.assertEqual(producer.calls, 1)
            request = json.loads((root / "requests/case-0000000.json").read_bytes())
            self.assertEqual(request["raw_completion"], producer.raw)
            self.assertTrue((root / "software/collect.py").is_file())

    def test_malformed_returned_text_is_preserved_before_parsing(self):
        producer = Producer("not JSON; test fixture only")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "bank"
            with self.assertRaises(ValueError):
                collect(root, Path("not-opened"), 1, 0, 1, producer_factory=lambda *_: producer, report=lambda _: None)
            self.assertEqual(json.loads((root / "requests/case-0000000.json").read_bytes())["raw_completion"], producer.raw)
            self.assertFalse((root / "case-0000000.json").exists())

    def test_invalid_count_does_not_start_model(self):
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaises(core.Invalid):
                collect(Path(directory), Path("not-opened"), 0, 0, 1)


if __name__ == "__main__":
    unittest.main()
