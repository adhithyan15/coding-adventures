"""The production matrix must run selected VOS Cargo tests on Windows."""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path
from typing import ClassVar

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

# ── Split Windows PR legs (build-plan-sharding.md, "Adaptive Windows
#    pull-request sharding"; ci-gate-registry.md, amended 2026-12-22) ──────
#
# When the Windows PR leg is split, the steps that do not depend on which
# packages a shard builds run on exactly one Windows row, the *primary* row:
# the unsharded row, or Windows PR shard 0. Their `if:` ends with this
# conjunct, and the matrix planner asserts there is exactly one such row.
PRIMARY_ROW = "(matrix.pr_shard != true || matrix.shard_index == 0)"

# Every build-job step whose condition selects Windows, by what it does.
# One-off steps run a fixed suite or a selection that does not depend on the
# shard; per-row steps set up the runner or diagnose its checkout, and every
# shard needs them. A new Windows step fails test_every_windows_step_is_classified
# until it is put in one of the two sets.
ONE_OFF_WINDOWS_STEPS = (
    "Test ADJ Windows Job containment",
    "Test MSVC environment bootstrap",
    "Validate bounded C JSON with MSVC",
    "Validate native C dense training with MSVC",
    "Validate bounded C++ JSON with MSVC",
    "Validate native C++ dense training with MSVC",
    "Run selected VOS core Rust packages on native Windows",
    "Verify VOS core Windows runtime selector and outcome",
    "Test Warrant negative-control wrapper on Windows",
    "Report native Windows Warrant PID relation",
    "Build and test affected Swift packages on Windows",
    "Test LANG Windows native execution",
    "Build and test Venture Windows acceptance",
    "Build concrete Mosaic TaskApp WinUI shell",
    "Resize the WinUI layout-variants fixture (UI48 §7.11)",
    "Round-trip Rust engine through standard XAML binding",
    "Check the XAML platform library headless",
    "Upload failed Mosaic TaskApp WinUI diagnostics",
    "Clippy Windows-only Rust crates",
)
PER_ROW_WINDOWS_STEPS = (
    "Diagnose tracked root Cargo config after checkout (Windows)",
    # #21681: every row's .git is narrowed before any package takes a D174 lease.
    "Protect the Git directory ACL for the D174 lease (Windows)",
    "Set up Python",
    "Select Forme MSVC setup for this worker",
    "Set up MSVC (Lua + C/C++ + Venture + LANG)",
    "Set up LuaRocks (Windows)",
    "Install Lua test tools (Windows)",
    "Export the LuaRocks module paths (Windows)",
    "Set up Rust",
    "Add the Windows GNU Rust target for Ruby native extensions",
    "Set up Swift (Windows)",
    "Re-promote the compatible Visual Studio Clang after Swift setup",
    "Disable long-lived Gradle services on Windows CI",
    "Set up .NET",
    # Every shard that builds TypeScript runs npm, and the Kiln npm plugin
    # pins npm 11.13.0 beside node (KILN22), so each row needs the swap.
    "Replace the npm beside node.exe (Windows)",
    "Restore selected Ruby to Windows PATH",
    "Normalize Windows PATH before build steps",
    "Verify the Windows C toolchain for cgo",
    "Diagnose tracked root Cargo config after setup (Windows)",
    "Diagnose tracked root Cargo config before Go tests (Windows)",
)


def build_job_conditions(workflow: str) -> dict[str, str]:
    """Map each build-job step name to its one-line `if:` ("" when none)."""
    job = workflow.split("\n  build:\n", 1)[1]
    job = job.split("\n  go-build-tool-native-resolver:\n", 1)[0]
    conditions: dict[str, str] = {}
    current = None
    for line in job.splitlines():
        if line.startswith("      - name: "):
            current = line[len("      - name: "):]
            if current in conditions:
                raise AssertionError(f"duplicate build step name {current!r}")
            conditions[current] = ""
        elif current is not None and line.startswith("        if: ") and not conditions[current]:
            conditions[current] = line[len("        if: "):]
    return conditions


