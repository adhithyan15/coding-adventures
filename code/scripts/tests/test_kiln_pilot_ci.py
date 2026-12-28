"""The Kiln pilot's CI wiring (KILN22 sections 5.1, 8.2 and 9.1).

`kiln pilot validate` holds ci.yml's `kiln-pilot` job and the "CI gate" lines,
and it is built from the base commit. Two things it cannot hold are checked
here:

* the reusable workflow that builds the judge: from base/, before any of the
  change's code, with no secrets and a read-only token;
* the "CI gate" script itself: run with a crafted result, it must accept the
  pilot's `success` and nothing else, `skipped` included.

And one thing outside ci.yml (section 8.3): publish.yml refuses to release a
package that Kiln alone builds. Its step is run as written, against a
throwaway repository.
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

    def run_gate(
        self, pilot: str, history: str = "success"
    ) -> subprocess.CompletedProcess[str]:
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
        env.update(
            EVENT_NAME="push",
            FULL_BUILD="true",
            KILN_PILOT_RESULT=pilot,
            KILN_HISTORY_RESULT=history,
        )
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

class HistoryJob(unittest.TestCase):
    """KILN22 section 11, slice 5b: `kiln-pilot-history` (job id kiln-history).

    `kiln pilot validate` holds the calling job and the called workflow; what
    is checked here is that what it holds grants no more than it should.
    """

    def setUp(self) -> None:
        ci = read("ci.yml")
        caller = ci[ci.index("\n  kiln-history:\n") + 1 :]
        self.caller = caller[: re.search(r"\n\n  #", caller).start()]
        text = read("kiln-history.yml")
        self.job = "\n".join(
            line for line in text.splitlines() if not line.strip().startswith("#")
        )
        self.steps = steps(text)

    def test_the_caller_only_calls_with_two_reads(self) -> None:
        self.assertEqual(
            self.caller.splitlines()[1:],
            [
                "    name: kiln-pilot-history",
                "    permissions:",
                "      contents: read",
                "      actions: read",
                "    uses: ./.github/workflows/kiln-history.yml",
            ],
        )

    def test_its_authority_is_two_reads(self) -> None:
        self.assertIn("on:\n  workflow_call:\n", self.job)
        self.assertIn(
            "    permissions:\n      contents: read\n      actions: read\n    defaults:",
            self.job,
        )
        self.assertNotIn("write", self.job)
        self.assertNotIn("secrets", self.job)
        self.assertNotIn("\n    if:", self.job)
        self.assertNotIn("\nenv:", self.job)
        self.assertEqual(self.job.count("persist-credentials: false"), 2)

    def test_every_action_is_pinned_to_a_commit(self) -> None:
        used = re.findall(r"uses: (\S+)", self.job)
        self.assertEqual(len(used), 3)
        for action in used:
            self.assertRegex(action, r"^[\w./-]+@[0-9a-f]{40}$")

    def test_no_expression_is_part_of_a_script(self) -> None:
        for name, step in self.steps.items():
            if "run: |\n" in step:
                self.assertNotIn("${{", step.split("run: |\n", 1)[1], name)

    def test_only_the_last_step_has_the_token(self) -> None:
        self.assertEqual(self.job.count("github.token"), 1)
        self.assertIn("github.token", list(self.steps.values())[-1])

    def script(self) -> str:
        step = list(self.steps.values())[-1]
        return textwrap.dedent(step.split("run: |\n", 1)[1])

    def test_nothing_of_the_change_runs(self) -> None:
        self.assertNotIn('cd "$GITHUB_WORKSPACE/head', self.job)
        self.assertEqual(self.script().count("go build"), 1)
        self.assertIn(
            'source="$GITHUB_WORKSPACE/base/code/programs/go/kiln"', self.script()
        )

    @unittest.skipUnless(shutil.which("bash") and os.name == "posix", "needs bash")
    def test_it_passes_unbuilt_only_for_a_base_from_before_the_check(self) -> None:
        # (base has the gate, base has the check) -> exit status.  7 is the
        # stand-in `go`, so it shows that a build was attempted.
        for gate, check, want in (
            (True, False, 0),
            (True, True, 7),
            (False, False, 1),
            (False, True, 1),
        ):
            with self.subTest(gate=gate, check=check), tempfile.TemporaryDirectory() as tmp:
                root = Path(tmp)
                source = root / "base/code/programs/go/kiln"
                source.mkdir(parents=True)
                for present, name in (
                    (gate, "pilotgatecmd.go"),
                    (check, "pilothistorycmd.go"),
                ):
                    if present:
                        (source / name).touch()
                (root / "go").write_text("#!/bin/sh\nexit 7\n", encoding="utf-8")
                (root / "go").chmod(0o755)
                (root / "step.sh").write_text(self.script(), encoding="utf-8")
                env = {
                    "PATH": tmp + os.pathsep + os.environ["PATH"],
                    "RUNNER_TEMP": tmp,
                    "GITHUB_WORKSPACE": tmp,
                }
                done = subprocess.run(
                    ["bash", "step.sh"], cwd=tmp, env=env, capture_output=True, check=False
                )
                self.assertEqual(done.returncode, want)

    def run_gate(self, history: str) -> subprocess.CompletedProcess[str]:
        return CiGateRequiresThePilot("run_gate").run_gate("success", history)

    @unittest.skipUnless(shutil.which("bash") and os.name == "posix", "needs bash")
    def test_ci_gate_accepts_only_its_success(self) -> None:
        self.assertEqual(self.run_gate("success").returncode, 0)
        for result in ("skipped", "failure", "cancelled", ""):
            with self.subTest(result=result):
                done = self.run_gate(result)
                self.assertNotEqual(done.returncode, 0, done.stdout)
                self.assertIn("kiln-pilot-history did not pass", done.stdout)


REFUSAL_STEP = "Refuse a package that Kiln alone builds (KILN22 8.3)"


def marker(state: str, package: str = "typescript/demo") -> str:
    return (
        f'{{"schema":"kiln-owner/1","package":"{package}","state":"{state}",'
        '"required_actions":["unit"],"removed_actions":[]}'
    )


@unittest.skipUnless(
    shutil.which("bash") and shutil.which("git") and os.name == "posix", "needs bash and git"
)
class PublishRefusesARetiredPackage(unittest.TestCase):
    MARKER = "code/kiln/owners/typescript/demo.json"

    def script(self) -> str:
        step = steps(read("publish.yml"))[REFUSAL_STEP]
        self.assertNotIn("if:", step.split("run: |")[0])
        self.assertIn("PKG_DIR: ${{ steps.parse.outputs.pkg_dir }}", step)
        body = step[step.index("        run: |\n") + len("        run: |\n") :]
        taken = []
        for line in body.splitlines():
            if line and not line.startswith(" " * 10):
                break
            taken.append(line)
        script = textwrap.dedent("\n".join(taken)) + "\n"
        self.assertNotIn("${{", script)
        return script

    def release(
        self,
        tagged: str | None,
        on_main: str | None,
        pkg_dir: str = "code/packages/typescript/demo",
    ) -> subprocess.CompletedProcess[str]:
        """Release a commit whose marker is `tagged` while main's is `on_main`."""
        script = self.script()
        with tempfile.TemporaryDirectory() as tmp:
            origin, work = Path(tmp) / "origin", Path(tmp) / "work"
            env = {
                "PATH": os.environ["PATH"],
                "HOME": tmp,
                "GIT_CONFIG_NOSYSTEM": "1",
                "GIT_AUTHOR_NAME": "t",
                "GIT_AUTHOR_EMAIL": "t@example.invalid",
                "GIT_COMMITTER_NAME": "t",
                "GIT_COMMITTER_EMAIL": "t@example.invalid",
                "RUNNER_TEMP": tmp,
                "PKG_DIR": pkg_dir,
            }

            def git(where: Path, *args: str) -> str:
                return subprocess.run(
                    ["git", *args], cwd=where, env=env, capture_output=True,
                    text=True, check=True,
                ).stdout.strip()

            def commit(content: str | None) -> None:
                path = origin / self.MARKER
                if content is None:
                    path.unlink(missing_ok=True)
                else:
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_text(content, encoding="utf-8")
                git(origin, "add", "-A")
                git(origin, "commit", "-q", "--allow-empty", "-m", "c")

            origin.mkdir()
            git(origin, "init", "-q", "-b", "main")
            commit(tagged)
            released = git(origin, "rev-parse", "HEAD")
            commit(on_main)
            git(Path(tmp), "clone", "-q", str(origin), str(work))
            git(work, "checkout", "-q", released)
            env["GITHUB_SHA"] = released
            return subprocess.run(
                ["bash", "-c", script], cwd=work, env=env,
                capture_output=True, text=True, check=False,
            )

    def test_unmarked_shadow_and_native_packages_are_released(self) -> None:
        for tagged, on_main in (
            (None, None),
            (marker("shadow"), marker("native")),
            (marker("native"), marker("native")),
            (None, marker("native")),
        ):
            with self.subTest(tagged=tagged, on_main=on_main):
                done = self.release(tagged, on_main)
                self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def test_a_retired_package_is_refused(self) -> None:
        # Retired at the released commit, or since: an older commit still has
        # its BUILD file, and main is what says the package has moved on.
        for tagged, on_main in (
            (marker("retired"), marker("retired")),
            (marker("native"), marker("retired")),
            (None, marker("retired")),
            (marker("retired"), None),
        ):
            with self.subTest(tagged=tagged, on_main=on_main):
                done = self.release(tagged, on_main)
                self.assertNotEqual(done.returncode, 0, done.stdout)
                self.assertIn("is retired to Kiln", done.stdout)

    def test_a_marker_that_cannot_be_trusted_refuses(self) -> None:
        for bad in (
            "not json",
            "[]",
            "{}",
            marker("legacy"),
            marker("native", "typescript/other"),
            marker("native").replace("kiln-owner/1", "kiln-owner/2"),
            marker("retired").replace('"state"', '"state":"native","state"'),
        ):
            with self.subTest(marker=bad):
                done = self.release(None, bad)
                self.assertNotEqual(done.returncode, 0, done.stdout)

    def test_a_directory_outside_packages_has_no_marker(self) -> None:
        done = self.release(marker("retired"), None, pkg_dir="code/programs/python/demo")
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def test_the_refusal_runs_before_anything_builds(self) -> None:
        text = read("publish.yml")
        parse = text[text.index("\n  parse-tag:\n") : text.index("\n  verify-tag:\n")]
        self.assertIn(REFUSAL_STEP, parse)


if __name__ == "__main__":
    unittest.main()
