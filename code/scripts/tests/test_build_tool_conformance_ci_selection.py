"""Guard the optional build-tool port selectors and their workflow wiring."""
from __future__ import annotations

import ast
import fnmatch
import json
import re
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
SHARED_INPUTS = {
    "code/specs/fixtures/build-tool-v1/**",
    "code/specs/schemas/build-plan-v1.schema.json",
    "code/specs/build-plan-v1.md",
    "code/scripts/build_tool_conformance.py",
    "code/scripts/build_tool_conformance_execution.py",
    "code/scripts/build_tool_conformance_authority.py",
    "code/scripts/build_tool_conformance_backend_loader.py",
    "code/scripts/build_tool_conformance_capability_broker.py",
    "code/scripts/build_tool_conformance_linux_oci.py",
    "code/scripts/build_tool_boundary_sync.py",
    "code/scripts/tests/test_build_tool_conformance_*.py",
    "code/scripts/tests/test_build_tool_boundary_sync.py",
}
NEUTRAL_PATHS = SHARED_INPUTS | {
    "code/programs/go/build-tool/**",
    "code/programs/ocaml/build-tool/**",
}


def covered(path: str, patterns: list[str]) -> bool:
    return any(fnmatch.fnmatchcase(path, pattern) for pattern in patterns)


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

    def test_shared_contract_inputs_select_only_neutral_gate(self) -> None:
        for path in (
            "code/specs/fixtures/build-tool-v1/cases/graph-empty.json",
            "code/specs/schemas/build-plan-v1.schema.json",
            "code/specs/build-plan-v1.md",
            "code/scripts/build_tool_conformance.py",
            "code/scripts/build_tool_conformance_authority.py",
            "code/scripts/build_tool_conformance_backend_loader.py",
            "code/scripts/build_tool_conformance_capability_broker.py",
            "code/scripts/build_tool_conformance_linux_oci.py",
            "code/scripts/build_tool_boundary_sync.py",
            "code/scripts/tests/test_build_tool_boundary_sync.py",
        ):
            with self.subTest(path=path):
                got = selected(self.registry, set(), [path])
                self.assertEqual(got.intersection({NEUTRAL, *PORTS.values()}), {NEUTRAL})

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

    def test_neutral_gate_uses_only_direct_inputs(self) -> None:
        neutral = self.registry[NEUTRAL]
        self.assertEqual(neutral.get("packages", []), [])
        self.assertEqual(set(neutral["paths"]), NEUTRAL_PATHS - {
            "code/scripts/build_tool_conformance_execution.py",
            "code/scripts/build_tool_conformance_authority.py",
            "code/scripts/build_tool_conformance_backend_loader.py",
            "code/scripts/build_tool_conformance_capability_broker.py",
            "code/scripts/build_tool_conformance_linux_oci.py",
        } | {"code/scripts/build_tool_conformance_*.py"})
        self.assertFalse(any("/java/" in path or "/kotlin/" in path or "/dart/" in path for path in neutral["paths"]))
        for language, gate_id in PORTS.items():
            gate = self.registry[gate_id]
            self.assertEqual(set(gate["packages"]), {f"{language}/programs/build-tool"})
            self.assertTrue(set(gate["paths"]).isdisjoint(SHARED_INPUTS))
            self.assertIn(f"code/programs/{language}/build-tool/**", gate["paths"])

    def test_graph_closure_alone_does_not_select_shared_contract(self) -> None:
        got = selected(
            self.registry,
            {"ocaml/programs/build-tool"},
            ["code/packages/ocaml/graph/src/coding_adventures_graph.ml"],
        )
        self.assertNotIn(NEUTRAL, got)

    def test_direct_build_tool_changes_select_shared_contract(self) -> None:
        for path in (
            "code/programs/go/build-tool/internal/resolver/resolver.go",
            "code/programs/ocaml/build-tool/src/coding_adventures_build_tool.ml",
        ):
            with self.subTest(path=path):
                self.assertIn(NEUTRAL, selected(self.registry, set(), [path]))
        self.assertNotIn(
            NEUTRAL,
            selected(self.registry, set(), ["code/programs/ocaml/build-tooling/lib/x.ml"]),
        )

    def test_workflow_invoked_python_inputs_are_selected(self) -> None:
        step = self.workflow.split("- name: Verify build-tool conformance corpus", 1)[1]
        step = step.split("\n      - name:", 1)[0]
        patterns = re.findall(r"-p '([^']+)'", step)
        self.assertEqual(len(patterns), 10)
        tests = {
            path for path in (ROOT / "code/scripts/tests").glob("test_*.py")
            if any(fnmatch.fnmatchcase(path.name, pattern) for pattern in patterns)
        }
        self.assertEqual(len(tests), 10)
        direct_scripts = re.findall(r"python3 (code/scripts/build_tool_[a-z_]+\.py)", step)
        self.assertEqual(len(direct_scripts), 2)
        modules = {ROOT / path for path in direct_scripts}
        pending = list(tests | modules)
        while pending:
            source = pending.pop()
            for node in ast.walk(ast.parse(source.read_text(encoding="utf-8"))):
                imports = (
                    [alias.name for alias in node.names] if isinstance(node, ast.Import)
                    else [node.module] if isinstance(node, ast.ImportFrom) and node.module
                    else []
                )
                for name in imports:
                    if name.startswith("build_tool_"):
                        dependency = ROOT / "code/scripts" / f"{name}.py"
                        if dependency.exists() and dependency not in modules:
                            modules.add(dependency)
                            pending.append(dependency)
        self.assertIn(ROOT / "code/scripts/build_tool_boundary_sync.py", modules)
        for path in tests | modules:
            relative = path.relative_to(ROOT).as_posix()
            with self.subTest(path=relative):
                self.assertTrue(covered(relative, self.registry[NEUTRAL]["paths"]))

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
