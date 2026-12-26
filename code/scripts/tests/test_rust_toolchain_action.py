"""Run the script inside .github/actions/rust-toolchain against a fake rustup.

The action is the only thing between a workflow and the compiler that builds our
releases, so its behaviour is tested, not just its shape: the real ``run:`` text
is executed with stand-in ``rustup`` and ``rustc`` programs that only record how
they were called. Nothing is installed and no network is used.
"""

from __future__ import annotations

import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[3]
ACTION = ROOT / ".github/actions/rust-toolchain/action.yml"


class CallSiteTests(unittest.TestCase):
    def test_every_caller_checks_out_the_repository_first(self) -> None:
        # A local action is read from the job's workspace: without an earlier
        # checkout (into the workspace root) the step cannot even start.
        seen = 0
        for path in sorted((ROOT / ".github/workflows").glob("*.yml")):
            document = yaml.safe_load(path.read_text(encoding="utf-8"))
            for name, job in document["jobs"].items():
                checked_out = False
                for step in job.get("steps") or []:
                    uses = str(step.get("uses", ""))
                    if uses.startswith("actions/checkout@"):
                        checked_out |= "path" not in step.get("with", {})
                    if uses == "./.github/actions/rust-toolchain":
                        seen += 1
                        with self.subTest(workflow=path.name, job=name):
                            self.assertTrue(checked_out)
        self.assertGreater(seen, 0)


@unittest.skipIf(os.name == "nt" or shutil.which("bash") is None, "needs a POSIX bash")
class RustToolchainActionTests(unittest.TestCase):
    def setUp(self) -> None:
        self.document = yaml.safe_load(ACTION.read_text(encoding="utf-8"))
        (self.step,) = self.document["runs"]["steps"]

    def run_action(
        self, toolchain: str, components: str = "", targets: str = "", **extra: str
    ) -> tuple[subprocess.CompletedProcess, list[str], str]:
        """Return the process, the rustup calls it made, and its GITHUB_ENV."""
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            calls = directory / "calls"
            github_env = directory / "github-env"
            calls.touch()
            github_env.touch()
            for program in ("rustup", "rustc"):
                fake = directory / program
                fake.write_text(
                    f'#!/bin/sh\necho "{program} $*" >> "{calls}"\n', encoding="utf-8"
                )
                fake.chmod(0o755)
            env = {
                "PATH": f"{directory}{os.pathsep}{os.environ['PATH']}",
                "GITHUB_ENV": str(github_env),
                "TOOLCHAIN": toolchain,
                "COMPONENTS": components,
                "TARGETS": targets,
                **extra,
            }
            result = subprocess.run(
                ["bash", "-c", self.step["run"]],
                env=env, cwd=directory, capture_output=True, text=True, check=False,
            )
            return (
                result,
                calls.read_text(encoding="utf-8").splitlines(),
                github_env.read_text(encoding="utf-8"),
            )

    def test_inputs_reach_the_script_only_through_env(self) -> None:
        self.assertNotIn("${{", self.step["run"])
        for name in ("toolchain", "components", "targets"):
            self.assertEqual(
                self.step["env"][name.upper()], f"${{{{ inputs.{name} }}}}"
            )

    def test_installs_adds_and_selects_the_toolchain(self) -> None:
        result, calls, env = self.run_action(
            "1.100.0", "clippy, rustfmt", "aarch64-apple-darwin,x86_64-apple-darwin"
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        add = "--toolchain 1.100.0"
        self.assertEqual(
            calls,
            [
                "rustup toolchain install 1.100.0 --profile minimal --no-self-update",
                f"rustup component add {add} clippy",
                f"rustup component add {add} rustfmt",
                f"rustup target add {add} aarch64-apple-darwin",
                f"rustup target add {add} x86_64-apple-darwin",
                "rustup default 1.100.0",
                "rustc +1.100.0 --version --verbose",
            ],
        )
        self.assertEqual(env, "CARGO_INCREMENTAL=0\nCARGO_TERM_COLOR=always\n")

    def test_empty_lists_and_existing_cargo_settings_are_left_alone(self) -> None:
        result, calls, env = self.run_action(
            "nightly-2026-11-10", CARGO_INCREMENTAL="1", CARGO_TERM_COLOR="never"
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(calls), 3)
        self.assertEqual(env, "")

    def test_unsafe_or_floating_inputs_install_nothing(self) -> None:
        for toolchain, components, targets in (
            ("", "", ""),
            ("stable", "", ""),
            ("nightly", "", ""),
            ("1.100", "", ""),
            ("1.100.0; id", "", ""),
            ("1.100.0\n1.0.0", "", ""),
            ("1.100.0", "--force", ""),
            ("1.100.0", "clippy;id", ""),
            ("1.100.0", "", "$(id)"),
            ("1.100.0", "", "*"),
            ("1.100.0", "", "ok\n-x"),
        ):
            with self.subTest(inputs=(toolchain, components, targets)):
                result, calls, env = self.run_action(toolchain, components, targets)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn("::error::rust-toolchain:", result.stderr)
                self.assertEqual((calls, env), ([], ""))


if __name__ == "__main__":
    unittest.main()
