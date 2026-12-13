"""Complete ordered categories never certify effects or authenticate a source."""

from __future__ import annotations

import copy
import dataclasses
import importlib.util
import json
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_ver35_callee_import_context as data
import ver35_mir_statements as statements
from test_ver35_mir_projection import encode

# Independently transcribed from pinned rustc MIR syntax, rather than building
# the positive fixture from the receiver's own allowlist. An omitted/renamed
# compiler variant must break this contract even if all receiver branches run.
EXPECTED_KINDS = {"assign", "fake-read", "set-discriminant", "storage-live", "storage-dead", "place-mention", "ascribe-user-type",
                  "coverage", "intrinsic", "const-eval-counter", "nop", "backward-incompatible-drop-hint"}
EXPECTED_RVALUES = {"use", "repeat", "ref", "thread-local-ref", "raw-ptr", "cast", "binary-op", "unary-op", "discriminant",
                    "aggregate", "copy-for-deref", "wrap-unsafe-binder", "reborrow"}
EXPECTED_INTRINSICS = {"assume", "copy-non-overlapping"}


def fixture():
    nested = data.fixture()
    # All twelve statement variants, thirteen assignment forms and both
    # intrinsic forms appear in a complete, internally valid synthetic block.
    rows = [{"index": 0, "kind": kind, "rvalue": None, "intrinsic": None,
             "local": 1 if kind in {"storage-live", "storage-dead"} else None}
            for kind in sorted(EXPECTED_KINDS-{"assign", "intrinsic"})]
    rows += [{"index": 0, "kind": "assign", "rvalue": kind, "intrinsic": None, "local": None} for kind in sorted(EXPECTED_RVALUES)]
    rows += [{"index": 0, "kind": "intrinsic", "rvalue": None, "intrinsic": kind, "local": None} for kind in sorted(EXPECTED_INTRINSICS)]
    for index, row in enumerate(rows):
        row["index"] = index
    bodies = []
    for body in nested["callees"]["mir"]["bodies"]:
        blocks = []
        for block in body["blocks"]:
            selected = copy.deepcopy(rows) if not bodies and not blocks else []
            block["statement_count"] = len(selected)
            blocks.append({"index": block["index"], "statements": selected})
        bodies.append({"owner": body["owner"], "local_count": 2, "blocks": blocks})
    return statements.CONTEXT | {"context": nested, "bodies": bodies}


def grow_bodies(value, count):
    nested = value["context"]
    mir = nested["callees"]["mir"]
    inventory = mir["inventory"]["definitions"]
    while len(mir["bodies"]) < count:
        owner = len(inventory)
        inventory.append({"index": owner, "kind": "function", "parent": 0, "payload": {}})
        mir["bodies"].append(copy.deepcopy(mir["bodies"][0]) | {"owner": owner})
        value["bodies"].append(copy.deepcopy(value["bodies"][0]) | {"owner": owner})
    nested["extern_projection"]["inventory"] = copy.deepcopy(mir["inventory"])


