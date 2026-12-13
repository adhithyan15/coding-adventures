"""Offline projection fixtures are synthetic envelopes, never trained artifacts."""

import copy
import hashlib
import json
import random
import unittest

from scalar_affine_vm_experiment.release_descriptor import build_release_descriptor, validate_release_descriptor


def compact(value):
    return json.dumps(value, ensure_ascii=True, separators=(",", ":"), allow_nan=False).encode()


def fixture():
    # Deliberately opaque payloads: this helper does not certify a VM run.
    files = dict.fromkeys(
        (
            "dataset.jsonl",
            "run-config.json",
            "graph.json",
            "resume-checkpoint.json",
            "instruction-trace.json",
            "vm-state.json",
            "inventory.json",
            "inference-input.json",
            "inference-output.json",
            "run_receipt.json",
        ),
        b"{}",
    )
    digest = lambda raw: hashlib.sha256(raw).hexdigest()
    inventory = {
        "format": "NN59-inventory-v1",
        "files": [{"name": n, "bytes": len(files[n]), "sha256": digest(files[n])} for n in ("graph.json", "vm-state.json")],
    }
    files["inventory.json"] = compact(inventory)
    context = {
        "format": "NN59-context-v1",
        "run_id": "fixture",
        "source_revision": "a" * 40,
        "source_files": [{"path": "fixture.py", "sha256": "0" * 64}],
        "runtime": "Python fixture",
        "packages": [{"name": "fixture", "version": "1"}],
        "platform": "fixture",
    }
    fields = [
        "format",
        "status",
        "run_id",
        "context",
        "context_sha256",
        "dataset_id",
        "dataset_sha256",
        "generator_id",
        "generator_source_sha256",
        "partition_ids",
        "config_sha256",
        "graph_sha256",
        "model_id",
        "parameter_ids",
        "sequence_id",
        "schedule_version",
        "epochs",
        "training_steps",
        "next_step",
        "instruction_trace_sha256",
        "instruction_count",
        "vm_executor_id",
        "vm_executor_source_sha256",
        "training_curve",
        "baseline",
        "train_metrics",
        "validation_metrics",
        "test_metrics",
        "checkpoint_sha256",
        "inference_bundle_inventory_sha256",
        "acceptance",
        "failure",
    ]
    receipt = dict.fromkeys(fields, None)
    receipt.update(
        format="NN59-receipt-v1",
        status="complete",
        run_id="fixture",
        context=context,
        context_sha256=digest(compact(context)),
        acceptance={"test_accuracy": 1.0, "minimum_accuracy_delta": 0.25, "passed": True},
    )
    for key, name in (
        ("dataset_sha256", "dataset.jsonl"),
        ("config_sha256", "run-config.json"),
        ("graph_sha256", "graph.json"),
        ("instruction_trace_sha256", "instruction-trace.json"),
        ("checkpoint_sha256", "resume-checkpoint.json"),
        ("inference_bundle_inventory_sha256", "inventory.json"),
    ):
        receipt[key] = digest(files[name])
    files["run_receipt.json"] = compact(receipt)
    options = {
        "source_revision": "a" * 40,
        "run_id": "fixture",
        "intended_use": "teaching",
        "limitations": "opaque test envelope",
        "evidence_url": "https://github.com/adhithyan15/coding-adventures/blob/" + "b" * 40 + "/evidence.json",
        "evidence_sha256": "c" * 64,
    }
    return files, options