class _RowExpression:
    """Evaluate the matrix part of a GitHub Actions condition for one row.

    Supports exactly what a row predicate needs: `matrix.<field>`, `true`,
    `false`, integers, `==`, `!=`, `&&`, `||` and parentheses. Anything else
    is an error, so a mutation cannot hide behind unsupported syntax."""

    TOKEN = re.compile(r"\s*(\(|\)|&&|\|\||==|!=|matrix\.[a-z_]+|true|false|-?[0-9]+)")

    def __init__(self, text: str) -> None:
        self.tokens: list[str] = []
        position = 0
        while position < len(text):
            match = self.TOKEN.match(text, position)
            if not match:
                raise ValueError(f"unsupported row expression near {text[position:]!r}")
            self.tokens.append(match.group(1))
            position = match.end()
            while position < len(text) and text[position].isspace():
                position += 1

    def evaluate(self, row: dict) -> bool:
        self.row, self.position = row, 0
        value = self._or()
        if self.position != len(self.tokens):
            raise ValueError("trailing tokens in row expression")
        return bool(value)

    def _next(self) -> str:
        token = self.tokens[self.position]
        self.position += 1
        return token

    def _peek(self) -> str | None:
        return self.tokens[self.position] if self.position < len(self.tokens) else None

    def _or(self):
        value = self._and()
        while self._peek() == "||":
            self._next()
            right = self._and()
            value = value or right
        return value

    def _and(self):
        value = self._compare()
        while self._peek() == "&&":
            self._next()
            right = self._compare()
            value = value and right
        return value

    def _compare(self):
        left = self._atom()
        if self._peek() in ("==", "!="):
            operator = self._next()
            right = self._atom()
            return (left == right) if operator == "==" else (left != right)
        return left

    def _atom(self):
        token = self._next()
        if token == "(":
            value = self._or()
            if self._next() != ")":
                raise ValueError("unbalanced parentheses")
            return value
        if token.startswith("matrix."):
            return self.row.get(token[len("matrix."):])
        if token in ("true", "false"):
            return token == "true"
        return int(token)


def row_predicate(condition: str) -> str:
    """The trailing ` && (...)` conjunct of a condition, which must be the
    only part of it that reads `matrix.`."""
    head, separator, tail = condition.rpartition(" && ")
    if not separator or "matrix." in head or not tail.startswith("("):
        raise AssertionError(f"condition has no trailing row predicate: {condition!r}")
    return tail


def one_off_step_violations(workflow: str, rows: list[dict]) -> list[str]:
    """Each one-off step must run on exactly one of the given Windows rows."""
    conditions = build_job_conditions(workflow)
    windows_rows = [row for row in rows if row["os"] == "windows-2025"]
    problems = []
    for name in ONE_OFF_WINDOWS_STEPS:
        condition = conditions.get(name)
        if condition is None:
            problems.append(f"{name}: step is missing")
            continue
        try:
            predicate = _RowExpression(row_predicate(condition))
            running = [row for row in windows_rows if predicate.evaluate(row)]
        except (AssertionError, ValueError) as error:
            problems.append(f"{name}: {error}")
            continue
        if windows_rows and len(running) != 1:
            problems.append(f"{name}: runs on {len(running)} of {len(windows_rows)} Windows rows")
    return problems


