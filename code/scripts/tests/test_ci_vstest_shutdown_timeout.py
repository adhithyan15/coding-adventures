"""Pin VSTEST_TESTHOST_SHUTDOWN_TIMEOUT on every ci.yml job that runs .NET tests.

Why this exists
===============

About 230 .NET BUILD files run ``dotnet test ... /p:CollectCoverage=true
/p:Threshold=80``. coverlet.msbuild writes its hits file from the test host's
ProcessExit handler, and vstest waits only ``VSTEST_TESTHOST_SHUTDOWN_TIMEOUT``
milliseconds (100 when unset; ``ProxyOperationManager.Close`` in
microsoft/vstest) for the test host to exit before killing it. When the kill
wins, the hits are lost, coverage reads 0% and the package fails "below the
specified 80" with every test passing (#22497, #11859).

The stopgap is one job-level environment variable in ci.yml, not an edit to
any package BUILD file. Nothing else would notice if it went missing: main
would just go red at random again. So this test pins it:

* every job that installs .NET (``actions/setup-dotnet``) or runs
  ``dotnet test`` sets it, at job level or workflow level;
* the value is a plain integer of milliseconds in ``[MIN_MS, MAX_MS]``:
  generous enough for a slow exit on a loaded runner, small enough that a
  truly hung test host is still killed;
* nothing in such a job sets it a second time (a step ``env:`` or a
  ``$GITHUB_ENV`` write would silently override the job value).

The ``build`` job is named explicitly so the check cannot pass vacuously if
the ``setup-dotnet`` step is renamed or moved.

This reads ci.yml as text in the shapes it actually uses; it is not a YAML
interpreter. Each rule has a negative control below.
"""

from __future__ import annotations

import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
CI = ROOT / ".github/workflows/ci.yml"
NAME = "VSTEST_TESTHOST_SHUTDOWN_TIMEOUT"
MIN_MS = 10_000
MAX_MS = 120_000
# Jobs known to run .NET tests. Detection below must find at least these.
REQUIRED_JOBS = ("build",)

JOB_KEY = re.compile(r"^  ([a-z0-9][a-z0-9_-]*):$", re.MULTILINE)
DOTNET_MARKERS = ("actions/setup-dotnet", "dotnet test")


def jobs(source: str) -> dict[str, str]:
    """Split the ``jobs:`` mapping into {job key: job block text}."""
    body = source.split("\njobs:\n", 1)[1]
    keys = list(JOB_KEY.finditer(body))
    return {
        match[1]: body[
            match.start() : keys[i + 1].start() if i + 1 < len(keys) else len(body)
        ]
        for i, match in enumerate(keys)
    }


def code_lines(block: str) -> list[str]:
    """Lines that are not blank and not YAML/shell comments."""
    return [
        line
        for line in block.splitlines()
        if line.strip() and not line.lstrip().startswith("#")
    ]


def runs_dotnet(block: str) -> bool:
    return any(
        marker in line for line in code_lines(block) for marker in DOTNET_MARKERS
    )


def env_entries(block: str, header: str, entry_indent: int) -> dict[str, str]:
    """Read a flat ``env:`` mapping that starts at the exact line ``header``."""
    lines = block.splitlines()
    try:
        start = lines.index(header)
    except ValueError:
        return {}
    entries: dict[str, str] = {}
    prefix = " " * entry_indent
    for line in lines[start + 1 :]:
        if not line.strip() or line.lstrip().startswith("#"):
            continue
        if not line.startswith(prefix):
            break
        if line.startswith(prefix + " "):
            continue  # a multi-line value's continuation
        key, _, value = line.strip().partition(":")
        entries[key] = value.strip()
    return entries


def job_level_env(block: str) -> dict[str, str]:
    """The job's own ``env:`` (4-space key), which precedes ``steps:``."""
    head = block.split("\n    steps:\n", 1)[0]
    return env_entries(head, "    env:", 6)


def parse_ms(raw: str) -> int | None:
    value = raw.strip()
    if len(value) >= 2 and value[0] == value[-1] and value[0] in "'\"":
        value = value[1:-1]
    return int(value) if re.fullmatch(r"[0-9]+", value) else None


