"""Frozen public-output controls for NN59 command trace completeness.

The a70 bytes are validation fixtures, not fresh producer evidence. The
capture callback below counts calls and returns only those pinned bytes.
"""

import base64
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

        result = run_local_producer_output_check(plan_raw, capture=capture)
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
        with self.assertRaisesRegex(ContractError, "full.*forwards|forwards.*full"):
            self.invoke_once(changed)


if __name__ == "__main__":
    unittest.main()