def windows_split_plan(shard_count: int = 2, *, affected: list[str] | None = None) -> dict:
    """A plan whose Windows leg selected `shard_count` shards and whose Linux
    leg did not, with all five VOS core packages affected on Windows."""
    affected = list(affected or CORE)
    packages = [{"name": name, "language": "rust"} for name in affected]
    per_shard = -(-len(affected) // shard_count)
    shards = []
    for index in range(shard_count):
        names = affected[index * per_shard:(index + 1) * per_shard]
        shards.append({
            "index": index,
            "assigned_packages": names,
            "package_names": names,
            "languages_needed": {"rust": True},
        })
    return {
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
        "windows_pr_sharding_selected": True,
        "windows_pr_shards": shards,
    }


class VosCoreWindowsCITests(unittest.TestCase):
    def run_matrix(self, plan: object, **flags: str) -> subprocess.CompletedProcess[str]:
        env = {
            key: value
            for key, value in os.environ.items()
            if not key.startswith(("NEEDS_", "RUN_", "FULL_BUILD", "BUILD_SHARDS", "PR_SHARDED", "WINDOWS_PR_SHARDED"))
        }
        env.update(FULL_BUILD="false", EVENT_NAME="pull_request", PR_SHARDED="false", WINDOWS_PR_SHARDED="false")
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
            "  if needs_windows():\n    entries.extend(windows_candidates)",
            "  if False:\n    entries.extend(windows_candidates)",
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
            self.assertIn("exactly one primary Windows PR row", result.stderr)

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
                self.assertFalse(windows[0]["pr_shard"])
                self.assertEqual(windows[0]["shard_index"], -1)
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
        self.assertIn(
            "        if: runner.os == 'Windows' && needs.detect.outputs.vos_core_windows_required == 'true' && "
            + PRIMARY_ROW + "\n",
            RUNTIME_BLOCK,
        )
        self.assertIn(
            "        if: always() && runner.os == 'Windows' && github.event_name == 'pull_request' && "
            "needs.detect.outputs.full_build != 'true' && " + PRIMARY_ROW + "\n",
            OUTCOME_BLOCK,
        )
        self.assertIn(
            "|| (runner.os == 'Windows' && needs.detect.outputs.vos_core_windows_required == 'true')",
            CI,
        )
        planner = MATRIX_SCRIPT.split("if incremental_pr and vos_core_windows_required:", 1)[1]
        self.assertIn("exactly one primary Windows PR row", planner)
        rollup = CI.split("\n  ci-gate:\n", 1)[1]
        self.assertIn("VOS_CORE_WINDOWS_REQUIRED: ${{ needs.detect.outputs.vos_core_windows_required }}", rollup)
        self.assertIn('if [ "$VOS_CORE_WINDOWS_REQUIRED" = "true" ] && [ "$BUILD_RESULT" != "success" ]; then', rollup)


class WindowsPrShardMatrixTests(unittest.TestCase):
    """A split Windows PR leg: rows, the primary row, and fail-closed planning."""

    # Large Windows changes reach the package build step through one of these
    # (here Swift); NEEDS_RUST alone adds the Windows leg but not that step.
    BUILD_STEP_FLAGS: ClassVar[dict[str, str]] = {"NEEDS_RUST": "true", "NEEDS_SWIFT": "true"}

    def run_matrix(self, plan, script=MATRIX_SCRIPT, **flags):
        if script is MATRIX_SCRIPT:
            return VosCoreWindowsCITests.run_matrix(self, plan, **flags)
        env = {
            key: value
            for key, value in os.environ.items()
            if not key.startswith(("NEEDS_", "RUN_", "FULL_BUILD", "BUILD_SHARDS", "PR_SHARDED", "WINDOWS_PR_SHARDED"))
        }
        env.update(FULL_BUILD="false", EVENT_NAME="pull_request", PR_SHARDED="false", WINDOWS_PR_SHARDED="false")
        env.update(flags)
        with tempfile.TemporaryDirectory() as directory:
            Path(directory, "build-plan.json").write_text(json.dumps(plan), encoding="utf-8")
            return subprocess.run(
                [sys.executable, "-c", script],
                cwd=directory,
                env=env,
                capture_output=True,
                text=True,
                timeout=30,
                check=False,
            )

    def matrix(self, plan, **flags):
        result = self.run_matrix(plan, **flags)
        self.assertEqual(result.returncode, 0, result.stderr)
        return dict(line.split("=", 1) for line in result.stdout.splitlines())

    def test_large_windows_change_splits_and_runs_one_offs_on_shard_zero_only(self):
        for shard_count in (2, 3):
            with self.subTest(shard_count=shard_count):
                out = self.matrix(windows_split_plan(shard_count), WINDOWS_PR_SHARDED="true", **self.BUILD_STEP_FLAGS)
                rows = json.loads(out["build_matrix"])
                windows = [row for row in rows if row["os"] == "windows-2025"]
                self.assertEqual(len(windows), shard_count)
                self.assertEqual(
                    windows,
                    [
                        {
                            "os": "windows-2025",
                            "label": f"windows-2025 pr-shard-{index + 1}-of-{shard_count}",
                            "sharded": False,
                            "pr_shard": True,
                            "shard_index": index,
                            "package_count": len(windows_split_plan(shard_count)["windows_pr_shards"][index]["package_names"]),
                            "languages": ["rust"],
                        }
                        for index in range(shard_count)
                    ],
                )
                # Linux was not split: its row is exactly today's row.
                self.assertIn(
                    {"os": "ubuntu-latest", "label": "ubuntu-latest", "sharded": False, "pr_shard": False, "shard_index": -1},
                    rows,
                )
                self.assertEqual(out["windows_pr_sharded"], "true")
                self.assertEqual(out["pr_sharded"], "false")
                self.assertEqual(out["vos_core_windows_required"], "true")
                self.assertEqual(json.loads(out["vos_core_windows_packages"]), CORE)
                self.assertEqual(one_off_step_violations(CI, rows), [])

    def test_both_legs_split_on_their_own_partitions(self):
        plan = windows_split_plan(3)
        plan["pr_sharding_selected"] = True
        plan["pr_shards"] = [
            {"index": 0, "assigned_packages": CORE[:2], "package_names": CORE[:2], "languages_needed": {"rust": True}},
            {"index": 1, "assigned_packages": CORE[2:], "package_names": CORE[2:], "languages_needed": {"rust": True}},
        ]
        out = self.matrix(plan, PR_SHARDED="true", WINDOWS_PR_SHARDED="true", **self.BUILD_STEP_FLAGS)
        rows = json.loads(out["build_matrix"])
        labels = [row["label"] for row in rows]
        self.assertEqual(
            [label for label in labels if label.startswith("ubuntu-latest")],
            ["ubuntu-latest pr-shard-1-of-2", "ubuntu-latest pr-shard-2-of-2"],
        )
        self.assertEqual(
            [label for label in labels if label.startswith("windows-2025")],
            [f"windows-2025 pr-shard-{index}-of-3" for index in (1, 2, 3)],
        )
        # 2 Linux + 1 macOS + 3 Windows; the cap is 3 + 1 + 3 = 7.
        self.assertLessEqual(len(rows), 7)
        self.assertEqual(one_off_step_violations(CI, rows), [])

    def test_small_or_unsplit_windows_change_keeps_todays_single_row(self):
        out = self.matrix({"affected_packages": [CORE[0]]})
        rows = json.loads(out["build_matrix"])
        windows = [row for row in rows if row["os"] == "windows-2025"]
        self.assertEqual(
            windows,
            [{"os": "windows-2025", "label": "windows-2025", "sharded": False, "pr_shard": False, "shard_index": -1}],
        )
        self.assertEqual(out["windows_pr_sharded"], "false")
        self.assertEqual(one_off_step_violations(CI, rows), [])

    def test_split_without_the_windows_package_build_step_keeps_one_row(self):
        # Rust alone adds the Windows leg but not its package build step:
        # shard rows would only repeat setup, so the planner keeps one row.
        out = self.matrix(windows_split_plan(2), WINDOWS_PR_SHARDED="true", NEEDS_RUST="true")
        rows = json.loads(out["build_matrix"])
        windows = [row for row in rows if row["os"] == "windows-2025"]
        self.assertEqual(len(windows), 1)
        self.assertIs(windows[0]["pr_shard"], False)
        self.assertEqual(out["windows_pr_sharded"], "false")

    def test_windows_split_fails_closed(self):
        def broken(mutate):
            plan = windows_split_plan(2)
            mutate(plan)
            return plan

        cases = {
            "duplicate index": broken(lambda plan: plan["windows_pr_shards"][1].update(index=0)),
            "one shard": broken(lambda plan: plan.update(windows_pr_shards=plan["windows_pr_shards"][:1])),
            "assignment missing": broken(lambda plan: plan["windows_pr_shards"][1]["assigned_packages"].pop()),
            "not closed under Windows edges": broken(
                lambda plan: plan["platform_overrides"]["windows"].update(dependency_edges=[[CORE[0], CORE[4]]])
            ),
            "malformed Windows state": broken(lambda plan: plan["platform_overrides"].update(windows="bad")),
            "forced": broken(lambda plan: plan.update(force=True)),
            "not selected in plan": broken(lambda plan: plan.update(windows_pr_sharding_selected=False)),
        }
        for name, plan in cases.items():
            with self.subTest(case=name):
                result = self.run_matrix(plan, WINDOWS_PR_SHARDED="true", **self.BUILD_STEP_FLAGS)
                self.assertNotEqual(result.returncode, 0, result.stdout)

        with self.subTest(case="plan selected but detect did not report it"):
            result = self.run_matrix(windows_split_plan(2), WINDOWS_PR_SHARDED="false", **self.BUILD_STEP_FLAGS)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("detect did not report them", result.stderr)

        with self.subTest(case="unreadable plan"):
            with tempfile.TemporaryDirectory() as directory:
                env = {**os.environ, "FULL_BUILD": "false", "EVENT_NAME": "pull_request",
                       "PR_SHARDED": "false", "WINDOWS_PR_SHARDED": "true", "NEEDS_SWIFT": "true"}
                result = subprocess.run(
                    [sys.executable, "-c", MATRIX_SCRIPT], cwd=directory, env=env,
                    capture_output=True, text=True, timeout=30, check=False,
                )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("persisted build plan is unreadable", result.stderr)

        with self.subTest(case="forced full build"):
            result = self.run_matrix({"affected_packages": None}, FULL_BUILD="true", EVENT_NAME="schedule",
                                     WINDOWS_PR_SHARDED="true", BUILD_SHARDS="[]")
            self.assertNotEqual(result.returncode, 0)

    def test_planner_mutation_dropping_the_primary_row_is_rejected(self):
        # Negative control: shard rows numbered from 1 leave no row on which
        # the VOS runtime and the other one-off steps would run.
        mutated = MATRIX_SCRIPT.replace('"shard_index": index,', '"shard_index": index + 1,')
        self.assertNotEqual(mutated, MATRIX_SCRIPT, "mutation did not match the production planner")
        result = self.run_matrix(windows_split_plan(2), script=mutated, WINDOWS_PR_SHARDED="true", **self.BUILD_STEP_FLAGS)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("exactly one primary", result.stderr)

    def test_planner_mutation_making_two_rows_primary_is_rejected(self):
        # Negative control: Windows shard rows that lose their pr_shard marker
        # would each run the VOS runtime and every other one-off step.
        mutated = MATRIX_SCRIPT.replace('"pr_shard": True,', '"pr_shard": goos != "windows",')
        self.assertNotEqual(mutated, MATRIX_SCRIPT, "mutation did not match the production planner")
        result = self.run_matrix(windows_split_plan(2), script=mutated, WINDOWS_PR_SHARDED="true", **self.BUILD_STEP_FLAGS)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("exactly one primary", result.stderr)

    def test_primary_row_is_required_even_without_vos_packages(self):
        # The VOS check above only fires when a VOS core package is affected.
        # A split of unrelated packages still carries the other one-off steps,
        # so the general primary-row assertion must reject the same mutations.
        plan = windows_split_plan(2, affected=["go/a", "go/b", "go/c"])
        out = self.matrix(plan, WINDOWS_PR_SHARDED="true", **self.BUILD_STEP_FLAGS)
        self.assertEqual(out["vos_core_windows_required"], "false")
        self.assertEqual(one_off_step_violations(CI, json.loads(out["build_matrix"])), [])
        for name, old, new in (
            ("no primary row", '"shard_index": index,', '"shard_index": index + 1,'),
            ("two primary rows", '"pr_shard": True,', '"pr_shard": goos != "windows",'),
        ):
            with self.subTest(mutation=name):
                mutated = MATRIX_SCRIPT.replace(old, new)
                self.assertNotEqual(mutated, MATRIX_SCRIPT)
                result = self.run_matrix(plan, script=mutated, WINDOWS_PR_SHARDED="true", **self.BUILD_STEP_FLAGS)
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("Windows PR rows must contain exactly one primary row", result.stderr)

    def test_one_off_step_condition_mutations_are_rejected(self):
        split_rows = json.loads(
            self.matrix(windows_split_plan(2), WINDOWS_PR_SHARDED="true", **self.BUILD_STEP_FLAGS)["build_matrix"]
        )
        single_rows = json.loads(self.matrix({"affected_packages": [CORE[0]]})["build_matrix"])
        original = "      - name: Test ADJ Windows Job containment\n        if: runner.os == 'Windows' && " + PRIMARY_ROW + "\n"
        self.assertIn(original, CI)
        mutations = {
            # Skipped on every shard (and on the unsharded row).
            "runs on no row": "(matrix.pr_shard != true && matrix.shard_index == 0)",
            # Skipped on every PR shard, kept on the unsharded row.
            "skips every PR shard": "(matrix.pr_shard != true || matrix.shard_index == 9)",
            # Repeated on every shard.
            "runs on every row": "(matrix.pr_shard != true || matrix.shard_index != 99)",
        }
        for name, predicate in mutations.items():
            with self.subTest(mutation=name):
                mutated = CI.replace(original, original.replace(PRIMARY_ROW, predicate))
                self.assertNotEqual(mutated, CI)
                problems = one_off_step_violations(mutated, split_rows) + one_off_step_violations(mutated, single_rows)
                self.assertTrue(
                    any(problem.startswith("Test ADJ Windows Job containment:") for problem in problems),
                    problems,
                )
        dropped = CI.replace(original, "      - name: Test ADJ Windows Job containment\n        if: runner.os == 'Windows'\n")
        self.assertTrue(one_off_step_violations(dropped, split_rows))
        vos = "needs.detect.outputs.vos_core_windows_required == 'true' && " + PRIMARY_ROW
        self.assertIn(vos, CI)
        vos_dropped = CI.replace(vos, "needs.detect.outputs.vos_core_windows_required == 'true'")
        self.assertTrue(
            any(problem.startswith("Run selected VOS core") for problem in one_off_step_violations(vos_dropped, split_rows))
        )

    def test_every_windows_step_is_classified(self):
        conditions = build_job_conditions(CI)
        self.assertFalse(set(ONE_OFF_WINDOWS_STEPS) & set(PER_ROW_WINDOWS_STEPS))
        windows_steps = {name for name, condition in conditions.items() if "runner.os == 'Windows'" in condition}
        self.assertEqual(windows_steps, set(ONE_OFF_WINDOWS_STEPS) | set(PER_ROW_WINDOWS_STEPS))
        for name in ONE_OFF_WINDOWS_STEPS:
            self.assertTrue(conditions[name].endswith(" && " + PRIMARY_ROW), (name, conditions[name]))
            self.assertEqual(conditions[name].count("matrix."), 2, name)
        for name in PER_ROW_WINDOWS_STEPS:
            self.assertNotIn("matrix.pr_shard", conditions[name], name)

        # Negative control: an unclassified Windows step is noticed.
        anchor = "      - name: Normalize Windows PATH before build steps\n"
        self.assertIn(anchor, CI)
        extra = CI.replace(anchor, "      - name: New Windows check\n        if: runner.os == 'Windows'\n        run: echo\n\n" + anchor)
        extra_steps = {name for name, condition in build_job_conditions(extra).items() if "runner.os == 'Windows'" in condition}
        self.assertNotEqual(extra_steps, set(ONE_OFF_WINDOWS_STEPS) | set(PER_ROW_WINDOWS_STEPS))

    def test_split_rows_require_the_windows_package_build_step(self):
        """WINDOWS_PACKAGE_BUILD_FLAGS must name exactly the outputs the
        Windows `Build and test affected packages` condition reads."""

        def build_step_outputs(workflow: str) -> set[str]:
            condition = build_job_conditions(workflow)["Build and test affected packages"]
            windows_part = condition.split("(runner.os != 'Windows' || ", 1)[1]
            return set(re.findall(r"needs\.detect\.outputs\.([a-z_0-9]+) == 'true'", windows_part))

        env_outputs = dict(
            re.findall(
                r"^          ([A-Z_]+): \$\{\{ steps\.[a-z-]+\.outputs\.([a-z_0-9]+) \}\}$",
                MATRIX_BLOCK.split("        run: |\n", 1)[0],
                re.MULTILINE,
            )
        )
        flags = re.search(r"WINDOWS_PACKAGE_BUILD_FLAGS = \(\n(.*?)\n\)", MATRIX_SCRIPT, re.DOTALL)
        self.assertIsNotNone(flags)
        planner_outputs = {env_outputs[name] for name in re.findall(r'"([A-Z_]+)"', flags.group(1))}
        self.assertEqual(planner_outputs, build_step_outputs(CI))

        # Negative control: a condition that gains a selector the planner
        # does not know about is reported.
        condition = build_job_conditions(CI)["Build and test affected packages"]
        self.assertEqual(CI.count("        if: " + condition + "\n"), 1)
        widened = CI.replace(
            "        if: " + condition + "\n",
            "        if: " + condition[:-1] + " || needs.detect.outputs.needs_rust == 'true')\n",
        )
        self.assertNotEqual(widened, CI)
        self.assertNotEqual(planner_outputs, build_step_outputs(widened))

    def test_windows_split_is_wired_from_detect_to_gate(self):
        self.assertIn("      windows_pr_sharded: ${{ steps.detect.outputs.windows_pr_sharded }}\n", CI)
        self.assertIn("          WINDOWS_PR_SHARDED: ${{ steps.detect.outputs.windows_pr_sharded }}\n", MATRIX_BLOCK)
        self.assertIn('validate_pr_shards(plan, "windows")', MATRIX_SCRIPT)
        self.assertIn(
            '"windows": ("Windows", "windows_pr_sharding_selected", "windows_pr_shards", "windows-2025"),',
            MATRIX_SCRIPT,
        )
        build = CI.split("      - name: Build and test affected packages\n", 1)[1].split("      - name:", 1)[0]
        self.assertIn('PR_SHARD_FLAGS=(-pr-shard-worker -shard-index "${{ matrix.shard_index }}")', build)
        self.assertIn("timeout-minutes: ${{ matrix.os == 'windows-2025' && 360 || 300 }}", build)
        rollup = CI.split("\n  ci-gate:\n", 1)[1]
        self.assertIn("          WINDOWS_PR_SHARDED: ${{ needs.detect.outputs.windows_pr_sharded }}\n", rollup)
        self.assertIn('if [ "$WINDOWS_PR_SHARDED" = "true" ] && [ "$BUILD_RESULT" != "success" ]; then', rollup)


if __name__ == "__main__":
    unittest.main()
