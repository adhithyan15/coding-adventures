"""The production matrix must run selected VOS Cargo tests on Windows."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CI = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
MATRIX_BLOCK = CI.split("      - name: Plan build matrix\n", 1)[1].split(
    "      - name: Upload build plan\n", 1
)[0]
MATRIX_SCRIPT = textwrap.dedent(MATRIX_BLOCK.split("        run: |\n", 1)[1])
MATRIX_SCRIPT = MATRIX_SCRIPT.split('python3 - <<\'PY\' >> "$GITHUB_OUTPUT"\n', 1)[1].rsplit(
    "PY\n", 1
)[0]
RUNTIME_BLOCK = CI.split(
    "      - name: Run selected VOS core Rust packages on native Windows\n", 1
)[1].split("      - name:", 1)[0]
RUNTIME_SCRIPT = textwrap.dedent(RUNTIME_BLOCK.split("        run: |\n", 1)[1])
RUNTIME_SCRIPT = RUNTIME_SCRIPT.split("python3 - <<'PY'\n", 1)[1].rsplit("PY\n", 1)[0]
OUTCOME_BLOCK = CI.split(
    "      - name: Verify VOS core Windows runtime selector and outcome\n", 1
)[1].split("      - name:", 1)[0]
OUTCOME_SCRIPT = textwrap.dedent(OUTCOME_BLOCK.split("        run: |\n", 1)[1])
OUTCOME_SCRIPT = textwrap.dedent(
    OUTCOME_SCRIPT.split("python3 - <<'PY'\n", 1)[1].rsplit("PY\n", 1)[0]
)

CORE = [
    "rust/warrant-grammar",
    "rust/ca-assurance-report",
    "rust/test-bootstrap",
    "rust/vos-manifest",
    "rust/programs/vos-link",
]


class VosCoreWindowsCITests(unittest.TestCase):
    def run_matrix(self, plan: object, **flags: str) -> subprocess.CompletedProcess[str]:
        env = {
            key: value
            for key, value in os.environ.items()
            if not key.startswith(("NEEDS_", "RUN_", "FULL_BUILD", "BUILD_SHARDS", "PR_SHARDED"))
        }
        env.update(FULL_BUILD="false", EVENT_NAME="pull_request", PR_SHARDED="false")
        env.update(flags)
        with tempfile.TemporaryDirectory() as directory:
            Path(directory, "build-plan.json").write_text(json.dumps(plan), encoding="utf-8")
            return subprocess.run(
                [sys.executable, "-c", MATRIX_SCRIPT],
                cwd=directory,
                env=env,
                capture_output=True,
                text=True,
                timeout=30,
                check=False,
            )

    def matrix(self, plan: object, **flags: str) -> dict[str, str]:
        result = self.run_matrix(plan, **flags)
        self.assertEqual(result.returncode, 0, result.stderr)
        return dict(line.split("=", 1) for line in result.stdout.splitlines())

    def test_windows_override_is_authoritative_and_fallback_uses_top_level(self):
        override = self.matrix(
            {
                "affected_packages": CORE,
                "platform_overrides": {"windows": {"affected_packages": [CORE[4]]}},
            }
        )
        self.assertEqual(json.loads(override["vos_core_windows_packages"]), [CORE[4]])
        self.assertEqual(override["vos_core_windows_required"], "true")
        self.assertEqual(override["vos_core_windows_valid"], "true")
        self.assertEqual(
            [row["os"] for row in json.loads(override["build_matrix"])].count("windows-2025"),
            1,
        )

        fallback = self.matrix({"affected_packages": [CORE[0], CORE[2]]})
        self.assertEqual(json.loads(fallback["vos_core_windows_packages"]), [CORE[0], CORE[2]])
        self.assertEqual(fallback["vos_core_windows_required"], "true")
        self.assertIn("windows-2025", fallback["build_matrix"])

    def test_empty_null_and_unrelated_rust_selections(self):
        empty = self.matrix(
            {"affected_packages": CORE, "platform_overrides": {"windows": {"affected_packages": []}}}
        )
        self.assertEqual(empty["vos_core_windows_packages"], "[]")
        self.assertEqual(empty["vos_core_windows_required"], "false")
        self.assertNotIn("windows-2025", empty["build_matrix"])

        unbounded = self.matrix({"affected_packages": CORE, "platform_overrides": {"windows": {"affected_packages": None}}})
        self.assertEqual(json.loads(unbounded["vos_core_windows_packages"]), CORE)
        self.assertEqual(unbounded["vos_core_windows_valid"], "true")

        unrelated = self.matrix({"affected_packages": ["rust/unrelated"]})
        self.assertEqual(unrelated["vos_core_windows_packages"], "[]")
        self.assertEqual(unrelated["vos_core_windows_required"], "false")
        self.assertNotIn("windows-2025", unrelated["build_matrix"])

    def test_malformed_selector_schedules_all_core_tests_but_is_never_valid(self):
        for plan in (
            {"affected_packages": CORE, "platform_overrides": {"windows": "bad"}},
            {"affected_packages": ["rust//warrant-grammar"]},
            {"affected_packages": [""]},
            {"affected_packages": [CORE[0], CORE[0]]},
            {"platform_overrides": {}, "affected_packages": "all"},
        ):
            with self.subTest(plan=plan):
                out = self.matrix(plan)
                self.assertEqual(json.loads(out["vos_core_windows_packages"]), CORE)
                self.assertEqual(out["vos_core_windows_required"], "true")
                self.assertEqual(out["vos_core_windows_valid"], "false")
                self.assertIn("windows-2025", out["build_matrix"])

    def test_planner_rejects_a_mutation_that_drops_the_required_windows_row(self):
        omitted_windows = MATRIX_SCRIPT.replace(
            "  if needs_windows():\n    entries.append(WINDOWS)",
            "  if False:\n    entries.append(WINDOWS)",
        )
        self.assertNotEqual(omitted_windows, MATRIX_SCRIPT, "Windows row mutation did not match production planner")
        with tempfile.TemporaryDirectory() as directory:
            Path(directory, "build-plan.json").write_text(
                json.dumps({"affected_packages": [CORE[0]]}), encoding="utf-8"
            )
            env = {
                **os.environ,
                "FULL_BUILD": "false",
                "EVENT_NAME": "pull_request",
                "PR_SHARDED": "false",
                "GITHUB_OUTPUT": str(Path(directory, "outputs.txt")),
            }
            result = subprocess.run(
                [sys.executable, "-c", omitted_windows],
                cwd=directory,
                env=env,
                capture_output=True,
                text=True,
                timeout=30,
                check=False,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("exactly one unsharded Windows PR row", result.stderr)

    def test_adaptive_pr_keeps_two_or_three_linux_shards_and_one_windows_row(self):
        for shard_count in (2, 3):
            with self.subTest(shard_count=shard_count):
                affected = CORE[:shard_count]
                packages = [{"name": name, "language": "rust"} for name in affected]
                shards = [
                    {
                        "index": index,
                        "assigned_packages": [name],
                        "package_names": [name],
                        "languages_needed": {"rust": True},
                    }
                    for index, name in enumerate(affected)
                ]
                out = self.matrix(
                    {
                        "schema_version": 1,
                        "force": False,
                        "affected_packages": affected,
                        "dependency_edges": [],
                        "packages": packages,
                        "platform_overrides": {
                            "linux": {"affected_packages": affected, "dependency_edges": []},
                            "darwin": {"affected_packages": affected, "dependency_edges": []},
                            "windows": {"affected_packages": affected, "dependency_edges": []},
                        },
                        "pr_sharding_selected": True,
                        "pr_shards": shards,
                    },
                    PR_SHARDED="true",
                )
                entries = json.loads(out["build_matrix"])
                linux_shards = [entry for entry in entries if entry["pr_shard"]]
                windows = [entry for entry in entries if entry["os"] == "windows-2025"]
                self.assertEqual(len(linux_shards), shard_count)
                self.assertEqual(len(windows), 1)
                self.assertFalse(windows[0]["sharded"])
                self.assertEqual(
                    [entry["shard_index"] for entry in linux_shards],
                    list(range(shard_count)),
                )
                self.assertEqual(
                    [entry["label"] for entry in linux_shards],
                    [f"ubuntu-latest pr-shard-{index + 1}-of-{shard_count}" for index in range(shard_count)],
                )

    def test_full_schedule_does_not_enable_incremental_runtime_or_duplicate_windows_shards(self):
        shards = [
            {"label": f"shard-{index + 1}-of-15", "shard_index": index}
            for index in range(15)
        ]
        out = self.matrix(
            {"affected_packages": None},
            EVENT_NAME="schedule",
            FULL_BUILD="true",
            CROSS_OS_FULL="true",
            BUILD_SHARDS=json.dumps(shards),
        )
        entries = json.loads(out["build_matrix"])
        self.assertEqual(len([row for row in entries if row["os"] == "windows-2025"]), 15)
        self.assertEqual(out["vos_core_windows_required"], "false")
        self.assertEqual(out["vos_core_windows_packages"], "[]")

    def test_runtime_dispatches_only_selected_exact_cargo_packages_and_propagates_failure(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            fakebin = root / "bin"
            fakebin.mkdir()
            log = root / "cargo.jsonl"
            cargo = fakebin / "cargo"
            cargo.write_text(
                "#!/usr/bin/env python3\n"
                "import json, os, sys\n"
                "with open(os.environ['CARGO_LOG'], 'a', encoding='utf-8') as f: f.write(json.dumps(sys.argv[1:])+'\\n')\n"
                "raise SystemExit(int(os.environ.get('CARGO_EXIT', '0')))\n",
                encoding="utf-8",
            )
            cargo.chmod(0o755)
            result = subprocess.run(
                [sys.executable, "-c", RUNTIME_SCRIPT],
                cwd=root,
                env={
                    **os.environ,
                    "PATH": f"{fakebin}:{os.environ['PATH']}",
                    "CARGO_LOG": str(log),
                    "VOS_CORE_WINDOWS_PACKAGES": json.dumps([CORE[0], CORE[3], CORE[4]]),
                },
                capture_output=True,
                text=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            commands = [json.loads(line) for line in log.read_text(encoding="utf-8").splitlines()]
            self.assertEqual(len(commands), 2)
            self.assertEqual(commands[0][0:4], ["test", "--locked", "--manifest-path", "code/packages/rust/Cargo.toml"])
            self.assertEqual(commands[0][4:], ["-p", "coding_adventures_warrant_grammar", "-p", "vos-manifest"])
            self.assertEqual(commands[1], ["test", "--locked", "--manifest-path", "code/programs/rust/vos-link/Cargo.toml"])

            failed = subprocess.run(
                [sys.executable, "-c", RUNTIME_SCRIPT],
                cwd=root,
                env={
                    **os.environ,
                    "PATH": f"{fakebin}:{os.environ['PATH']}",
                    "CARGO_LOG": str(log),
                    "CARGO_EXIT": "7",
                    "VOS_CORE_WINDOWS_PACKAGES": json.dumps([CORE[0]]),
                },
                capture_output=True,
                text=True,
                timeout=30,
                check=False,
            )
            self.assertNotEqual(failed.returncode, 0)

    def test_final_selector_outcome_guard_rejects_missing_or_skipped_receipts(self):
        def run(required: str, packages: list[str], valid: str, outcome: str) -> subprocess.CompletedProcess[str]:
            return subprocess.run(
                [sys.executable, "-c", OUTCOME_SCRIPT],
                env={
                    **os.environ,
                    "REQUIRED": required,
                    "PACKAGES": json.dumps(packages),
                    "VALID": valid,
                    "OUTCOME": outcome,
                },
                capture_output=True,
                text=True,
                timeout=10,
                check=False,
            )

        self.assertEqual(run("true", [CORE[0]], "true", "success").returncode, 0)
        self.assertEqual(run("false", [], "true", "skipped").returncode, 0)
        self.assertNotEqual(run("true", [CORE[0]], "true", "skipped").returncode, 0)
        self.assertNotEqual(run("false", [CORE[0]], "true", "skipped").returncode, 0)
        self.assertNotEqual(run("true", CORE, "false", "success").returncode, 0)

    def test_selector_is_wired_through_rust_setup_runtime_and_required_rollup(self):
        self.assertIn(
            "python3 -m unittest discover -s code/scripts/tests -p 'test_vos_core_windows_ci.py'",
            CI,
        )
        self.assertIn(
            "vos_core_windows_required: ${{ steps.build-matrix.outputs.vos_core_windows_required }}",
            CI,
        )
        self.assertIn("runner.os == 'Windows' && needs.detect.outputs.vos_core_windows_required == 'true'", RUNTIME_BLOCK)
        self.assertIn(
            "|| (runner.os == 'Windows' && needs.detect.outputs.vos_core_windows_required == 'true')",
            CI,
        )
        planner = MATRIX_SCRIPT.split("if incremental_pr and vos_core_windows_required:", 1)[1]
        self.assertIn("exactly one unsharded Windows PR row", planner)
        rollup = CI.split("\n  ci-gate:\n", 1)[1]
        self.assertIn("VOS_CORE_WINDOWS_REQUIRED: ${{ needs.detect.outputs.vos_core_windows_required }}", rollup)
        self.assertIn('if [ "$VOS_CORE_WINDOWS_REQUIRED" = "true" ] && [ "$BUILD_RESULT" != "success" ]; then', rollup)


if __name__ == "__main__":
    unittest.main()
