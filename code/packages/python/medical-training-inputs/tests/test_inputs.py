"""Mutation controls rehash transport to exercise semantic admission too."""

import copy
import json
import unittest
from hashlib import sha256

from medical_training_inputs import bind_training


def row(identifier="old"):
    return {
        "id": identifier,
        "split": "train",
        "text": "é drug",
        "items": [
            {
                "start": 0,
                "end": 7,
                "kind": "fact",
                "subject": "patient",
                "predicate": "medication",
                "value": "drug",
                "polarity": "affirmed",
                "certainty": "certain",
                "time": "current",
            }
        ],
    }


def bundle(old=None, new=None):
    data = {"original-train.jsonl": old or [row()], "train.jsonl": new or [row("new")]}
    payloads = {
        name: b"".join(json.dumps(r).encode() + b"\n" for r in rows) for name, rows in data.items()
    }
    manifest = {
        "format": "recursive_repair_corpus_v4",
        "frozen_before_gradients": True,
        "accepted_rehearsal_notes": len(data["original-train.jsonl"]),
        "counts": {"train": len(data["train.jsonl"])},
        "combined_training_notes": sum(map(len, data.values())),
        "files": {
            n: {"bytes": len(v), "sha256": sha256(v).hexdigest()} for n, v in payloads.items()
        },
    }
    return manifest, payloads


def bind(manifest, payloads, **options):
    raw = json.dumps(manifest).encode()
    return bind_training(raw, sha256(raw).hexdigest(), payloads, **options)


class InputsTest(unittest.TestCase):
    def test_valid_and_copy_isolation(self):
        result = bind(*bundle())
        self.assertEqual(result.counts, (1, 1))
        self.assertEqual(result.maximum_source_bytes, 7)
        first = result.records()
        first[0]["text"] = "changed"
        self.assertEqual(result.records()[0]["text"], "é drug")

    def test_pin_and_names(self):
        manifest, payloads = bundle()
        raw = json.dumps(manifest).encode()
        for expected, value, names, context in [
            ("x", raw, payloads, 128),
            ("0" * 64, raw, payloads, 128),
            (sha256(raw).hexdigest(), "", payloads, 128),
            (sha256(raw).hexdigest(), raw, {**payloads, "test.jsonl": b"heldout"}, 128),
            (sha256(raw).hexdigest(), raw, payloads, True),
        ]:
            with self.subTest(context=context), self.assertRaises(ValueError):
                bind_training(value, expected, names, context=context)

    def test_manifest_controls(self):
        base, payloads = bundle()
        for key, value in [
            ("format", "other"),
            ("frozen_before_gradients", 1),
            ("counts", []),
            ("files", []),
            ("accepted_rehearsal_notes", True),
            ("combined_training_notes", 3),
        ]:
            manifest = {**base, key: value}
            with self.subTest(key=key), self.assertRaises(ValueError):
                bind(manifest, payloads)
        raw = b"[]"
        with self.assertRaises(ValueError):
            bind_training(raw, sha256(raw).hexdigest(), payloads)

    def test_transport_controls(self):
        manifest, payloads = bundle()
        for raw in [b"", b"wrong", payloads["train.jsonl"][:-1]]:
            changed = {**payloads, "train.jsonl": raw}
            with self.assertRaises(ValueError):
                bind(manifest, changed)
        changed = copy.deepcopy(manifest)
        changed["files"]["train.jsonl"]["bytes"] = True
        with self.assertRaises(ValueError):
            bind(changed, payloads)
        changed = copy.deepcopy(manifest)
        changed["files"].pop("train.jsonl")
        with self.assertRaises(ValueError):
            bind(changed, payloads)
        changed = copy.deepcopy(manifest)
        changed["counts"]["train"] = 2
        changed["combined_training_notes"] = 3
        with self.assertRaises(ValueError):
            bind(changed, payloads)

    def test_rehashed_bad_json(self):
        manifest, payloads = bundle()
        for raw in [b"\xff\n", b"{\n", b'{"x":1,"x":2}\n', b'{"x":NaN}\n', b'{"x":1e999}\n', b"\n"]:
            changed = {**payloads, "train.jsonl": raw}
            m = copy.deepcopy(manifest)
            m["files"]["train.jsonl"] = {"bytes": len(raw), "sha256": sha256(raw).hexdigest()}
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                bind(m, changed)

    def test_early_line_budgets(self):
        manifest, payloads = bundle()
        for raw, message in [
            (b"{}\n" * 10000, "row count differs"),
            (b'{"x":"' + b"x" * (256 * 1024) + b'"}\n', "line byte budget"),
        ]:
            changed = {**payloads, "train.jsonl": raw}
            m = copy.deepcopy(manifest)
            m["files"]["train.jsonl"] = {"bytes": len(raw), "sha256": sha256(raw).hexdigest()}
            with self.subTest(message=message), self.assertRaisesRegex(ValueError, message):
                bind(m, changed)

    def test_overflow_in_otherwise_valid_train_metadata(self):
        valid = row("new")
        valid["metadata_number"] = 1.0
        manifest, payloads = bundle(new=[valid])
        raw = payloads["train.jsonl"].replace(
            b'"metadata_number": 1.0', b'"metadata_number": 1e999'
        )
        self.assertNotEqual(raw, payloads["train.jsonl"])
        payloads["train.jsonl"] = raw
        manifest["files"]["train.jsonl"] = {"bytes": len(raw), "sha256": sha256(raw).hexdigest()}
        with self.assertRaisesRegex(ValueError, "nonfinite JSON number"):
            bind(manifest, payloads)

    def test_rehashed_bad_rows(self):
        for field, value in [
            ("split", "dev"),
            ("id", ""),
            ("text", ""),
            ("text", "\ud800"),
            ("items", {}),
            ("items", [{}] * 129),
        ]:
            invalid = {**row("new"), field: value}
            with self.subTest(field=field), self.assertRaises(ValueError):
                bind(*bundle(new=[invalid]))
        with self.assertRaises(ValueError):
            bind(*bundle(new=[row()]))
        with self.assertRaises(ValueError):
            bind(*bundle(), context=6)
        valid = row("new")
        valid["metadata_number"] = 1.25
        self.assertEqual(bind(*bundle(new=[valid])).records()[1]["metadata_number"], 1.25)

    def test_frame_controls(self):
        for field, value in [
            ("start", True),
            ("end", 8),
            ("start", 1),
            ("end", 1),
            ("predicate", ""),
            ("extra", "value"),
        ]:
            invalid = row("new")
            invalid["items"][0][field] = value
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                bind(*bundle(new=[invalid]))
        invalid = row("new")
        invalid["items"] *= 2
        with self.assertRaises(ValueError):
            bind(*bundle(new=[invalid]))
        negative = row("negative")
        negative["items"] = []
        self.assertEqual(bind(*bundle(new=[negative])).counts, (1, 1))


if __name__ == "__main__":
    unittest.main()
