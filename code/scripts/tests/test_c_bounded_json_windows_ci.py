"""Execute the production planner: a Unix green check is not MSVC evidence."""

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
BLOCK = CI.split("      - name: Plan build matrix\n", 1)[1].split(
    "      - name: Upload build plan\n", 1
)[0]
SCRIPT = textwrap.dedent(BLOCK.split("        run: |\n", 1)[1])
SCRIPT = SCRIPT.split("python3 - <<'PY' >> \"$GITHUB_OUTPUT\"\n", 1)[1].rsplit("PY", 1)[
    0
]
PR_BUILD_STEP = CI.split("      - name: Build and test affected packages\n", 1)[1].split(
    "\n      - name:", 1
)[0]
PR_BUILD_SCRIPT = textwrap.dedent(PR_BUILD_STEP.split("        run: |\n", 1)[1])


class BoundedJsonWindowsCITests(unittest.TestCase):
    def run_matrix(self, plan: object, *, missing: bool = False, **flags: str):
        # Only trusted repository code is executed. Plan data stays JSON, not argv.
        env = {
            k: v
            for k, v in os.environ.items()
            if not k.startswith(("NEEDS_", "RUN_", "FULL_BUILD", "BUILD_SHARDS", "PR_SHARDED"))
        }
        env.update(FULL_BUILD="false", EVENT_NAME="pull_request", PR_SHARDED="false")
        env.update(flags)
        with tempfile.TemporaryDirectory() as directory:
            if not missing:
                Path(directory, "build-plan.json").write_text(
                    json.dumps(plan), encoding="utf-8"
                )
            return subprocess.run(
                [sys.executable, "-c", SCRIPT],
                cwd=directory,
                env=env,
                capture_output=True,
                text=True,
                timeout=30,
                check=False,
            )

    def plan(self, plan: object, *, missing: bool = False, **flags: str) -> dict:
        result = self.run_matrix(plan, missing=missing, **flags)
        self.assertEqual(result.returncode, 0, result.stderr)
        return dict(line.split("=", 1) for line in result.stdout.splitlines())

    def test_selected_package_keeps_windows_without_other_toolchain_flags(self):
        out = self.plan({"affected_packages": ["c/bounded-json"], "packages": []})
        self.assertEqual(out["needs_c_bounded_json_windows"], "true")
        self.assertIn("windows-2025", out["build_matrix"])
        self.assertEqual(out["shard_count"], "0")

    def test_unrelated_plan_does_not_broaden_cpp_windows_scheduling(self):
        out = self.plan({"affected_packages": ["cpp/matrix"], "packages": []})
        self.assertEqual(out["needs_c_bounded_json_windows"], "false")
        self.assertNotIn("windows-2025", out["build_matrix"])

    def test_adaptive_pr_matrix_uses_persisted_linux_partition_and_keeps_os_legs(self):
        affected = ["go/a", "go/b"]
        plan = {
            "schema_version": 1,
            "force": False,
            "affected_packages": affected,
            "dependency_edges": [],
            "packages": [
                {"name": name, "language": "go"} for name in affected
            ],
            "platform_overrides": {
                "linux": {"affected_packages": affected, "dependency_edges": []},
                "darwin": {"affected_packages": affected, "dependency_edges": []},
                "windows": {"affected_packages": affected, "dependency_edges": []},
            },
            "pr_sharding_selected": True,
            "pr_shards": [
                {
                    "index": index,
                    "assigned_packages": [name],
                    "package_names": [name],
                    "languages_needed": {"go": True},
                }
                for index, name in enumerate(affected)
            ],
        }
        out = self.plan(
            plan,
            PR_SHARDED="true",
            RUN_MACOS_OS_SUITES="true",
            RUN_WINDOWS_OS_SUITES="true",
        )
        entries = json.loads(out["build_matrix"])
        linux = [entry for entry in entries if entry["pr_shard"]]
        self.assertEqual([entry["shard_index"] for entry in linux], [0, 1])
        self.assertTrue(all(entry["sharded"] is False for entry in linux))
        self.assertEqual(out["pr_sharded"], "true")
        self.assertEqual(out["shard_count"], "0")
        self.assertIn("macos-latest", [entry["os"] for entry in entries if not entry["pr_shard"]])
        self.assertIn("windows-2025", [entry["os"] for entry in entries if not entry["pr_shard"]])
        self.assertEqual(len(entries), 4)
        self.assertEqual(
            set().union(*(set(shard["package_names"]) for shard in plan["pr_shards"])),
            set(affected),
        )
        self.assertEqual(
            set(plan["platform_overrides"]["darwin"]["affected_packages"]),
            set(affected),
        )
        self.assertEqual(
            set(plan["platform_overrides"]["windows"]["affected_packages"]),
            set(affected),
        )

    def test_go_capability_analyzer_selects_macos_but_other_go_does_not(self):
        analyzer = "go/ca-capability-analyzer"
        plan = {
            "affected_packages": [analyzer],
            "packages": [{"name": analyzer, "language": "go"}],
            "platform_overrides": {
                "linux": {"affected_packages": [analyzer]},
                "darwin": {"affected_packages": [analyzer]},
                "windows": {"affected_packages": [analyzer]},
            },
        }
        out = self.plan(plan, RUN_MACOS_OS_SUITES="true")
        entries = json.loads(out["build_matrix"])
        self.assertIn("macos-latest", [entry["os"] for entry in entries])
        self.assertIn(
            "RUN_MACOS_OS_SUITES: ${{ steps.detect.outputs.run_build_macos_os_suites }}",
            CI,
        )

        unrelated = "go/neural-framework"
        out = self.plan(
            {
                "affected_packages": [unrelated],
                "packages": [{"name": unrelated, "language": "go"}],
                "platform_overrides": {
                    "linux": {"affected_packages": [unrelated]},
                    "darwin": {"affected_packages": [unrelated]},
                    "windows": {"affected_packages": [unrelated]},
                },
            },
            RUN_MACOS_OS_SUITES="false",
        )
        unrelated_entries = json.loads(out["build_matrix"])
        self.assertNotIn(
            "macos-latest", [entry["os"] for entry in unrelated_entries]
        )

    def test_adaptive_pr_matrix_rejects_missing_or_partial_partition(self):
        selected = {
            "schema_version": 1,
            "force": False,
            "affected_packages": ["go/a", "go/b"],
            "packages": [{"name": name, "language": "go"} for name in ("go/a", "go/b")],
            "pr_sharding_selected": True,
            "pr_shards": [
                {"index": 0, "assigned_packages": ["go/a"], "package_names": ["go/a"], "languages_needed": {"go": True}},
                {"index": 1, "assigned_packages": ["go/b"], "package_names": ["go/b"], "languages_needed": {"go": True}},
            ],
        }
        missing = self.run_matrix(None, missing=True, PR_SHARDED="true")
        self.assertNotEqual(missing.returncode, 0)

        selected["pr_shards"][1]["index"] = 0
        malformed = self.run_matrix(selected, PR_SHARDED="true")
        self.assertNotEqual(malformed.returncode, 0)

        disagreed = self.run_matrix(selected, PR_SHARDED="false")
        self.assertNotEqual(disagreed.returncode, 0)

        # Even a partition containing the prerequisite in the consumer's
        # shard is unsafe if the worker's affected filter would omit it.
        unclosed = {
            "schema_version": 1,
            "force": False,
            "affected_packages": ["go/a", "go/b"],
            "dependency_edges": [{"from": "go/shared", "to": "go/a"}],
            "packages": [
                {"name": name, "language": "go"}
                for name in ("go/shared", "go/a", "go/b")
            ],
            "pr_sharding_selected": True,
            "pr_shards": [
                {"index": 0, "assigned_packages": ["go/a"], "package_names": ["go/shared", "go/a"], "languages_needed": {"go": True}},
                {"index": 1, "assigned_packages": ["go/b"], "package_names": ["go/b"], "languages_needed": {"go": True}},
            ],
        }
        rejected_unclosed = self.run_matrix(unclosed, PR_SHARDED="true")
        self.assertNotEqual(rejected_unclosed.returncode, 0)

    def test_pr_worker_missing_plan_fails_before_shallow_checkout_fallback(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            fakebin = root / "bin"
            fakebin.mkdir()
            git_log = root / "git.log"
            tool_log = root / "build-tool.log"
            (fakebin / "git").write_text(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> \"$GIT_LOG\"\n"
                "if [ \"$1 $2\" = 'rev-parse --is-shallow-repository' ]; then echo true; fi\n",
                encoding="utf-8",
            )
            (fakebin / "git").chmod(0o755)
            tool = root / "build-tool.exe"
            tool.write_text(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" > \"$BUILD_TOOL_LOG\"\n",
                encoding="utf-8",
            )
            tool.chmod(0o755)

            base_env = {
                **os.environ,
                "PATH": f"{fakebin}:{os.environ['PATH']}",
                "RUNNER_OS": "Windows",
                "GIT_LOG": str(git_log),
                "BUILD_TOOL_LOG": str(tool_log),
            }
            strict_script = PR_BUILD_SCRIPT.replace("${{ matrix.pr_shard }}", "true").replace(
                "${{ matrix.shard_index }}", "0"
            )
            strict = subprocess.run(
                ["bash", "-e", "-o", "pipefail", "-c", strict_script],
                cwd=root,
                env=base_env,
                capture_output=True,
                text=True,
                timeout=30,
                check=False,
            )
            self.assertNotEqual(strict.returncode, 0, strict.stdout + strict.stderr)
            self.assertFalse(git_log.exists(), "strict PR worker tried git fallback")
            self.assertFalse(tool_log.exists(), "strict PR worker invoked build tool without plan")

            fallback_script = PR_BUILD_SCRIPT.replace("${{ matrix.pr_shard }}", "false").replace(
                "${{ matrix.shard_index }}", "0"
            )
            fallback = subprocess.run(
                ["bash", "-e", "-o", "pipefail", "-c", fallback_script],
                cwd=root,
                env=base_env,
                capture_output=True,
                text=True,
                timeout=30,
                check=False,
            )
            self.assertEqual(fallback.returncode, 0, fallback.stdout + fallback.stderr)
            self.assertIn("fetch --no-tags --unshallow", git_log.read_text(encoding="utf-8"))
            self.assertTrue(tool_log.exists(), "ordinary worker lost its history fallback")

    def test_dependency_aware_windows_override_selects_package(self):
        out = self.plan(
            {
                "affected_packages": [],
                "packages": [],
                "platform_overrides": {
                    "windows": {"affected_packages": ["c/bounded-json"]}
                },
            }
        )
        self.assertIn("windows-2025", out["build_matrix"])

    def test_unreadable_or_unbounded_plan_fails_closed(self):
        for plan, missing in [(None, True), (None, False), ({}, False)]:
            with self.subTest(plan=plan, missing=missing):
                out = self.plan(plan, missing=missing)
                self.assertEqual(out["needs_c_bounded_json_windows"], "true")
                self.assertIn("windows-2025", out["build_matrix"])

    def test_existing_windows_reasons_remain_independent(self):
        for requirement in ("NEEDS_RUST", "NEEDS_OCAML"):
            with self.subTest(requirement=requirement):
                out = self.plan(
                    {"affected_packages": [], "packages": []},
                    **{requirement: "true"},
                )
                self.assertEqual(out["needs_c_bounded_json_windows"], "false")
                self.assertIn("windows-2025", out["build_matrix"])

    def test_requirement_wires_bootstrap_execution_and_required_rollup(self):
        self.assertIn(
            "needs_c_bounded_json_windows: ${{ steps.build-matrix.outputs.needs_c_bounded_json_windows }}",
            CI,
        )
        bootstrap = CI.split("      - name: Set up MSVC (", 1)[1].split(
            "      - name:", 1
        )[0]
        self.assertIn(
            "needs.detect.outputs.needs_c_bounded_json_windows == 'true'", bootstrap
        )
        native = CI.split("      - name: Validate bounded C JSON with MSVC\n", 1)[
            1
        ].split("      - name:", 1)[0]
        self.assertIn("runner.os == 'Windows'", native)
        self.assertIn("ISO_REQUIRE: cl", native)
        self.assertIn("-File tools/selftest.ps1", native)
        self.assertIn("-File tools/run.ps1", native)
        self.assertEqual(native.count("if ($LASTEXITCODE -ne 0)"), 2)
        self.assertNotIn("continue-on-error", native)
        rollup = CI.split("\n  ci-gate:\n", 1)[1]
        self.assertIn("build", rollup.split("runs-on:", 1)[0])
        self.assertIn("BUILD_RESULT: ${{ needs.build.result }}", rollup)
        self.assertIn('"$BUILD_RESULT"', rollup)

    def test_adaptive_pr_wiring_uses_strict_incremental_workers_and_required_matrix(self):
        detect = CI.split("      - name: Detect needed languages and emit build plan\n", 1)[1].split(
            "      - name:", 1
        )[0]
        self.assertIn('if [ "$EVENT_NAME" = "pull_request" ]; then', detect)
        self.assertIn("adaptive_pr_shard_flags=(-adaptive-pr-sharding)", detect)
        self.assertIn('"${adaptive_pr_shard_flags[@]}"', detect)

        build = CI.split("      - name: Build and test affected packages\n", 1)[1].split(
            "      - name:", 1
        )[0]
        self.assertIn("PR_SHARD_FLAGS=(-pr-shard-worker -shard-index", build)
        self.assertIn('"${PR_SHARD_FLAGS[@]}"', build)
        self.assertIn("-validate-build-files", build)
        self.assertIn("-clippy", build)
        self.assertIn("-language all", build)
        self.assertNotIn("-force", build)
        self.assertIn("matrix.sharded != true || contains(matrix.languages, 'ocaml')", CI)

        matrix = CI.split("      - name: Plan build matrix\n", 1)[1].split(
            "      - name: Upload build plan\n", 1
        )[0]
        self.assertIn("PR_SHARDED: ${{ steps.detect.outputs.pr_sharded }}", matrix)
        self.assertIn("validate_pr_shards(plan)", matrix)
        self.assertIn('"pr_shard": True', matrix)
        self.assertIn('"sharded": False', matrix)

        rollup = CI.split("\n  ci-gate:\n", 1)[1]
        self.assertIn("PR_SHARDED: ${{ needs.detect.outputs.pr_sharded }}", rollup)
        self.assertIn('if [ "$PR_SHARDED" = "true" ] && [ "$BUILD_RESULT" != "success" ]; then', rollup)


if __name__ == "__main__":
    unittest.main()
