"""A byte store has no Python objects to accidentally retain across a restart."""

import json
import unittest
from dataclasses import replace
from hashlib import sha256

from test_loop import IDENTITY, PLAN, POLICY, MemoryJournal, NumericSession

from medical_training_loop import run
from medical_training_loop.journal import BlobJournal, decode_bundle, encode_bundle


def fixture():
    j = MemoryJournal()
    run(PLAN, IDENTITY, POLICY, NumericSession(), j)
    return j.saved[-1]


def with_metadata(bundle, metadata):
    result = dict(bundle)
    result["metadata.json"] = (
        metadata if isinstance(metadata, bytes) else json.dumps(metadata).encode()
    )
    receipt = json.loads(result["COMPLETE.json"])
    receipt["parts"]["metadata.json"] = {
        "bytes": len(result["metadata.json"]),
        "sha256": sha256(result["metadata.json"]).hexdigest(),
    }
    result["COMPLETE.json"] = json.dumps(receipt).encode()
    return result


class JournalTests(unittest.TestCase):
    def test_actual_controller_resumes_from_only_serialized_bytes(self):
        stored = []

        def publish(bundle):
            stored.append({name: bytes(raw) for name, raw in bundle.items()})

        journal = BlobJournal(lambda: stored[-1] if stored else None, publish)
        with self.assertRaises(RuntimeError):
            run(PLAN, IDENTITY, POLICY, NumericSession(fail=3), journal)
        self.assertEqual(journal.latest().step, 2)
        resumed = NumericSession()
        result = run(PLAN, IDENTITY, POLICY, resumed, journal)
        whole = NumericSession()
        full = run(PLAN, IDENTITY, POLICY, whole, MemoryJournal())
        self.assertEqual(result, full)
        self.assertEqual(resumed.capture(), whole.capture())
        self.assertEqual(decode_bundle(stored[-1]), fixture())
        immutable = encode_bundle(fixture())
        with self.assertRaises(TypeError):
            immutable["extra"] = b"payload"

    def test_partial_corrupt_or_extra_parts_never_fall_back(self):
        bundle = dict(encode_bundle(fixture()))
        for changed in [
            {k: v for k, v in bundle.items() if k != "optimizer.bin"},
            {**bundle, "extra": b"bad"},
            {**bundle, "model.bin": b"changed"},
            {**bundle, "rng.bin": "bytes required"},
            {**bundle, "COMPLETE.json": b" " * 4097},
        ]:
            with self.assertRaises(ValueError):
                decode_bundle(changed)
        for receipt in [
            {"format": "future", "parts": {}},
            {"format": "medical-training-bundle/1", "parts": {}},
            {
                "format": "medical-training-bundle/1",
                "parts": json.loads(bundle["COMPLETE.json"])["parts"],
                "extra": 1,
            },
        ]:
            with self.assertRaises(ValueError):
                decode_bundle({**bundle, "COMPLETE.json": json.dumps(receipt).encode()})
        for wrong in [True, -1, "size"]:
            receipt = json.loads(bundle["COMPLETE.json"])
            receipt["parts"]["rng.bin"]["bytes"] = wrong
            with self.assertRaises(ValueError):
                decode_bundle({**bundle, "COMPLETE.json": json.dumps(receipt).encode()})

    def test_hostile_json_and_changed_metadata_are_rejected(self):
        bundle = encode_bundle(fixture())
        for raw in [
            b"\xff",
            b"{",
            b'{"step":1,"step":2}',
            b"NaN",
            b"[" * 2000 + b"0" + b"]" * 2000,
        ]:
            with self.assertRaises(ValueError):
                decode_bundle(with_metadata(bundle, raw))
        meta = json.loads(bundle["metadata.json"])
        variants = [
            {**meta, "extra": 1},
            {**meta, "step": True},
            {**meta, "binding": "bad"},
            {**meta, "observations": {}},
            {**meta, "observations": meta["observations"][::-1]},
        ]
        for changed in variants:
            with self.assertRaises(ValueError):
                decode_bundle(with_metadata(bundle, changed))
        for field, value in [
            ("threshold", float("inf")),
            ("score", []),
            ("gates", []),
            ("gates", [["bad-name", True]]),
            ("gates", [["ok", 1]]),
            ("gates", [["ok", True], ["ok", True]]),
        ]:
            changed = json.loads(bundle["metadata.json"])
            changed["observations"][0]["candidates"][0][field] = value
            with self.assertRaises(ValueError):
                decode_bundle(with_metadata(bundle, changed))
        changed = json.loads(bundle["metadata.json"])
        changed["observations"][0]["candidates"][1]["threshold"] = 0.0
        with self.assertRaises(ValueError):
            decode_bundle(with_metadata(bundle, changed))
        changed = json.loads(bundle["metadata.json"])
        changed["observations"][0]["candidates"][0]["score"] = [0.99]
        with self.assertRaises(ValueError):
            decode_bundle(with_metadata(bundle, changed))

    def test_bad_bindings_invalid_objects_and_storage_failures_propagate(self):
        for r, p in [(None, lambda x: None), (lambda: None, None)]:
            with self.assertRaises(ValueError):
                BlobJournal(r, p)
        for value in [
            "checkpoint",
            replace(fixture(), observations=[]),
            replace(fixture(), state_hash="bad"),
        ]:
            with self.assertRaises(ValueError):
                encode_bundle(value)

        def fail(bundle=None):
            raise OSError("storage unavailable")

        with self.assertRaises(OSError):
            BlobJournal(fail, fail).latest()
        with self.assertRaises(OSError):
            BlobJournal(lambda: None, fail).commit(fixture())
        self.assertIsNone(BlobJournal(lambda: None, fail).latest())


class EncodingBoundaryTests(unittest.TestCase):
    def test_input_object_sizes_and_nonjson_values_are_validated_before_serialization(self):
        cp = fixture()
        first = cp.observations[0]
        original = first.candidates[0]
        for candidate in [
            replace(original, score=(object(),)),
            replace(original, score=[0.8]),
            replace(original, gates=(("ok", 1),)),
            replace(original, threshold=True),
            replace(original, gates=(("ok", True),) * 33),
        ]:
            changed = replace(first, candidates=(candidate,))
            with self.assertRaises(ValueError):
                encode_bundle(replace(cp, observations=(changed,)))
        for changed in [
            replace(cp, step=True),
            replace(cp, binding=object()),
            replace(cp, observations=(replace(first, step=0),)),
        ]:
            with self.assertRaises(ValueError):
                encode_bundle(changed)