class DescriptorTests(unittest.TestCase):
    def test_independent_exact_bytes_hash_and_no_mutation(self):
        files, options = fixture()
        before = copy.deepcopy((files, options))
        expected = {
            "format": "NN59-release-v1",
            "source_revision": "a" * 40,
            "run_id": "fixture",
            "tag": "nn59-affine-v1-" + "a" * 40 + "-fixture",
            "licenses": {"code_and_bundle": "MIT", "dataset": "CC0-1.0", "blog": "CC-BY-SA-4.0"},
            "assets": [{"name": name, "bytes": len(raw), "sha256": hashlib.sha256(raw).hexdigest()} for name, raw in sorted(files.items())],
            "intended_use": "teaching",
            "limitations": "opaque test envelope",
            "producer_evidence": {"url": options["evidence_url"], "sha256": "c" * 64},
        }
        wanted = compact(expected)
        actual = build_release_descriptor(files, **options)
        self.assertEqual(actual, wanted)
        self.assertEqual(hashlib.sha256(actual).digest(), hashlib.sha256(wanted).digest())
        self.assertIsNone(validate_release_descriptor(actual, files))
        self.assertEqual((files, options), before)

    def test_descriptor_malformed_matrix(self):
        files, opts = fixture()
        raw = build_release_descriptor(files, **opts)
        for bad in (
            raw + b" ",
            b"{}",
            b"[]",
            b"null",
            b"\xff",
            b"{" + b'"a":0,' * 33 + b'"a":0}',
            b'{"a":NaN}',
            b"[" * 7 + b"]" * 7,
            b"x" * 8193,
            bytearray(raw),
        ):
            with self.subTest(bad=str(bad)[:30]), self.assertRaises(ValueError):
                validate_release_descriptor(bad, files)
        doc = json.loads(raw)
        for key, value in (
            ("format", "other"),
            ("source_revision", "A" * 40),
            ("run_id", "../x"),
            ("tag", "other"),
            ("assets", []),
            ("intended_use", ""),
            ("limitations", "x" * 1025),
            ("producer_evidence", {}),
            ("licenses", {}),
        ):
            bad = copy.deepcopy(doc)
            bad[key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                validate_release_descriptor(compact(bad), files)
        for value in (True, 2.0, -1, 0, "2"):
            bad = copy.deepcopy(doc)
            bad["assets"][0]["bytes"] = value
            with self.subTest(size=value), self.assertRaises(ValueError):
                validate_release_descriptor(compact(bad), files)
        with self.assertRaises(ValueError):
            validate_release_descriptor(raw.replace(b'"format":', b'"extra":0,"format":'), files)
        with self.assertRaises(ValueError):
            validate_release_descriptor(raw.replace(b'"format":', b'"format":"duplicate","format":'), files)

    def test_files_and_receipt_inventory_crosslinks(self):
        files, opts = fixture()
        for name in list(files):
            bad = dict(files)
            del bad[name]
            with self.subTest(missing=name), self.assertRaises(ValueError):
                build_release_descriptor(bad, **opts)
        for name in ("../outside", "/absolute", "graph.json/other", "graph.json.bak"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                build_release_descriptor({**files, name: b"x"}, **opts)
        for value in (b"", b"x" * 4097, "bytes", bytearray(b"{}")):
            with self.subTest(value=str(value)[:20]), self.assertRaises(ValueError):
                build_release_descriptor({**files, "graph.json": value}, **opts)
        for key in (
            "checkpoint_sha256",
            "inference_bundle_inventory_sha256",
            "context_sha256",
            "graph_sha256",
            "dataset_sha256",
            "config_sha256",
            "instruction_trace_sha256",
            "run_id",
            "status",
            "format",
        ):
            bad = dict(files)
            receipt = json.loads(bad["run_receipt.json"])
            receipt[key] = "wrong"
            bad["run_receipt.json"] = compact(receipt)
            with self.subTest(receipt=key), self.assertRaises(ValueError):
                build_release_descriptor(bad, **opts)
        for which in ("bytes", "sha256", "name"):
            bad = dict(files)
            inv = json.loads(bad["inventory.json"])
            inv["files"][0][which] = False
            bad["inventory.json"] = compact(inv)
            receipt = json.loads(bad["run_receipt.json"])
            receipt["inference_bundle_inventory_sha256"] = hashlib.sha256(bad["inventory.json"]).hexdigest()
            bad["run_receipt.json"] = compact(receipt)
            with self.subTest(inventory=which), self.assertRaises(ValueError):
                build_release_descriptor(bad, **opts)

    def test_identity_url_types_and_seeded_fuzz(self):
        files, opts = fixture()
        for key, values in {
            "source_revision": [None, True, "x", "A" * 40],
            "run_id": [None, "", "../x", "x" * 33],
            "intended_use": [None, 1, "", "é" * 513],
            "limitations": [False],
            "evidence_sha256": [None, "0" * 63],
            "evidence_url": [
                None,
                "https://example.com/evidence",
                opts["evidence_url"] + "?x",
                opts["evidence_url"] + "/../x",
                opts["evidence_url"].replace("evidence.json", "%65vidence.json"),
            ],
        }.items():
            for value in values:
                with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                    build_release_descriptor(files, **{**opts, key: value})
        rng = random.Random(590059)
        for _ in range(128):
            run_id = "case-" + str(rng.randrange(100000))
            raw = build_release_descriptor(files, **opts)
            data = bytearray(raw)
            data[rng.randrange(len(data))] = 255
            with self.assertRaises(ValueError):
                validate_release_descriptor(bytes(data), files)
            other = dict(opts, run_id=run_id)
            with self.assertRaises(ValueError):
                build_release_descriptor(files, **other)

    def test_builder_rejects_metadata_before_serialization(self):
        from unittest.mock import patch

        files, opts = fixture()
        # Observe allocation boundary, not timing; invalid metadata must never
        # reach the serializer or hash the supplied payloads.
        for key, value in (("intended_use", "x" * 1025), ("limitations", "\ud800"), ("evidence_url", "x" * 10000)):
            with (
                self.subTest(key=key),
                patch("scalar_affine_vm_experiment.release_descriptor.compact_bytes", side_effect=AssertionError("serializer reached")),
                self.assertRaises(ValueError),
            ):
                build_release_descriptor(files, **{**opts, key: value})

    def test_parser_and_projection_boundaries(self):
        files, opts = fixture()
        build_release_descriptor(files, **opts)
        for bad in (
            b"}",
            b'"unterminated',
            b'{"x":' + b"9" * 5000 + b"}",
            b'{"x":Infinity}',
            b'{"x":1e999}',
            b'{"x":{"d":1,"d":2}}',
            b'"' + b"\\" * 3,
            None,
            False,
        ):
            with self.subTest(raw=str(bad)[:30]), self.assertRaises(ValueError):
                validate_release_descriptor(bad, files)
        for name, cap in {
            "dataset.jsonl": 4096,
            "run-config.json": 4096,
            "graph.json": 4096,
            "resume-checkpoint.json": 32768,
            "instruction-trace.json": 8192,
            "vm-state.json": 4096,
            "inventory.json": 4096,
            "inference-input.json": 4096,
            "inference-output.json": 4096,
            "run_receipt.json": 32768,
        }.items():
            with self.subTest(cap=name), self.assertRaises(ValueError):
                build_release_descriptor({**files, name: b"x" * (cap + 1)}, **opts)
        for badfiles in (None, [], {**files, "graph.json": False}):
            with self.assertRaises(ValueError):
                build_release_descriptor(badfiles, **opts)
        for text in ("x" * 1024, "é" * 512, 'quotes " and slash \\ and delimiters []{}'):
            built = build_release_descriptor(files, **{**opts, "intended_use": text})
            validate_release_descriptor(built, files)
        for field, value in (
            ("acceptance", {"test_accuracy": True, "minimum_accuracy_delta": 0.25, "passed": True}),
            ("acceptance", {"test_accuracy": 1.0, "minimum_accuracy_delta": 0.25, "passed": False}),
            ("failure", {}),
            ("context", {}),
        ):
            bad = dict(files)
            receipt = json.loads(bad["run_receipt.json"])
            receipt[field] = value
            bad["run_receipt.json"] = compact(receipt)
            with self.subTest(field=field), self.assertRaises(ValueError):
                build_release_descriptor(bad, **opts)
        for url in (
            opts["evidence_url"].replace("/evidence.json", "/"),
            opts["evidence_url"].replace("/evidence.json", "//" + "x"),
            opts["evidence_url"].replace("/evidence.json", "/x" + "a" * 128),
            opts["evidence_url"].replace("b" * 40, "b" * 39),
            opts["evidence_url"].replace("/evidence.json", "/x#fragment"),
        ):
            with self.subTest(url=url), self.assertRaises(ValueError):
                build_release_descriptor(files, **{**opts, "evidence_url": url})

    def test_cardinality_rejection_has_bounded_helper_allocation(self):
        import tracemalloc

        files, options = fixture()
        raw = build_release_descriptor(files, **options)  # Warm fixed metadata paths.
        # Caller storage is deliberately outside measurement. The probe cares
        # about bounded admission work, not any particular set/list algorithm.
        oversized = {str(index): b"x" for index in range(50_000)}
        for label, api in (
            ("build", lambda: build_release_descriptor(oversized, **options)),
            ("validate", lambda: validate_release_descriptor(raw, oversized)),
        ):
            with self.subTest(api=label):
                tracemalloc.start()
                try:
                    with self.assertRaises(ValueError):
                        api()
                    _, peak = tracemalloc.get_traced_memory()
                finally:
                    tracemalloc.stop()
                self.assertLess(peak, 262_144, f"helper admission allocated {peak} bytes")
        for size in (0, 9, 11):
            invalid = {str(index): b"x" for index in range(size)}
            with self.subTest(size=size), self.assertRaises(ValueError):
                build_release_descriptor(invalid, **options)
