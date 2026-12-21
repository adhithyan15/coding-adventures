"""Inventory structure is independent from producer honesty or effect coverage."""

from __future__ import annotations

import copy
import hashlib
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_definitions as definitions
import ver35_definitions_cli as cli

SIMPLE = ("module", "struct", "union", "enum", "variant", "trait", "type_alias", "foreign_type", "trait_alias",
          "associated_type", "type_parameter", "function", "const", "const_parameter", "associated_function",
          "associated_const", "extern_crate", "use", "foreign_module", "anonymous_const", "opaque_type", "field",
          "lifetime_parameter", "global_asm", "closure", "synthetic_coroutine_body")


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True, allow_nan=False).encode() + b"\n"


def fixture():
    rows = [{"index": 0, "kind": "module", "parent": None, "payload": {}}]
    for kind in SIMPLE[1:]:
        rows.append({"index": len(rows), "kind": kind, "parent": 0, "payload": {}})
    for owner in ("struct", "variant"):
        for form in ("function", "constant"):
            rows.append({"index": len(rows), "kind": "constructor", "parent": 0, "payload": {"owner": owner, "form": form}})
    for trait_impl in (False, True):
        rows.append({"index": len(rows), "kind": "impl", "parent": 0, "payload": {"trait_impl": trait_impl}})
    return {"schema": "ver35-local-definitions-v1", "scope": "compiler-local-definitions-after-analysis",
            "compiler_commit": "0ef1bc386059596dada8fb65b50425aab2ea637a", "crate_name": "ver35_definition_fixture",
            "edition": "2021", "target": "x86_64-unknown-linux-gnu", "eligibility": "not-evaluated",
            "capability_verdict": "not-evaluated", "semantic_completeness": "not-established", "definitions": rows}


