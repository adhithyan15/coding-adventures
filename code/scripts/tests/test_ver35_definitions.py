"""Inventory structure is independent from producer honesty or effect coverage."""

from __future__ import annotations

import contextlib
import copy
import hashlib
import importlib.util
import io
import json
import runpy
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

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
        with patch.object(definitions, "MAX_DEFINITIONS", 1), self.assertRaises(definitions.InventoryError):
            self.capture()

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
        for setting in ("MAX_BYTES", "MAX_DEPTH", "MAX_NODES"):
            with patch.object(definitions, setting, 1), self.assertRaises(definitions.InventoryError):
                self.capture()

    def test_core_import_and_computation_acquire_no_host_backend(self):
        name = "ver35_definitions_pure_import"
        specification = importlib.util.spec_from_file_location(name, definitions.__file__)
        module = importlib.util.module_from_spec(specification)
        self.addCleanup(sys.modules.pop, name, None)
        sys.modules[name] = module
        with patch("pathlib.Path.resolve", side_effect=AssertionError("no host resolve")), patch(
            "os.open", side_effect=AssertionError("no file")
        ), patch("builtins.open", side_effect=AssertionError("no file")), patch("subprocess.Popen", side_effect=AssertionError("no process")):
            specification.loader.exec_module(module)
            self.assertEqual(module.decode_inventory(self.payload, profile="fixed-fixture").describe()["definition_count"], 32)

    def test_explicit_cli_emits_only_metadata_or_fixed_refusal(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "inventory.json"
            path.write_bytes(self.payload)
            args = ["--input", str(path), "--profile", "fixed-fixture"]
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                self.assertEqual(cli.main(args), 0)
            self.assertNotIn(directory, output.getvalue())
            self.assertNotIn('"definitions"', output.getvalue())
            path.write_bytes(b"inert-private-invalid-marker")
            output = io.StringIO()
            with contextlib.redirect_stdout(output):
                self.assertEqual(cli.main(args), 1)
            self.assertNotIn("inert-private", output.getvalue())
            self.assertNotIn(directory, output.getvalue())
            with patch.object(cli, "_read_identity", side_effect=AssertionError("profile before host read")), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(cli.main(["--input", str(path), "--profile", "unknown"]), 1)
            path.unlink()
            with patch.object(sys, "argv", [cli.__file__, *args]), contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as error:
                runpy.run_path(cli.__file__, run_name="__main__")
            self.assertEqual(error.exception.code, 1)


if __name__ == "__main__":
    unittest.main()
