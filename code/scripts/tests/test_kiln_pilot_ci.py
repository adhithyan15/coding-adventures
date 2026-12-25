"""The Kiln pilot's CI wiring (KILN22 sections 5.1, 8.2 and 9.1).

`kiln pilot validate` holds ci.yml's `kiln-pilot` job and the "CI gate" lines,
and it is built from the base commit. Two things it cannot hold are checked
here:

* the reusable workflow that builds the judge: from base/, before any of the
  change's code, with no secrets and a read-only token;
* the "CI gate" script itself: run with a crafted result, it must accept the
  pilot's `success` and nothing else, `skipped` included.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import tempfile
import textwrap
import unittest
from pathlib import Path

WORKFLOWS = Path(__file__).resolve().parents[3] / ".github" / "workflows"


def read(name: str) -> str:
    return (WORKFLOWS / name).read_text(encoding="utf-8")


def steps(workflow: str) -> dict[str, str]:
    """Each named step of the workflow, comments removed."""
    lines = [line for line in workflow.splitlines() if not line.strip().startswith("#")]
    parts = re.split(r"(?m)^      - name: ", "\n".join(lines))
    return {part.splitlines()[0]: part for part in parts[1:]}


def gate_script(ci: str) -> str:
    """The shell of ci-gate's verification step."""
    job = ci[ci.index("\n  ci-gate:\n") :]
    body = job[job.index("\n        run: |\n") + len("\n        run: |\n") :]
    taken = []
    for line in body.splitlines():
        if line and not line.startswith(" " * 10):
            break
        taken.append(line)
    return textwrap.dedent("\n".join(taken))


class PilotWorkflowTests(unittest.TestCase):
    def setUp(self) -> None:
        self.text = read("kiln-pilot.yml")
        self.steps = steps(self.text)

    def test_it_is_only_callable_and_holds_no_authority(self) -> None:
        code = "\n".join(
            line for line in self.text.splitlines() if not line.strip().startswith("#")
        )
        self.assertIn("on:\n  workflow_call:\n", code)
        self.assertNotIn("pull_request_target", code)
        self.assertNotIn("secrets", code)
        self.assertNotIn("write", code.replace("--write", ""))
        self.assertEqual(code.count("actions/checkout@"), 2)
        self.assertEqual(code.count("persist-credentials: false"), 2)

    def test_every_action_is_pinned_to_a_commit(self) -> None:
        used = re.findall(r"uses: (\S+)", self.text)
        self.assertGreater(len(used), 3)
        for action in used:
            self.assertRegex(action, r"^[\w./-]+@[0-9a-f]{40}$")

    def test_the_judge_is_built_from_the_base_checkout(self) -> None:
        build = self.steps["Build the judge from the base commit"]
        self.assertIn("source=base\n", build)
        # Head is the source only when base has no gate at all.
        self.assertRegex(
            build,
            r"if \[ ! -f base/code/programs/go/kiln/pilotgatecmd\.go \]; then\n"
            r"\s+source=head\n",
        )
        self.assertEqual(build.count("source=head"), 1)
        self.assertIn('cd "$source/code/programs/go/kiln" && go build -buildvcs=true', build)
        self.assertEqual(self.text.count("go build"), 1)
        self.assertIn("cache: false", self.steps["Set up Go"])
        base = self.steps["Check out the base commit"]
        self.assertIn("ref: ${{ steps.base.outputs.sha }}", base)
        self.assertIn("rev-parse 'HEAD^1'", self.steps["Find the base commit"])

    def test_the_change_runs_no_code_before_the_judge_decides(self) -> None:
        names = list(self.steps)
        gate = names.index("Run the pilot gate")
        self.assertLess(names.index("Build the judge from the base commit"), gate)
        self.assertLess(names.index("Validate the pilot's markers and wiring"), gate)
        # The only step that runs head's own Go comes after the verdict.
        self.assertGreater(names.index("Test the changed engine"), gate)
        for name in names[:gate]:
            self.assertNotIn("cd head", self.steps[name], name)
        for name in ("Validate the pilot's markers and wiring", "Run the pilot gate"):
            self.assertIn('"$JUDGE" pilot ', self.steps[name])
            self.assertNotIn("continue-on-error", self.steps[name])