class DefinitionsTests(unittest.TestCase):
    def setUp(self):
        self.record = fixture()
        self.payload = canonical(self.record)

    def capture(self, payload=None, profile="fixed-fixture"):
        return definitions.decode_inventory(self.payload if payload is None else payload, profile=profile)

    def test_closed_kinds_payloads_and_frozen_canonical_bytes(self):
        captured = self.capture()
        self.assertEqual(len(captured.definitions), 32)
        self.assertEqual({node.kind for node in captured.definitions}, set(SIMPLE) | {"constructor", "impl"})
        self.assertEqual(captured.canonical, self.payload)
        self.assertEqual(captured.describe()["identity"], {"sha256": hashlib.sha256(self.payload).hexdigest(), "length": len(self.payload)})
        self.assertEqual(captured.describe()["kind_counts"]["constructor"], 4)
        with self.assertRaises(AttributeError):
            captured.definitions[0].index = 1
        with self.assertRaises(AttributeError):
            captured.canonical = b"not immutable"
        self.record["definitions"][1]["kind"] = "different"
        self.assertEqual(captured.definitions[1].kind, "struct")

    def test_structurally_plausible_forgery_never_becomes_semantic_authority(self):
        self.record["definitions"] = self.record["definitions"][:1]
        captured = self.capture(canonical(self.record))
        report = captured.describe()
        self.assertEqual(report["definition_count"], 1)
        self.assertEqual(report["eligibility"], "not-evaluated")
        self.assertEqual(report["capability_verdict"], "not-evaluated")
        self.assertEqual(report["semantic_completeness"], "not-established")
        self.assertEqual(report["source_binding"], "not-established")
        self.assertEqual(report["scope"], "structural-data-only")

    def test_external_context_profiles_and_qualification_states_are_closed(self):
        for key, value in (("schema", "other"), ("scope", "other"), ("compiler_commit", "a" * 40),
                           ("crate_name", "wasm_leb128"), ("edition", "2024"), ("target", "other"),
                           ("eligibility", "ready"), ("capability_verdict", "passed"),
                           ("semantic_completeness", "complete"), ("approval", True)):
            with self.subTest(key=key), self.assertRaises(definitions.InventoryError):
                self.capture(canonical(self.record | {key: value}))
        installed = self.record | {"crate_name": "wasm_leb128"}
        self.assertEqual(self.capture(canonical(installed), profile="installed-codec").profile, "installed-codec")
        for profile in (None, [], "unknown"):
            with self.assertRaises(definitions.InventoryError):
                self.capture(profile=profile)

    def test_root_contiguous_indices_and_rooted_acyclic_parents_are_required(self):
        for index, change in ((0, {"kind": "function"}), (0, {"parent": 0}), (0, {"index": True}),
                              (1, {"index": 0}), (1, {"index": 2}), (1, {"parent": None}), (1, {"parent": True}),
                              (1, {"parent": 1}), (1, {"parent": -1}), (1, {"extra": True}), (1, {"index": "1"})):
            value = copy.deepcopy(self.record)
            value["definitions"][index].update(change)
            with self.subTest(change=change), self.assertRaises(definitions.InventoryError):
                self.capture(canonical(value))
        for value in (None, {}, [], [None]):
            with self.assertRaises(definitions.InventoryError):
                self.capture(canonical(self.record | {"definitions": value}))
        self.assertEqual(definitions.MAX_DEFINITIONS, 4096)
        for profile, crate in (("fixed-fixture", "ver35_definition_fixture"), ("installed-codec", "wasm_leb128")):
            value = copy.deepcopy(self.record)
            value["crate_name"] = crate
            value["definitions"] = value["definitions"][:1]+[
                {"index": index, "kind": "function", "parent": 0, "payload": {}} for index in range(1, 4096)]
            raw = canonical(value)
            self.assertLess(len(raw), 512*1024)
            result = self.capture(raw, profile=profile)
            self.assertEqual(tuple(row.index for row in result.definitions), tuple(range(4096)))
            self.assertEqual(result.canonical, raw)
            self.assertEqual(result.describe()["eligibility"], "not-evaluated")
            value["definitions"].append({"index": 4096, "kind": "function", "parent": 0, "payload": {}})
            self.assertLess(len(canonical(value)), 512*1024)
            with self.assertRaisesRegex(definitions.InventoryError, "^definition inventory entry count is unsupported$"):
                self.capture(canonical(value), profile=profile)

    def test_unknown_and_unsupported_kinds_and_payloads_never_fall_back(self):
        changes = [{"kind": kind} for kind in ("static", "macro", "test_binder_constraints", "future_kind", None, {})]
        changes += [{"payload": None}, {"payload": {"approved": True}},
                    {"kind": "constructor", "payload": {"owner": "tuple", "form": "function"}},
                    {"kind": "constructor", "payload": {"owner": "struct", "form": {}}},
                    {"kind": "constructor", "payload": {"owner": "variant"}},
                    {"kind": "impl", "payload": {"trait_impl": 1}}]
        for change in changes:
            value = copy.deepcopy(self.record)
            value["definitions"][1].update(change)
            with self.subTest(change=change), self.assertRaises(definitions.InventoryError):
                self.capture(canonical(value))

    def test_noncanonical_spellings_and_duplicate_fields_refuse(self):
        for payload in (self.payload[:-1], self.payload + b"\n", b"\xef\xbb\xbf" + self.payload,
                        self.payload.replace(b'"parent":0', b'"parent":-0', 1),
                        self.payload.replace(b'"module"', b'"\\u006dodule"', 1),
                        json.dumps(self.record).encode() + b"\n",
                        self.payload.replace(b'"schema":', b'"schema":"other","schema":', 1)):
            with self.subTest(payload=payload[:30]), self.assertRaises(definitions.InventoryError):
                self.capture(payload)

    def test_json_bytes_and_structural_budgets_fail_before_acceptance(self):
        for payload in (b"", b"\xff", b"[" * 9 + b"]" * 9, b'{"n":NaN}', b'{"n":1e999}', b'{"n":1.0}', b"null", bytearray(self.payload)):
            with self.subTest(payload=repr(payload)[:30]), self.assertRaises(definitions.InventoryError):
                self.capture(payload)
        self.assertEqual((definitions.MAX_BYTES, definitions.MAX_DEPTH, definitions.MAX_NODES), (512*1024, 8, 65536))
        depth = b"["*8+b"0"+b"]"*8
        nodes = b"["+b",".join([b"0"]*65536)+b"]"
        for at_cap, over in ((depth, b"["+depth+b"]"), (nodes, nodes[:-1]+b",0]")):
            self.assertLess(len(over), 512*1024)
            with self.assertRaisesRegex(definitions.InventoryError, "^definition inventory fields are unsupported$"):
                self.capture(at_cap)
            with self.assertRaisesRegex(definitions.InventoryError, "^definition inventory JSON refused$"):
                self.capture(over)
        padded = self.payload[:-1]+b" "*(512*1024-len(self.payload))+b"\n"
        self.assertEqual(len(padded), 512*1024)
        with self.assertRaisesRegex(definitions.InventoryError, "^definition inventory encoding is noncanonical$"):
            self.capture(padded)
        with self.assertRaisesRegex(definitions.InventoryError, "^definition inventory JSON refused$"):
            self.capture(padded+b" ")

    def test_closed_byte_api_has_no_provider_hooks_or_object_callbacks(self):
        class Trap:
            def __len__(self):
                raise AssertionError("caller length callback")

            def __bytes__(self):
                raise AssertionError("caller bytes callback")

        for value in (Trap(), memoryview(self.payload), True):
            with self.assertRaisesRegex(definitions.InventoryError, "^definition inventory JSON refused$"):
                definitions.decode_inventory(value, profile="fixed-fixture")
        for key in ("provider", "backend", "parser", "source", "environment", "max_bytes", "max_definitions"):
            with self.assertRaises(TypeError):
                definitions.decode_inventory(self.payload, profile="fixed-fixture", **{key: object()})

    def test_explicit_cli_emits_only_metadata_or_fixed_refusal(self):
        # Explicit fixed child argv exercises the actual entrypoint without
        # replacing process-global streams, sys.argv or another module's reader.
        with tempfile.TemporaryDirectory(dir=Path(__file__).resolve().parent) as directory:
            path = Path(directory) / "inventory.json"
            path.write_bytes(self.payload)
            args = ["--input", str(path), "--profile", "fixed-fixture"]

            def invoke(arguments):
                result = subprocess.run([sys.executable, "-I", "-S", "-B", cli.__file__, *arguments],
                                        cwd=directory, capture_output=True, timeout=10, check=False)
                self.assertEqual(result.stderr, b"")
                self.assertLessEqual(len(result.stdout), 4096)
                self.assertNotIn(directory.encode(), result.stdout)
                self.assertNotIn(b'"definitions"', result.stdout)
                self.assertNotIn(b"inert-private", result.stdout)
                return result.returncode, json.loads(result.stdout)

            status, report = invoke(args)
            self.assertEqual(status, 0)
            self.assertEqual(report["definition_count"], 32)
            self.assertEqual(report["eligibility"], "not-evaluated")
            path.write_bytes(b"inert-private-invalid-marker")
            status, report = invoke(args)
            self.assertEqual(status, 1)
            self.assertEqual(report["reason"], "definition inventory JSON refused")
            absent = Path(directory)/"absent.json"
            status, report = invoke(["--input", str(absent), "--profile", "unknown"])
            self.assertEqual(status, 1)
            self.assertEqual(report["reason"], "expected inventory profile is unsupported")
            path.write_bytes(b"x"*(512*1024+1))
            status, report = invoke(args)
            self.assertEqual(status, 1)
            self.assertEqual(report["reason"], "definition inventory input refused")
            status, report = invoke(["--input", directory, "--profile", "fixed-fixture"])
            self.assertEqual(status, 1)
            self.assertEqual(report["reason"], "definition inventory input refused")
            path.unlink()
            status, report = invoke(args)
            self.assertEqual(status, 1)
            self.assertEqual(report["reason"], "definition inventory input refused")


if __name__ == "__main__":
    unittest.main()
