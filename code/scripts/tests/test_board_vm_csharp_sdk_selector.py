"""Tests for the exact .NET SDK decision used by the workflow."""

from __future__ import annotations

import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / "code/scripts/board_vm_csharp_sdk_selector.py"
SPEC = importlib.util.spec_from_file_location("board_vm_csharp_sdk_selector", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)
requires_csharp_sdk = MODULE.requires_csharp_sdk


class BoardVmCSharpSdkSelectorTests(unittest.TestCase):
    def test_top_level_null_and_exact_package_selection(self) -> None:
        self.assertTrue(requires_csharp_sdk({"affected_packages": None}, "linux"))
        self.assertTrue(
            requires_csharp_sdk(
                {"affected_packages": ["csharp/board-vm-protocol"]}, "linux"
            )
        )
        self.assertFalse(requires_csharp_sdk({"affected_packages": []}, "linux"))
        self.assertFalse(
            requires_csharp_sdk({"affected_packages": ["csharp/other"]}, "linux")
        )

    def test_platform_override_is_selected_in_both_directions(self) -> None:
        self.assertTrue(
            requires_csharp_sdk(
                {
                    "affected_packages": [],
                    "platform_overrides": {
                        "windows": {
                            "affected_packages": ["csharp/board-vm-protocol"]
                        }
                    },
                },
                "windows",
            )
        )
        self.assertFalse(
            requires_csharp_sdk(
                {
                    "affected_packages": ["csharp/board-vm-protocol"],
                    "platform_overrides": {"darwin": {"affected_packages": []}},
                },
                "darwin",
            )
        )

    def test_missing_override_falls_back_and_null_override_is_invalid(self) -> None:
        self.assertTrue(
            requires_csharp_sdk(
                {
                    "affected_packages": ["csharp/board-vm-protocol"],
                    "platform_overrides": {"windows": None},
                },
                "linux",
            )
        )
        with self.assertRaisesRegex(TypeError, "override must be an object"):
            requires_csharp_sdk(
                {
                    "affected_packages": [],
                    "platform_overrides": {"windows": None},
                },
                "windows",
            )

    def test_force_is_strict_and_does_not_hide_bad_state(self) -> None:
        self.assertTrue(
            requires_csharp_sdk({"force": True, "affected_packages": []}, "linux")
        )
        self.assertFalse(
            requires_csharp_sdk({"force": False, "affected_packages": []}, "linux")
        )
        with self.assertRaisesRegex(TypeError, "force must be a boolean"):
            requires_csharp_sdk({"force": "false", "affected_packages": []}, "linux")
        with self.assertRaisesRegex(ValueError, "affected_packages"):
            requires_csharp_sdk({"force": True}, "linux")

    def test_malformed_plan_data_fails_closed(self) -> None:
        malformed = (
            ([], "plan must be an object"),
            ({}, "missing affected_packages"),
            ({"affected_packages": {}}, "array of strings or null"),
            ({"affected_packages": ["csharp/board-vm-protocol", 4]}, "array of strings or null"),
            ({"affected_packages": [], "platform_overrides": []}, "platform_overrides"),
            ({"affected_packages": [], "platform_overrides": None}, "platform_overrides"),
            ({"force": True, "affected_packages": [], "platform_overrides": None}, "platform_overrides"),
            ({"affected_packages": [], "platform_overrides": {"linux": []}}, "override must be an object"),
        )
        for plan, message in malformed:
            with self.subTest(plan=plan), self.assertRaisesRegex(
                (TypeError, ValueError), message
            ):
                requires_csharp_sdk(plan, "linux")

    def test_actual_workflow_downloads_plan_before_selector_and_sdk_setup(self) -> None:
        workflow = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
        download = workflow.index("- name: Download build plan")
        selector = workflow.index("- name: Detect Board VM C# package SDK requirement")
        sdk10 = workflow.index("- name: Set up .NET 10 for the Board VM C# package")
        package_build = workflow.index("- name: Build and test affected packages")
        self.assertLess(download, selector)
        self.assertLess(selector, sdk10)
        self.assertLess(sdk10, package_build)

    def test_actual_matrix_script_wires_dotnet_to_windows_selection(self) -> None:
        workflow_path = ROOT / ".github/workflows/ci.yml"
        workflow = workflow_path.read_text(encoding="utf-8")
        matrix_start = workflow.index("      - name: Plan build matrix\n")
        upload_start = workflow.index("      - name: Upload build plan\n", matrix_start)
        matrix_step = workflow[matrix_start:upload_start]
        env_start = matrix_step.index("        env:\n")
        run_start = matrix_step.index("        run: |\n", env_start)
        matrix_env = matrix_step[env_start:run_start]
        self.assertIn(
            "          NEEDS_DOTNET: ${{ steps.toolchains.outputs.needs_dotnet }}\n",
            matrix_env,
        )

        command = "          python3 - <<'PY' >> \"$GITHUB_OUTPUT\"\n"
        script_start = matrix_step.index(command) + len(command)
        script_end = matrix_step.index("          PY\n", script_start)
        script = "\n".join(
            line[10:] if line.startswith("          ") else line
            for line in matrix_step[script_start:script_end].splitlines()
        ) + "\n"

        def run_matrix(package: str, language: str, dotnet: str | None) -> list[str]:
            with tempfile.TemporaryDirectory() as temporary:
                directory = Path(temporary)
                names = [package]
                plan = {
                    "schema_version": 1,
                    "force": False,
                    "affected_packages": names,
                    "packages": [{"name": package, "language": language}],
                    "platform_overrides": {
                        goos: {"affected_packages": names}
                        for goos in ("linux", "darwin", "windows")
                    },
                }
                (directory / "build-plan.json").write_text(
                    json.dumps(plan), encoding="utf-8"
                )
                env = {
                    "EVENT_NAME": "pull_request",
                    "FULL_BUILD": "false",
                    "CROSS_OS_FULL": "false",
                    "BUILD_SHARDS": "[]",
                    "PR_SHARDED": "false",
                    "NEEDS_SWIFT": "false",
                    "NEEDS_ELIXIR": "false",
                    "NEEDS_RUST": "false",
                    "NEEDS_OCAML": "false",
                    "NEEDS_LANG_WINDOWS": "false",
                    "NEEDS_VENTURE_WINDOWS": "false",
                    "NEEDS_MOSAIC_XAML_WINDOWS": "false",
                    "NEEDS_MOSAIC_SWIFT_RUNTIME": "false",
                    "RUN_MACOS_OS_SUITES": "false",
                    "RUN_WINDOWS_OS_SUITES": "false",
                    "RUN_WINDOWS_RECIPES": "false",
                }
                if dotnet is not None:
                    env["NEEDS_DOTNET"] = dotnet
                result = subprocess.run(
                    [sys.executable, "-I", "-B", "-S", "-c", script],
                    cwd=directory,
                    env=env,
                    check=False,
                    capture_output=True,
                    text=True,
                    timeout=5,
                )
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stderr, "")
                rows = [line for line in result.stdout.splitlines() if line.startswith("build_matrix=")]
                self.assertEqual(len(rows), 1)
                entries = json.loads(rows[0].removeprefix("build_matrix="))
                self.assertTrue(all(entry["sharded"] is False and entry["pr_shard"] is False for entry in entries))
                return [entry["os"] for entry in entries]

        self.assertEqual(
            run_matrix("csharp/board-vm-protocol", "csharp", "true"),
            ["ubuntu-latest", "macos-latest", "windows-2025"],
        )
        self.assertEqual(
            run_matrix("fsharp/other", "fsharp", "true"),
            ["ubuntu-latest", "macos-latest", "windows-2025"],
        )
        self.assertEqual(
            run_matrix("csharp/board-vm-protocol", "csharp", None),
            ["ubuntu-latest", "macos-latest"],
        )
        self.assertEqual(
            run_matrix("python/other", "python", "false"),
            ["ubuntu-latest"],
        )

    def test_cli_emits_one_workflow_value_and_preserves_failure_status(self) -> None:
        script = SCRIPT
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "plan.json"
            path.write_text(json.dumps({"affected_packages": []}), encoding="utf-8")
            good = subprocess.run(
                [sys.executable, "-I", "-B", "-S", str(script), str(path), "--goos", "linux"],
                check=False,
                capture_output=True,
                text=True,
                timeout=5,
            )
            self.assertEqual(good.returncode, 0)
            self.assertEqual(good.stdout, "required=false\n")
            self.assertEqual(good.stderr, "")

            path.write_text(
                json.dumps({"affected_packages": ["csharp/board-vm-protocol"]}),
                encoding="utf-8",
            )
            selected = subprocess.run(
                [sys.executable, "-I", "-B", "-S", str(script), str(path), "--goos", "linux"],
                check=False,
                capture_output=True,
                text=True,
                timeout=5,
            )
            self.assertEqual(selected.returncode, 0)
            self.assertEqual(selected.stdout, "required=true\n")
            self.assertEqual(selected.stderr, "")

            path.write_text(
                json.dumps({"force": "true", "affected_packages": []}),
                encoding="utf-8",
            )
            invalid_force = subprocess.run(
                [sys.executable, "-I", "-B", "-S", str(script), str(path), "--goos", "linux"],
                check=False,
                capture_output=True,
                text=True,
                timeout=5,
            )
            self.assertEqual(invalid_force.returncode, 2)
            self.assertEqual(invalid_force.stdout, "")
            self.assertEqual(
                invalid_force.stderr,
                "error: build plan force must be a boolean when present\n",
            )

            path.write_text("{", encoding="utf-8")
            bad = subprocess.run(
                [sys.executable, "-I", "-B", "-S", str(script), str(path), "--goos", "linux"],
                check=False,
                capture_output=True,
                text=True,
                timeout=5,
            )
            self.assertEqual(bad.returncode, 2)
            self.assertEqual(bad.stdout, "")
            self.assertIn("error:", bad.stderr)


if __name__ == "__main__":
    unittest.main()
