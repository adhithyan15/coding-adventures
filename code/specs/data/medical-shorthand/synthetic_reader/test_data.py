"""Pure provenance tests; training fixtures are a separately authorized tier."""
import copy
import json
import random
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import core
from . import data


def catalog():
    return json.loads(Path(__file__).with_name("catalog.json").read_bytes())


class DataTests(unittest.TestCase):
    def test_deterministic_states_spans_and_balanced_coverage(self):
        source = catalog()
        data.validate_catalog(source)
        rows = [data.record(source, "train", i, 4919) for i in range(512)]
        self.assertEqual(rows[12], data.record(source, "train", 12, 4919))
        report = data.audit(rows, source)
        self.assertEqual(set(report["states"]), {"fact:affirmed", "fact:denied", "uncertainty:affirmed", "query:unknown"})
        self.assertEqual(len({i["value"] for r in rows for i in r["items"]}), len({c["value"] for c in source["concepts"]}))
        self.assertTrue(any("—" in r["text"] for r in rows))
        for row in rows:
            for item, origin in zip(row["items"], row["origins"], strict=True):
                self.assertEqual(row["text"].encode()[item["start"]:item["end"]].decode(), origin["text"])

    def test_realization_families_and_text_do_not_cross_splits(self):
        source = catalog()
        rows = [data.record(source, split, i, 4919) for split in ("train", "dev", "test") for i in range(128)]
        report = data.audit(rows, source)
        self.assertEqual(report["records"], {"train": 128, "dev": 128, "test": 128})
        altered = copy.deepcopy(rows)
        altered[-1]["origins"][0]["family"] = "subject_time"
        with self.assertRaises(core.Invalid):
            data.audit(altered, source)

    def test_wrong_labels_pointers_and_duplicate_identity_are_rejected(self):
        source = catalog()
        row = data.record(source, "train", 0, 4919)
        for change in ("meaning", "pointer", "tier"):
            altered = copy.deepcopy(row)
            if change == "meaning":
                altered["origins"][0]["meaning"]["time"] = "unspecified"
            elif change == "pointer":
                altered["items"][0]["end"] -= 1
            else:
                altered["tier"] = "reviewed_gold"
            with self.assertRaises(core.Invalid):
                data.audit([altered], source)
        with self.assertRaises(core.Invalid):
            data.audit([row, row], source)

    def test_invalid_catalog_and_selection_are_rejected(self):
        source = catalog()
        for change in ("tier", "template", "duplicate", "subjects", "times", "atom"):
            altered = copy.deepcopy(source)
            if change == "tier":
                altered["tier"] = "reviewed_gold"
            elif change == "template":
                altered["families"][0]["template"] = "{subject.__class__} {time} {phrase}"
            elif change == "duplicate":
                altered["concepts"].append(altered["concepts"][0])
            elif change == "subjects":
                altered["subjects"] = {}
            elif change == "times":
                altered["times"] = {}
            else:
                altered["concepts"][0]["value"] = "Not an ADJ atom"
            with self.assertRaises(core.Invalid):
                data.validate_catalog(altered)
        for split, index, context in (("oops", 0, 128), ("train", -1, 128), ("train", 0, 8)):
            with self.assertRaises(core.Invalid):
                data.record(source, split, index, 4919, context)

    def test_queries_never_assert_medication_use(self):
        source = catalog()
        found = 0
        rng = random.Random(4919)
        for _ in range(512):
            _, item, _ = data.clause(source, "train", rng)
            if item["kind"] == "query":
                self.assertEqual((item["polarity"], item["certainty"]), ("unknown", "unknown"))
                found += 1
        self.assertGreater(found, 50)

    def test_train_refinement_preserves_original_holdout_bytes(self):
        source = catalog()
        expected = {"dev": "5ea3bfcc213d9682c69ba0410d6dfa9cec280c0b627b150650bf23d732f734fe",
                    "test": "0fbec948be3fc53c81872f01c1106c2f15d8cc6600a7a06f83ccce758809b187"}
        for split, digest in expected.items():
            raw = b"".join(core.canonical(data.record(source, split, i, 4919)) for i in range(16))
            self.assertEqual(core.digest(raw), digest)


class AppTests(unittest.TestCase):
    def test_loaded_source_update_is_refused_in_isolated_copy(self):
        base = Path(__file__).resolve().parent.parent
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name in ("core.py", "runtime.py"):
                shutil.copyfile(base / name, root / name)
            for package, names in (("synthetic_reader", ("__init__.py", "data.py", "app.py", "train.py", "demo.py", "catalog.json", "normalization.py", "evaluate.py")),
                                   ("pointer", ("__init__.py", "contract.py", "dataset.py", "clinical_specs.py", "network.py", "experiment.py", "warmstart.py", "repair.py", "model_assets.py"))):
                (root / package).mkdir()
                for name in names:
                    shutil.copyfile(base / package / name, root / package / name)
            script = """
from pathlib import Path
import core
from synthetic_reader.app import generate
path = Path('synthetic_reader/data.py')
path.write_bytes(path.read_bytes() + b'\\n# Isolated simulated software update.\\n')
try:
    generate(Path('not-created'), count=128, eval_count=16)
except core.Invalid:
    assert not Path('not-created').exists()
    print('update_refused')
else:
    raise AssertionError('stale loaded code was accepted')
"""
            result = subprocess.run([sys.executable, "-c", script], cwd=root, capture_output=True, check=True, timeout=30)
            self.assertEqual(result.stdout, b"update_refused\n")

    def test_generation_roundtrip_and_tamper_refusal(self):
        from .app import generate, load_dataset
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "corpus"
            manifest = generate(root, count=128, eval_count=16)
            records, identity = load_dataset(root)
            self.assertEqual(identity["audit"], manifest["audit"])
            self.assertEqual(len(records["train"]), 128)
            with self.assertRaises(FileExistsError):
                generate(root, count=128, eval_count=16)
            with (root / "train.jsonl").open("ab") as stream:
                stream.write(b"\n")
            with self.assertRaises(core.Invalid):
                load_dataset(root)

    def test_declared_hash_cannot_hide_changed_authoring_labels(self):
        from .app import generate, load_dataset
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / "corpus"
            manifest = generate(root, count=128, eval_count=16)
            rows = [json.loads(line) for line in (root / "train.jsonl").read_bytes().splitlines()]
            rows[0]["items"][0]["value"] = "different_concept"
            raw = b"".join(core.canonical(row) for row in rows)
            (root / "train.jsonl").write_bytes(raw)
            manifest["files"]["train.jsonl"] = {"sha256": core.digest(raw), "bytes": len(raw)}
            (root / "manifest.json").write_bytes(core.canonical(manifest))
            with self.assertRaises(core.Invalid):
                load_dataset(root)

    def test_allocation_limits_and_training_opt_in(self):
        from .app import bounded_read, generate
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "large").write_bytes(b"abcd")
            with self.assertRaises(core.Invalid):
                bounded_read(root / "large", 3)
            with self.assertRaises(core.Invalid):
                generate(root / "not-created", count=100001)
            self.assertFalse((root / "not-created").exists())


if __name__ == "__main__":
    unittest.main()