class StatementTests(unittest.TestCase):
    def setUp(self):
        self.value = fixture()

    def check(self, value=None):
        return statements.decode_statements(encode(self.value if value is None else value))

    def refuse(self, value, message=None):
        with self.assertRaisesRegex(statements.StatementError, ".*" if message is None else message) as error:
            self.check(value)
        self.assertNotIn("private_marker", str(error.exception))

    def test_all_categories_remain_immutable_partial_data_with_exact_nested_identity(self):
        before = copy.deepcopy(self.value)
        result = self.check()
        self.assertEqual(before, self.value)
        self.assertEqual(result.canonical, encode(before))
        description = result.describe()
        self.assertEqual(description["statement_count"], 25)
        self.assertEqual(set(description["statement_categories"]), EXPECTED_KINDS)
        self.assertEqual(set(description["rvalue_categories"]), EXPECTED_RVALUES)
        self.assertEqual(set(description["intrinsic_categories"]), EXPECTED_INTRINSICS)
        self.assertTrue(all(count > 0 for count in description["statement_categories"].values()))
        self.assertEqual(set(description["rvalue_categories"].values()), {1})
        self.assertEqual(set(description["intrinsic_categories"].values()), {1})
        self.assertEqual(result.context.canonical, encode(before["context"]))
        self.assertEqual(description["context"]["identity"], result.context.describe()["identity"])
        self.assertEqual(description["statement_effects"], "not-analyzed")
        self.assertEqual(description["producer_origin"], "not-authenticated")
        self.assertEqual(description["same_execution"], "not-established")
        for key in ("capability_verdict", "eligibility"):
            self.assertEqual(description[key], "not-evaluated")
        for target, field in ((result, "canonical"), (result.bodies[0], "owner"), (result.bodies[0].blocks[0], "index"),
                              (result.bodies[0].blocks[0].statements[0], "kind")):
            with self.assertRaises(dataclasses.FrozenInstanceError):
                setattr(target, field, None)

    def test_zero_rows_and_even_empty_invented_context_never_become_effect_evidence(self):
        for body, nested in zip(self.value["bodies"], self.value["context"]["callees"]["mir"]["bodies"], strict=True):
            for block, expected in zip(body["blocks"], nested["blocks"], strict=True):
                block["statements"] = []
                expected["statement_count"] = 0
        self.assertEqual(self.check().describe()["statement_count"], 0)
        # Retain the original unavailable function partition; a completely
        # absent body table cannot silently omit function owners.
        self.value["bodies"] = []
        mir = self.value["context"]["callees"]["mir"]
        mir["bodies"] = []
        mir["unavailable_functions"] = sorted(row["index"] for row in mir["inventory"]["definitions"]
                                               if row["kind"] in ("function", "associated_function"))
        mir["external_crates"] = []
        self.value["context"]["callees"]["definitions"] = []
        result = self.check().describe()
        self.assertEqual(result["body_count"], 0)
        self.assertEqual(result["context"]["callees"]["external_definition_count"], 0)
        self.assertEqual(result["eligibility"], "not-evaluated")

    def test_exact_body_block_and_row_coverage_refuses_absent_extra_reordered_and_wrong_owners(self):
        for mode in ("body-type", "body-missing", "body-extra", "body-order", "owner", "block-type", "block-missing", "block-extra",
                     "block-order", "rows-type", "rows-missing", "rows-extra", "row-order"):
            value = copy.deepcopy(self.value)
            body, block = value["bodies"][0], value["bodies"][0]["blocks"][0]
            if mode == "body-type":
                value["bodies"] = {}
            elif mode == "body-missing":
                value["bodies"].pop()
            elif mode == "body-extra":
                value["bodies"].append(copy.deepcopy(body))
            elif mode == "body-order":
                value["bodies"].reverse()
            elif mode == "owner":
                body["owner"] = 0
            elif mode == "block-type":
                body["blocks"] = {}
            elif mode == "block-missing":
                body["blocks"].pop()
            elif mode == "block-extra":
                body["blocks"].append(copy.deepcopy(block))
            elif mode == "block-order":
                body["blocks"].reverse()
            elif mode == "rows-type":
                block["statements"] = {}
            elif mode == "rows-missing":
                block["statements"].pop()
            elif mode == "rows-extra":
                block["statements"].append(copy.deepcopy(block["statements"][0]))
            else:
                block["statements"].reverse()
            with self.subTest(mode=mode):
                # Nested bytes are independently valid in every omission case.
                statements.context.decode_context(encode(value["context"]))
                self.refuse(value)

    def test_independently_valid_nested_count_drift_cannot_clear_missing_rows(self):
        value = copy.deepcopy(self.value)
        value["context"]["callees"]["mir"]["bodies"][0]["blocks"][1]["statement_count"] = 1
        statements.context.decode_context(encode(value["context"]))
        self.refuse(value, "row coverage")
        value = copy.deepcopy(self.value)
        value["context"]["extern_projection"]["external_crates"][0]["stable_crate_id"] = "private_marker"
        self.refuse(value, "nested context")

    def test_every_record_has_exact_fields_and_fixed_context_has_no_verdict_override(self):
        for path in ((), ("bodies", 0), ("bodies", 0, "blocks", 0), ("bodies", 0, "blocks", 0, "statements", 0)):
            for mode in ("missing", "extra", "type"):
                value = copy.deepcopy(self.value)
                target = value
                for key in path:
                    target = target[key]
                if mode == "missing":
                    target.pop(next(iter(target)))
                elif mode == "extra":
                    target["private_marker"] = True
                elif path:
                    parent = value
                    for key in path[:-1]:
                        parent = parent[key]
                    parent[path[-1]] = []
                else:
                    value = []
                with self.subTest(path=path, mode=mode):
                    self.refuse(value)
        for key in statements.CONTEXT:
            for replacement in ("private_marker", True):
                value = copy.deepcopy(self.value)
                value[key] = replacement
                self.refuse(value, "fixed context")

    def test_statement_rvalue_intrinsic_and_storage_shapes_refuse_confusion(self):
        first = self.value["bodies"][0]["blocks"][0]["statements"]
        variants = [("assign", "rvalue", wrong) for wrong in (None, [], "private_marker")]
        variants += [("intrinsic", "intrinsic", wrong) for wrong in (None, [], "private_marker")]
        variants += [("nop", key, wrong) for key, wrong in (("rvalue", "use"), ("intrinsic", "assume"), ("local", 0))]
        variants += [("storage-live", "local", wrong) for wrong in (None, True, -1, 2)]
        variants += [("nop", "kind", wrong) for wrong in (None, [], "private_marker")]
        for kind, field, wrong in variants:
            value = copy.deepcopy(self.value)
            index = next(index for index, row in enumerate(first) if row["kind"] == kind)
            value["bodies"][0]["blocks"][0]["statements"][index][field] = wrong
            with self.subTest(kind=kind, field=field, wrong=wrong):
                self.refuse(value)

    def test_integer_and_scoped_local_limits_reject_booleans_negative_and_wide_values(self):
        for path, maximum in ((("bodies", 0, "owner"), 2**32-1), (("bodies", 0, "local_count"), statements.MAX_LOCALS),
                              (("bodies", 0, "blocks", 0, "index"), 9),
                              (("bodies", 0, "blocks", 0, "statements", 0, "index"), statements.MAX_STATEMENTS-1)):
            for wrong in (True, -1, maximum+1, "0"):
                value = copy.deepcopy(self.value)
                parent = value
                for key in path[:-1]:
                    parent = parent[key]
                parent[path[-1]] = wrong
                with self.subTest(path=path, wrong=wrong):
                    self.refuse(value)
        value = copy.deepcopy(self.value)
        value["bodies"][0]["local_count"] = 0
        self.refuse(value, "local declarations")
        self.value["bodies"][0]["local_count"] = statements.MAX_LOCALS
        self.check()

    def test_aggregate_local_budget_is_independent_of_valid_nested_context(self):
        grow_bodies(self.value, 16)
        for body in self.value["bodies"]:
            body["local_count"] = statements.MAX_LOCALS
        self.assertEqual(self.check().describe()["local_declaration_count"], statements.MAX_TOTAL_LOCALS)
        grow_bodies(self.value, 17)
        statements.context.decode_context(encode(self.value["context"]))
        self.refuse(self.value, "local declarations")

    def test_private_aggregate_defense_remains_even_if_nested_count_validation_is_disabled(self):
        # The public wire/node cap is tighter for these large records. Directly
        # exercise the actual aggregate guard using a disabled nested premise;
        # this is not a claim that the oversized packet passes public parsing.
        nested = self.check().context.callees.mir
        row = {"index": 0, "kind": "nop", "rvalue": None, "intrinsic": None, "local": None}
        records = [{"owner": body.owner, "local_count": 1,
                    "blocks": [{"index": block.index, "statements": []} for block in body.blocks]} for body in nested.bodies]
        records[0]["blocks"][0]["statements"] = [row | {"index": index} for index in range(statements.MAX_STATEMENTS)]
        records[1]["blocks"][0]["statements"] = [row]
        first = dataclasses.replace(nested.bodies[0], blocks=(dataclasses.replace(nested.bodies[0].blocks[0], statement_count=statements.MAX_STATEMENTS),
                                                           *[dataclasses.replace(block, statement_count=0) for block in nested.bodies[0].blocks[1:]]))
        second = dataclasses.replace(nested.bodies[1], blocks=(dataclasses.replace(nested.bodies[1].blocks[0], statement_count=1),))
        with self.assertRaisesRegex(statements.StatementError, "aggregate"):
            statements._bodies(records, dataclasses.replace(nested, bodies=(first, second)))

    def test_strict_wire_canonical_duplicate_depth_size_and_node_budgets(self):
        raw = encode(self.value)
        for payload in (raw[:-1], raw+b" ", json.dumps(self.value, indent=2).encode()+b"\n", b'{}\n',
                        b'{"private_marker":1,"private_marker":2}\n', b'x'*(statements.MAX_BYTES+1),
                        b'['*21+b'0'+b']'*21, b'['+b'0,'*100000+b'0]', None, {}, bytearray(raw)):
            with self.subTest(length=len(payload) if hasattr(payload, "__len__") else None), self.assertRaises(statements.StatementError):
                statements.decode_statements(payload)
        # The inner combined context has its own tighter depth/node/size caps.
        with patch.object(statements.context, "decode_context", side_effect=statements.context.CalleeContextError("private_marker")):
            self.refuse(self.value, "nested context")

    def test_cold_pure_import_and_decode_acquire_no_ambient_backend(self):
        name = "ver35_statement_pure_test"
        spec = importlib.util.spec_from_file_location(name, statements.__file__)
        module = importlib.util.module_from_spec(spec)
        sys.modules[name] = module
        self.addCleanup(sys.modules.pop, name, None)
        raw = encode(self.value)
        with patch("builtins.open", side_effect=AssertionError("no file")), patch("pathlib.Path.resolve", side_effect=AssertionError("no resolution")), patch(
            "os.open", side_effect=AssertionError("no file")
        ), patch("subprocess.Popen", side_effect=AssertionError("no process")), patch("socket.socket", side_effect=AssertionError("no network")):
            spec.loader.exec_module(module)
            self.assertEqual(module.decode_statements(raw).describe()["eligibility"], "not-evaluated")
        with self.assertRaises(TypeError):
            statements.decode_statements(raw, profile="other")


if __name__ == "__main__":
    unittest.main()