def problems(source: str) -> list[str]:
    """Every way ``source`` fails the contract; empty means it passes."""
    found: list[str] = []
    workflow_env = env_entries(source.split("\njobs:\n", 1)[0], "env:", 2)
    all_jobs = jobs(source)
    dotnet_jobs = [name for name, block in all_jobs.items() if runs_dotnet(block)]
    for required in REQUIRED_JOBS:
        if required not in dotnet_jobs:
            found.append(
                f"job {required!r} no longer looks like it runs .NET tests; update this test"
            )
    for name in dotnet_jobs:
        block = all_jobs[name]
        job_env = job_level_env(block)
        raw = job_env.get(NAME, workflow_env.get(NAME))
        if raw is None:
            found.append(
                f"job {name!r} runs .NET tests but does not set {NAME} at job or workflow level"
            )
            continue
        ms = parse_ms(raw)
        if ms is None:
            found.append(
                f"job {name!r}: {NAME} must be a plain integer of milliseconds, got {raw!r}"
            )
        elif not MIN_MS <= ms <= MAX_MS:
            found.append(
                f"job {name!r}: {NAME}={ms} is outside [{MIN_MS}, {MAX_MS}] ms"
            )
        mentions = [line for line in code_lines(block) if NAME in line]
        expected = 1 if NAME in job_env else 0
        if len(mentions) != expected:
            found.append(
                f"job {name!r} sets {NAME} more than once; a step-level value overrides the job value"
            )
    return found


class CiVstestShutdownTimeoutTest(unittest.TestCase):
    def setUp(self) -> None:
        self.source = CI.read_text(encoding="utf-8")

    def test_real_workflow_sets_the_timeout_on_every_dotnet_job(self) -> None:
        self.assertEqual(problems(self.source), [])

    def test_build_job_carries_the_reviewed_value(self) -> None:
        env = job_level_env(jobs(self.source)["build"])
        self.assertEqual(parse_ms(env[NAME]), 30_000)

    def mutate(self, old: str, new: str) -> str:
        self.assertEqual(
            self.source.count(old), 1, f"control anchor not unique: {old!r}"
        )
        return self.source.replace(old, new)

    # Negative controls: each mutation breaks one rule and must be caught.

    def test_control_removed_variable_is_caught(self) -> None:
        source = self.mutate(f'      {NAME}: "30000"\n', "")
        self.assertTrue(
            any("does not set" in p for p in problems(source)), problems(source)
        )

    def test_control_default_or_zero_or_huge_value_is_caught(self) -> None:
        for value in ('"100"', '"0"', '"600000"'):
            with self.subTest(value=value):
                source = self.mutate(
                    f'      {NAME}: "30000"\n', f"      {NAME}: {value}\n"
                )
                self.assertTrue(
                    any("outside" in p for p in problems(source)), problems(source)
                )

    def test_control_non_integer_value_is_caught(self) -> None:
        for value in ('"30s"', '"30000ms"', "${{ vars.TIMEOUT }}", '""'):
            with self.subTest(value=value):
                source = self.mutate(
                    f'      {NAME}: "30000"\n', f"      {NAME}: {value}\n"
                )
                self.assertTrue(
                    any("plain integer" in p for p in problems(source)),
                    problems(source),
                )

    def test_control_step_level_override_is_caught(self) -> None:
        anchor = "      - name: Full build on main merge\n        id: full_build\n"
        source = self.mutate(
            anchor, anchor + f"        env:\n          {NAME}: '100'\n"
        )
        self.assertTrue(
            any("more than once" in p for p in problems(source)), problems(source)
        )

    def test_control_github_env_override_is_caught(self) -> None:
        anchor = '          if [ "$RUNNER_OS" = "Windows" ]; then BT=./build-tool.exe; else BT=./build-tool; fi\n'
        override = f"          echo '{NAME}=100' >> \"$GITHUB_ENV\"\n"
        source = self.source.replace(anchor, anchor + override, 1)
        self.assertNotEqual(source, self.source)
        self.assertTrue(
            any("more than once" in p for p in problems(source)), problems(source)
        )

    def test_control_new_dotnet_job_without_the_variable_is_caught(self) -> None:
        anchor = "\n  ci-gate:\n"
        new_job = (
            "\n  dotnet-extra:\n    runs-on: ubuntu-latest\n    steps:\n"
            "      - uses: actions/setup-dotnet@v6\n      - run: dotnet test x.csproj\n"
        )
        source = self.mutate(anchor, new_job + anchor)
        self.assertIn(
            f"job 'dotnet-extra' runs .NET tests but does not set {NAME} at job or workflow level",
            problems(source),
        )

    def test_control_workflow_level_value_satisfies_new_jobs(self) -> None:
        # The rule is "set where vstest will read it", so a workflow-level
        # value is accepted for a job that does not set its own.
        anchor = "\n  ci-gate:\n"
        new_job = "\n  dotnet-extra:\n    runs-on: ubuntu-latest\n    steps:\n      - run: dotnet test x.csproj\n"
        source = self.mutate(anchor, new_job + anchor)
        source = source.replace("\nenv:\n", f"\nenv:\n  {NAME}: '45000'\n", 1)
        self.assertEqual(problems(source), [])

    def test_control_build_job_losing_dotnet_is_caught(self) -> None:
        source = self.source.replace(
            "actions/setup-dotnet", "actions/setup-dotnot"
        ).replace("dotnet test", "dotnot test")
        self.assertTrue(
            any("no longer looks like" in p for p in problems(source)), problems(source)
        )


if __name__ == "__main__":
    unittest.main()
