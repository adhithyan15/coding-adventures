"""Frozen public-output controls for NN59 command trace completeness.

The a70 bytes are validation fixtures, not fresh producer evidence. The
capture callback below counts calls and returns only those pinned bytes.
"""

import base64
import copy
import hashlib
import json
import unittest
from pathlib import Path

from scalar_affine_vm_experiment.lifecycle import ContractError, compact_bytes
from scalar_affine_vm_experiment.producer_qualification import run_local_producer_output_check

FIXTURE = Path(__file__).parent / "fixtures/local-output-capture-a70.json"
FIXTURE_SHA256 = "37597e367f4ec5d0ca6fd08992a61691e51b44dff8b01ac7e8230899336c7ea8"


def frozen_capture():
    raw = FIXTURE.read_bytes()
    if hashlib.sha256(raw).hexdigest() != FIXTURE_SHA256:
        raise AssertionError("a70 frozen output fixture identity changed")
    envelope = json.loads(raw)
    plan = json.loads(base64.b64decode(envelope["plan_b64"], validate=True))
    actual = (
        base64.b64decode(envelope["observation_b64"], validate=True),
        {name: base64.b64decode(value, validate=True) for name, value in envelope["full_files_b64"].items()},
        base64.b64decode(envelope["checkpoint137_b64"], validate=True),
        {name: base64.b64decode(value, validate=True) for name, value in envelope["resumed_files_b64"].items()},
        base64.b64decode(envelope["fresh_inference_b64"], validate=True),
    )
    return plan, actual


class FrozenOutputTraceCountTests(unittest.TestCase):
    def setUp(self):
        self.plan, self.actual = frozen_capture()

    def invoke_once(self, capture_result):
        plan_raw = compact_bytes(self.plan)
        calls = []

        def capture(received):
            calls.append(received)
            return capture_result

        try:
            result = run_local_producer_output_check(plan_raw, capture=capture)
        finally:
            self.assertEqual(calls, [plan_raw])
        return json.loads(result)

    def test_untouched_a70_control_passes_once(self):
        result = self.invoke_once(self.actual)
        self.assertEqual(result["status"], "LOCAL_DEVELOPMENT")
        self.assertFalse(result["publishable"])
        self.assertFalse(result["producer_qualified"])
        self.assertFalse(result["descriptor_admitted"])
        self.assertIsNone(result["evidence_commit"])

    def test_missing_last_full_forward_is_refused(self):
        observation = json.loads(self.actual[0])
        observation["commands"][0]["forwards"].pop()
        changed = (compact_bytes(observation), *self.actual[1:])
        with self.assertRaisesRegex(ContractError, "full forwards trace cardinality"):
            self.invoke_once(changed)

    def test_each_command_trace_field_has_exact_typed_cardinality(self):
        expected = (
            ("full", 400, 4, 10),
            ("checkpoint", 0, 0, 0),
            ("prefix", 137, 0, 0),
            ("resume", 263, 4, 10),
            ("infer", 0, 1, 2),
        )
        fields = ("steps", "compilations", "forwards")
        cases = []
        for command_index, (command_id, steps, compilations, forwards) in enumerate(expected):
            counts = {"steps": steps, "compilations": compilations, "forwards": forwards}
            for field in fields:
                count = counts[field]
                if count > 0:
                    cases.append((command_id, field, "one_missing", command_index))
                cases.append((command_id, field, "one_extra", command_index))
                cases.append((command_id, field, "wrong_container", command_index))

        for command_id, field, mutation, command_index in cases:
            with self.subTest(command=command_id, field=field, mutation=mutation):
                observation = json.loads(self.actual[0])
                row = observation["commands"][command_index]
                if mutation == "one_missing":
                    row[field].pop()
                elif mutation == "one_extra":
                    template = row[field][-1] if row[field] else None
                    if template is None and field != "steps":
                        template = next(command[field][0] for command in observation["commands"] if command[field])
                    row[field].append(copy.deepcopy(template))
                else:
                    current = row[field]
                    row[field] = {"unexpected": current[-1] if current else None}
                changed = (compact_bytes(observation), *self.actual[1:])
                if field == "steps" and command_id in ("full", "prefix", "resume"):
                    expected_error = command_id + " call count"
                elif field in ("compilations", "forwards") and mutation == "wrong_container":
                    expected_error = "frozen diagnostic cardinality"
                elif command_id == "infer" and field in ("compilations", "forwards"):
                    expected_error = "frozen VM observations"
                elif field == "steps" and mutation == "wrong_container":
                    expected_error = command_id + " steps trace type"
                else:
                    expected_error = command_id + " " + field + " trace cardinality"
                with self.assertRaisesRegex(ContractError, expected_error):
                    self.invoke_once(changed)


if __name__ == "__main__":
    unittest.main()
