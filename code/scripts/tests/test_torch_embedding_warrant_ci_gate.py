"""Pin the Warrant model check to the required CI detect/job/roll-up path."""

from __future__ import annotations

import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CI = ROOT / ".github/workflows/ci.yml"
GATE_ID = "torch-embedding-warrant-model"
FLAG = "run_torch_embedding_warrant_model"


class TorchEmbeddingWarrantCIGateTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.ci = CI.read_text(encoding="utf-8")
        cls.registry = json.loads(
            (ROOT / "code/specs/data/ci-gates.json").read_text(encoding="utf-8")
        )

    def test_registry_selects_model_and_validator_inputs(self) -> None:
        gate = self.registry["gates"].get(GATE_ID)
        self.assertIsNotNone(gate, "model gate is missing from the production registry")
        assert gate is not None
        self.assertEqual(gate["scope"], "job")
        self.assertEqual(gate["packages"], ["typescript/warrant-compiler"])
        paths = set(gate["paths"])
        for path in (
            "code/packages/python/ml-framework-torch/*.warrant",
            "code/specs/NN54-torch-embedding-bounded-warrant.md",
            "code/specs/NN57-torch-embedding-warrant-model-ci-gate.md",
            "code/scripts/validate_torch_embedding_warrant.mjs",
            "code/scripts/tests/test_torch_embedding_warrant_ci_gate.py",
            "code/programs/go/build-tool/internal/cigates/torch_embedding_warrant_test.go",
            "code/specs/data/ci-gates.json",
            ".github/workflows/ci.yml",
        ):
            self.assertIn(path, paths)
        self.assertNotIn("**", paths)

    def test_required_job_and_rollup_consume_selector(self) -> None:
        self.assertIn(f"\n  {GATE_ID}:\n", self.ci, "required job is missing")
        caller = self.ci.split(f"\n  {GATE_ID}:\n", 1)[1].split("\n  #", 1)[0]
        rollup = self.ci.split("\n  ci-gate:\n", 1)[1]
        self.assertIn(f"{FLAG}: ${{{{ steps.detect.outputs.{FLAG} }}}}", self.ci)
        self.assertIn(f"if: needs.detect.outputs.{FLAG} == 'true'", caller)
        self.assertIn(GATE_ID, rollup.split("if: always()", 1)[0])
        self.assertIn(f"TORCH_EMBEDDING_WARRANT_MODEL_REQUIRED: ${{{{ needs.detect.outputs.{FLAG} }}}}", rollup)
        self.assertIn("TORCH_EMBEDDING_WARRANT_MODEL_RESULT", rollup)


if __name__ == "__main__":
    unittest.main()
