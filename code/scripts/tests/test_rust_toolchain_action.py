"""Run the script inside .github/actions/rust-toolchain against a fake rustup.

The action is the only thing between a workflow and the compiler that builds our
releases, so its behaviour is tested, not just its shape: the real ``run:`` text
is executed with stand-in ``rustup`` and ``rustc`` programs that only record how
they were called. Nothing is installed and no network is used.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[3]
ACTION = ROOT / ".github/actions/rust-toolchain/action.yml"


def provides_local_actions(step: dict, env: dict | None = None) -> bool:
    """Does this step certainly put `.github/actions` in the workspace root?

    A checkout that may be skipped (`if:`), that fetches another repository,
    that lands in a subdirectory, or whose sparse patterns leave the directory
    out, cannot be counted on.

    Sparse patterns may come from an expression. Which of its branches runs is
    not known here, so every pattern set it could yield must be enough on its
    own: each `env` variable it names and each non-empty string literal it
    could yield (an empty result means a full checkout). A literal compared
    with `==` or `!=` is only ever tested, never yielded, so it is skipped. An
    expression naming no variable cannot be judged, so it does not count.
    """
    if not str(step.get("uses", "")).startswith("actions/checkout@"):
        return False
    options = step.get("with") or {}
    if "if" in step or "path" in options or "repository" in options:
        return False
    cone = options.get("sparse-checkout-cone-mode") is not False
    sparse = str(options.get("sparse-checkout", ""))
    if "${{" not in sparse:
        return patterns_include_actions(sparse, cone)
    names = re.findall(r"\benv\.(\w+)", sparse)
    if not names or any(name not in (env or {}) for name in names):
        return False
    values = re.sub(r"[=!]=\s*'[^']*'|'[^']*'\s*[=!]=", " ", sparse)
    literals = [text for text in re.findall(r"'([^']*)'", values) if text]
    candidates = [str(env[name]) for name in names] + literals
    return all(patterns_include_actions(text, cone) for text in candidates)


def patterns_include_actions(sparse: str, cone: bool) -> bool:
    """Do these sparse-checkout lines keep `.github/actions`?

    No lines at all is a full checkout. In cone mode the lines are directories;
    otherwise they are gitignore-like, where `/*` takes everything and a `!`
    line takes something away again.
    """
    patterns = [p.strip() for p in sparse.splitlines() if p.strip()]
    if not patterns:
        return True
    for pattern in patterns:
        excluded = pattern.lstrip("!").lstrip("/")
        if pattern.startswith("!") and excluded.startswith((".github", "*")):
            return False
    wanted = {".github", ".github/actions", ".github/actions/rust-toolchain"}
    everything = not cone and "/*" in patterns
    return everything or any(p.strip("/") in wanted for p in patterns)


class CallSiteTests(unittest.TestCase):
    def test_only_an_unconditional_full_enough_checkout_counts(self) -> None:
        checkout = {"uses": "actions/checkout@v7"}
        env = {"LEAN": "/*\n!/code/big/\n", "NARROW": "/code/\n"}
        for options in (
            {},
            {"persist-credentials": False},
            {"sparse-checkout": "code\n.github/actions\n"},
            {"sparse-checkout": "/.github/"},
            {"sparse-checkout": "${{ env.LEAN }}", "sparse-checkout-cone-mode": False},
            {"sparse-checkout": "${{ x && env.LEAN || '' }}",
             "sparse-checkout-cone-mode": False},
            {"sparse-checkout": "${{ !(x == 'true' || 'y' != z) && env.LEAN || '' }}",
             "sparse-checkout-cone-mode": False},
        ):
            with self.subTest(accepted=options):
                step = {**checkout, "with": options}
                self.assertTrue(provides_local_actions(step, env))
        for extra in (
            {"uses": "owner/checkout@v1"},
            {"if": "github.event_name == 'push'"},
            {"with": {"path": "sub"}},
            {"with": {"repository": "owner/other"}},
            {"with": {"sparse-checkout": "code\n.github/workflows\n"}},
            {"with": {"sparse-checkout": "/*\n!/.github/actions/\n",
                      "sparse-checkout-cone-mode": False}},
            {"with": {"sparse-checkout": "${{ env.NARROW }}",
                      "sparse-checkout-cone-mode": False}},
            {"with": {"sparse-checkout": "${{ x && env.LEAN || env.NARROW }}",
                      "sparse-checkout-cone-mode": False}},
            {"with": {"sparse-checkout": "${{ env.LEAN || 'code' }}",
                      "sparse-checkout-cone-mode": False}},
            {"with": {"sparse-checkout": "${{ env.UNSET }}"}},
            {"with": {"sparse-checkout": "${{ matrix.paths }}"}},
        ):
            step = {**checkout, **extra}
            with self.subTest(refused=step):
                self.assertFalse(provides_local_actions(step, env))

    def test_every_caller_checks_out_the_repository_first(self) -> None:
        # A local action is read from the job's workspace: without an earlier
        # checkout (into the workspace root) the step cannot even start.
        seen = 0
        for path in sorted((ROOT / ".github/workflows").glob("*.yml")):
            document = yaml.safe_load(path.read_text(encoding="utf-8"))
            for name, job in document["jobs"].items():
                env = {**(document.get("env") or {}), **(job.get("env") or {})}
                checked_out = False
                for step in job.get("steps") or []:
                    uses = str(step.get("uses", ""))
                    checked_out |= provides_local_actions(step, env)
                    if uses.rstrip("/") == "./.github/actions/rust-toolchain":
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
                "HOME": str(directory / "home"),
                **extra,
            }
            result = subprocess.run(
                ["bash", "-c", self.step["run"]],
                env=env, cwd=directory, capture_output=True, text=True, check=False,
            )
            return (
                result,
                calls.read_text(encoding="utf-8").splitlines(),
                github_env.read_text(encoding="utf-8").replace(temporary, "$TMP"),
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
        self.assertEqual(
            env,
            "CARGO_HOME=$TMP/home/.cargo\n"
            "CARGO_INCREMENTAL=0\nCARGO_TERM_COLOR=always\n",
        )

    def test_empty_lists_and_existing_cargo_settings_are_left_alone(self) -> None:
        result, calls, env = self.run_action(
            "nightly-2026-11-10", CARGO_HOME="/opt/cargo",
            CARGO_INCREMENTAL="1", CARGO_TERM_COLOR="never",
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(len(calls), 3)
        self.assertEqual(env, "")

    def test_cargo_home_uses_the_native_form_on_windows(self) -> None:
        result, _, env = self.run_action(
            "1.100.0", RUNNER_OS="Windows", USERPROFILE=r"C:\Users\runner",
            CARGO_HOME="",
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("CARGO_HOME=C:\\Users\\runner\\.cargo\n", env)

    def test_an_unusable_home_directory_installs_nothing(self) -> None:
        for home in ("", "/home/x\nPATH=/evil", "/home/x\r"):
            with self.subTest(home=home):
                result, calls, env = self.run_action("1.100.0", HOME=home)
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertEqual((calls, env), ([], ""))

    def test_a_rejected_value_cannot_start_a_workflow_command(self) -> None:
        for hostile in ("x\n::set-output name=a::b", "x\r::add-mask::y"):
            with self.subTest(toolchain=hostile):
                result, _, _ = self.run_action(hostile)
                self.assertEqual(result.returncode, 1)
                self.assertEqual(len(result.stderr.splitlines()), 1, result.stderr)
                self.assertTrue(result.stderr.startswith("::error::rust-toolchain:"))
                self.assertEqual(result.stdout, "")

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
