"""Finite import policy controls over inert, fully schema-admitted packets."""

import copy
import dataclasses
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_extern_projection as data
import ver35_core_import_policy as policy


def fixture():
    value = data.fixture("core-alloc-v1")
    value["external_crates"][1]["name"] = "compiler_builtins"
    value["bindings"][0].update(declared_name="alloc", crate=3)
    value["bindings"][2].update(kind="external", crate=3)
    return value


class ImportPolicyTests(unittest.TestCase):
    def check(self, value=None):
        return policy.check_core_imports(data.encode(fixture() if value is None else value))

    def refuses(self, value):
        with self.assertRaises(policy.ImportPolicyError) as error:
            self.check(value)
        self.assertNotIn("private_crate", str(error.exception))

    def test_normal_baseline_and_alias_spelling_return_frozen_unqualified_metadata(self):
        value = fixture()
        value["bindings"][0]["alias"] = "std"
        before = copy.deepcopy(value)
        result = self.check(value)
        self.assertEqual(value, before)
        summary = result.describe()
        self.assertEqual(summary["declaration_count"], 4)
        self.assertEqual(summary["loaded_crate_count"], 3)
        self.assertEqual(summary["local_self_count"], 1)
        self.assertEqual(summary["unprojected_use_count"], 1)
        for key in ("capability_verdict", "eligibility"):
            self.assertEqual(summary[key], "not-evaluated")
        self.assertEqual(summary["producer_origin"], "not-authenticated")
        self.assertEqual(summary["dependency_completeness"], "not-established")
        self.assertNotIn("harmless", str(summary))
        with self.assertRaises(dataclasses.FrozenInstanceError):
            result.loaded_crate_count = 0

    def test_known_std_is_refused_even_aliased_or_loaded_but_unbound(self):
        value = fixture()
        value["external_crates"][1]["name"] = "std"
        # No binding references index2, so counting only explicit bindings
        # would miss this known loaded dependency.
        self.refuses(value)
        value["bindings"][0].update(declared_name="core", alias="benign", crate=2)
        self.refuses(value)

    def test_unresolved_unreviewed_duplicate_and_declared_std_refuse(self):
        value = fixture()
        value["bindings"][2].update(kind="unresolved", crate=None)
        self.refuses(value)
        for name in ("private_crate", "test", "proc_macro", "core"):
            value = fixture()
            value["external_crates"][1]["name"] = name
            self.refuses(value)
        value = fixture()
        value["bindings"][0].update(declared_name="std", alias="benign", crate=1)
        self.refuses(value)

    def test_invented_empty_snapshot_cannot_certify_purity_or_authentication(self):
        value = fixture()
        value["inventory"]["definitions"] = value["inventory"]["definitions"][:1]
        value["bindings"] = []
        value["external_crates"] = []
        result = self.check(value).describe()
        self.assertEqual(result["declaration_count"], 0)
        self.assertEqual(result["loaded_crate_count"], 0)
        self.assertEqual(result["observation"], "known-import-obligations-satisfied-data-only")
        self.assertEqual(result["semantic_completeness"], "not-established")
        self.assertEqual(result["capability_verdict"], "not-evaluated")

    def test_full_receiver_and_closed_context_run_before_policy(self):
        for payload in (None, {}, [], bytearray(data.encode(fixture())), b"{}\n", b"x" * (512 * 1024 + 1)):
            with self.assertRaises(policy.ImportPolicyError):
                policy.check_core_imports(payload)
        self.refuses(data.fixture())
        value = fixture()
        value["bindings"] = value["bindings"][:-1]
        self.refuses(value)
        value = fixture()
        value["bindings"][0]["crate"] = 999
        self.refuses(value)
        value = fixture()
        value["external_crates"][0]["stable_crate_id"] = "0" * 15
        self.refuses(value)

    def test_closed_byte_api_has_no_backend_or_allowlist_override(self):
        class Trap:
            def __len__(self):
                raise AssertionError("caller length callback")

            def __bytes__(self):
                raise AssertionError("caller bytes callback")

        raw = data.encode(fixture())
        for value in (Trap(), memoryview(raw), True):
            with self.assertRaisesRegex(policy.ImportPolicyError, "^core import projection data is unsupported$"):
                policy.check_core_imports(value)
        for key in ("provider", "backend", "parser", "source", "profile", "allowlist", "max_bytes"):
            with self.assertRaises(TypeError):
                policy.check_core_imports(raw, **{key: object()})


if __name__ == "__main__":
    unittest.main()
