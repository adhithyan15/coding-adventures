"""Replay genuine local-teacher responses to test lineage, not model accuracy."""
import json
import shutil
import tempfile
import unittest
from pathlib import Path

import core
from runtime import read
from .experiment import load_bank
from .repair import repair


class RepairTests(unittest.TestCase):
    def test_recorded_response_repairs_a_rejection_without_mutating_parent(self):
        fixture = Path(__file__).with_name("fixtures") / "repair-recordings"
        header = json.loads(read(fixture / "collection.json"))
        response = read(fixture / "recorded-response.json").decode()
        class RecordedProducer:
            metadata = {**header["producer"], "transport": "recorded_response_unit_test", "fresh_inference": False}
            def __init__(self):
                self.calls = 0
            def complete(self, *_args):
                self.calls += 1
                return response
        producer = RecordedProducer()
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            parent = root / "parent"
            parent.mkdir(mode=0o700)
            for name in ("collection.json", "case-0000000.json", "case-0000001.json"):
                shutil.copyfile(fixture / name, parent / name)
            old_bytes = read(parent / "case-0000001.json")
            result = repair(parent, root / "repaired", Path("not-opened"), producer_factory=lambda *_: producer)
            self.assertEqual(result["accepted_silver"], 2)
            self.assertEqual(producer.calls, 1)
            self.assertEqual(read(parent / "case-0000001.json"), old_bytes)
            rows, identity = load_bank(root / "repaired")
            self.assertEqual(identity["rejected"], 0)
            self.assertEqual(len(rows), 2)
            repair(parent, root / "repaired", Path("not-opened"), producer_factory=lambda *_: producer)
            self.assertEqual(producer.calls, 1)
            # A second generation recursively retains/revalidates the first.
            repair(root / "repaired", root / "next", Path("not-opened"), producer_factory=lambda *_: producer)
            self.assertEqual(len(load_bank(root / "next")[0]), 2)
            path = root / "repaired/case-0000001.json"
            changed = json.loads(read(path))
            changed["attempts"][0]["raw_completion"] = '{"text":"changed test history"}'
            path.write_bytes(core.canonical(changed))
            with self.assertRaises(core.Invalid):
                load_bank(root / "repaired")

    def test_repair_cannot_write_inside_its_source_ledger(self):
        with tempfile.TemporaryDirectory() as directory:
            parent = Path(directory)
            with self.assertRaises(core.Invalid):
                repair(parent, parent / "nested", Path("not-opened"))

    def test_test_only_producer_cannot_become_an_approved_source(self):
        from .collect import collect
        from .test_collect import Producer
        producer = Producer('{"text":"Current penicillin allergy"}')
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "bank"
            collect(root, Path("not-opened"), 1, 0, 1, producer_factory=lambda *_: producer, report=lambda _: None)
            with self.assertRaises(core.Invalid):
                load_bank(root)


if __name__ == "__main__":
    unittest.main()
