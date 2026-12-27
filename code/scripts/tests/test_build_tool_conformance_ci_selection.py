"""Guard the optional build-tool port selectors and their workflow wiring."""
from __future__ import annotations

import fnmatch
import json
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
REGISTRY_PATH = ROOT / "code/specs/data/ci-gates.json"
WORKFLOW_PATH = ROOT / ".github/workflows/ci.yml"
NEUTRAL = "contracts-build-tool-conformance"
PORTS = {
    "java": "contracts-build-tool-java-conformance",
    "kotlin": "contracts-build-tool-kotlin-conformance",
    "dart": "contracts-build-tool-dart-conformance",
}
SHARED_PATHS = {
    "code/specs/fixtures/build-tool-v1/**",
    "code/specs/schemas/build-plan-v1.schema.json",
    "code/specs/build-plan-v1.md",
    "code/scripts/build_tool_conformance.py",
    "code/scripts/build_tool_conformance_execution.py",
    "code/scripts/tests/test_build_tool_conformance_*.py",
}


def selected(gates: dict, affected: set[str], changed: list[str]) -> set[str]:
    result = set()
    for gate_id, gate in gates.items():
        if affected.intersection(gate.get("packages", [])) or any(
            fnmatch.fnmatchcase(path, pattern)
            for path in changed
            for pattern in gate.get("paths", [])
        ):
            result.add(gate_id)
    return result


class BuildToolConformanceCISelectionTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.registry = json.loads(REGISTRY_PATH.read_text(encoding="utf-8"))["gates"]
        cls.workflow = WORKFLOW_PATH.read_text(encoding="utf-8")

    def test_shared_contract_inputs_select_neutral_and_all_available_ports(self) -> None:
        for path in (
            "code/specs/fixtures/build-tool-v1/cases/graph-empty.json",
            "code/scripts/build_tool_conformance.py",
        ):
            with self.subTest(path=path):
                got = selected(self.registry, set(), [path])
                self.assertEqual(got.intersection({NEUTRAL, *PORTS.values()}), {NEUTRAL, *PORTS.values()})

    def test_port_source_changes_select_only_the_changed_port(self) -> None:
        for language, gate_id in PORTS.items():
            path = f"code/programs/{language}/build-tool/src/native-source"
            package = f"{language}/programs/build-tool"
            with self.subTest(language=language):
                got = selected(self.registry, {package}, [path])
                self.assertEqual(got.intersection({NEUTRAL, *PORTS.values()}), {gate_id})

    def test_unrelated_change_does_not_select_optional_ports(self) -> None:
        self.assertEqual(
            selected(
                self.registry,
                {"python/unrelated"},
                ["code/packages/python/unrelated/src/lib.py"],
            ),
            set(),
        )

    def test_near_port_path_does_not_select_a_lane(self) -> None:
        self.assertEqual(
            selected(self.registry, set(), ["code/programs/java/build-tooling/src/Main.java"]),
            set(),
        )

    def test_neutral_gate_does_not_include_optional_port_roots(self) -> None:
        neutral = self.registry[NEUTRAL]
        self.assertEqual(set(neutral["packages"]), {"go/programs/build-tool", "ocaml/programs/build-tool"})
        self.assertFalse(any("/java/" in path or "/kotlin/" in path or "/dart/" in path for path in neutral["paths"]))
        for language, gate_id in PORTS.items():
            gate = self.registry[gate_id]
            self.assertEqual(set(gate["packages"]), {f"{language}/programs/build-tool"})
            self.assertTrue(SHARED_PATHS.issubset(gate["paths"]))
            self.assertIn(f"code/programs/{language}/build-tool/**", gate["paths"])

    def test_workflow_runs_and_verifies_each_lane_from_its_own_output(self) -> None:
        for language, gate_id in PORTS.items():
            output_name = "run_" + gate_id.replace("-", "_")
            step_id = f"build-tool-{language}-conformance"
            with self.subTest(language=language):
                self.assertIn(f"{output_name}: ${{{{ steps.detect.outputs.{output_name} }}}}", self.workflow)
                self.assertIn(f"if: needs.detect.outputs.{output_name} == 'true'", self.workflow)
                self.assertIn(f"id: {step_id}", self.workflow)
                self.assertIn(f"steps.{step_id}.outcome", self.workflow)
        self.assertIn("go-version: '1.26.1'", self.workflow)
        self.assertIn("go build -o ../../../../build-tool .", self.workflow)


if __name__ == "__main__":
    unittest.main()