@unittest.skipUnless(shutil.which("bash") and os.name == "posix", "needs bash")
class TheBaseCommitOfAPush(unittest.TestCase):
    """CWE-829: a multi-commit push must not let the change build its judge."""

    def find_base(self, event: str, before: str) -> subprocess.CompletedProcess[str]:
        step = steps(read("kiln-pilot.yml"))["Find the base commit"]
        self.assertIn("BEFORE: ${{ github.event.before }}", step)
        script = step[step.index("        run: |\n") + len("        run: |\n") :]
        self.assertNotIn("${{", script)
        parent = "a" * 40
        with tempfile.TemporaryDirectory() as tmp:
            # A stand-in `git` program on the PATH the step is given.
            fake = Path(tmp) / "git"
            fake.write_text(f"#!/bin/sh\necho {parent}\n", encoding="utf-8")
            fake.chmod(0o755)
            path = Path(tmp) / "step.sh"
            path.write_text(textwrap.dedent(script), encoding="utf-8")
            env = {
                "PATH": tmp + os.pathsep + os.environ["PATH"],
                "EVENT": event,
                "BEFORE": before,
                "GITHUB_OUTPUT": str(Path(tmp) / "out"),
            }
            return subprocess.run(
                ["bash", str(path)], env=env, capture_output=True, text=True, check=False
            )

    def test_a_squash_or_merge_push_and_a_pull_request_pass(self) -> None:
        for event, before in (("push", "a" * 40), ("pull_request", ""), ("schedule", "")):
            with self.subTest(event=event):
                done = self.find_base(event, before)
                self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def test_any_other_push_fails(self) -> None:
        for before in ("b" * 40, "0" * 40, "", "$(exit 0)"):
            with self.subTest(before=before):
                done = self.find_base("push", before)
                self.assertNotEqual(done.returncode, 0, done.stdout)


@unittest.skipUnless(shutil.which("bash") and os.name == "posix", "needs bash")
class CiGateRequiresThePilot(unittest.TestCase):
    """Run ci-gate's own script, with everything else passing."""

    def run_gate(self, pilot: str) -> subprocess.CompletedProcess[str]:
        ci = read("ci.yml")
        job = ci[ci.index("\n  ci-gate:\n") :]
        names = re.findall(r"(?m)^          ([A-Z0-9_]+): ", job[: job.index("run: |")])
        self.assertIn("KILN_PILOT_RESULT", names)
        env = {"PATH": os.environ["PATH"]}
        for name in names:
            if name.endswith("_RESULT"):
                env[name] = "success"
            elif name.endswith(("_REQUIRED", "_SHARDED")):
                env[name] = "true"
            else:
                env[name] = ""
        env.update(EVENT_NAME="push", FULL_BUILD="true", KILN_PILOT_RESULT=pilot)
        with tempfile.TemporaryDirectory() as tmp:
            script = Path(tmp) / "gate.sh"
            script.write_text(gate_script(ci), encoding="utf-8")
            return subprocess.run(
                ["bash", str(script)], env=env, capture_output=True, text=True, check=False
            )

    def test_success_passes(self) -> None:
        done = self.run_gate("success")
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def test_nothing_else_passes(self) -> None:
        for result in ("skipped", "failure", "cancelled", ""):
            with self.subTest(result=result):
                done = self.run_gate(result)
                self.assertNotEqual(done.returncode, 0, done.stdout)
                self.assertIn("the Kiln pilot did not pass", done.stdout)

    def test_the_job_has_no_condition_and_is_needed(self) -> None:
        ci = read("ci.yml")
        job = re.search(r"(?m)^  kiln-pilot:\n(?:    .*\n|      .*\n|        .*\n)+", ci)
        self.assertIsNotNone(job)
        self.assertNotRegex(job.group(0), r"(?m)^\s+if:")
        needs = re.search(r"(?m)^  ci-gate:\n.*\n    needs: \[(.*)\]$", ci)
        self.assertIn("kiln-pilot", needs.group(1).split(", "))


if __name__ == "__main__":
    unittest.main()
