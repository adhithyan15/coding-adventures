"""Exercise the isolated application entry and its actual trusted-main staging.

Import-based unit tests already see the scripts directory. A real isolated
interpreter and a separate two-commit Git repository expose the deployment
boundary those tests cannot cover. No release, registry or hardware is used.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import test_release_artifact_inspection as archives

ROOT = Path(__file__).resolve().parents[3]
SCRIPTS = ROOT / "code/scripts"
WORKFLOW = ROOT / ".github/workflows/publish.yml"
STAGING = '''GATE_REV=$(git rev-parse --verify refs/remotes/origin/main^{commit})
git show "$GATE_REV:code/scripts/release_gate.py" > "$RUNNER_TEMP/release_gate.py"
git show "$GATE_REV:code/scripts/ver35_candidate.py" > "$RUNNER_TEMP/ver35_candidate.py"'''


class ArtifactEntryTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="ver35-entry-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.trusted, self.shadows = self.root/"trusted", self.root/"shadows"
        self.trusted.mkdir()
        self.shadows.mkdir()
        for name in ("release_gate", "ver35_candidate", "json", "tomllib", "sitecustomize"):
            (self.shadows/(name+".py")).write_text("raise RuntimeError('untrusted shadow executed')\n")
        self.environment = os.environ | {"PYTHONPATH": str(self.shadows)}
        for name in ("release_gate.py", "ver35_candidate.py"):
            (self.trusted/name).write_bytes((SCRIPTS/name).read_bytes())
        self.path = self.root/"demo-0.1.0.crate"
        self.raw = archives.archive([archives.regular("demo-0.1.0/src/lib.rs", b"inert source\n")])
        self.path.write_bytes(self.raw)

    def isolated(self, *args):
        return subprocess.run([sys.executable, "-I", "-B", *args], cwd=self.shadows,
                              env=self.environment, capture_output=True, text=True,
                              check=False, timeout=10)

    def test_real_copied_isolated_entry_and_archive_ignore_hostile_cwd_and_pythonpath(self):
        result = self.isolated(str(self.trusted/"release_gate.py"), "--help")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("verify-tag", result.stdout)
        # run_path supplies only the trusted entry's path, not an import search
        # path. The entry itself must admit its explicit trusted sibling seam.
        code = ('import json,runpy,sys; from pathlib import Path; '
                'entry=runpy.run_path(sys.argv[1]); '
                'result=entry["inspect_artifact"](Path(sys.argv[2])); '
                'print(json.dumps({"sha256":result.sha256,"length":result.length,'
                '"members":{k:v.hex() for k,v in result.members.items()},'
                '"reader":entry["pinned_input"].__file__},sort_keys=True))')
        result = self.isolated("-c", code, str(self.trusted/"release_gate.py"), str(self.path))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout), {
            "sha256": hashlib.sha256(self.raw).hexdigest(), "length": len(self.raw),
            "members": {"src/lib.rs": b"inert source\n".hex()},
            "reader": str(self.trusted/"ver35_candidate.py"),
        })

    def test_missing_trusted_sibling_refuses_without_importing_the_candidate_shadow(self):
        (self.trusted/"ver35_candidate.py").unlink()
        result = self.isolated(str(self.trusted/"release_gate.py"), "--help")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("ModuleNotFoundError", result.stderr)
        self.assertNotIn("untrusted shadow executed", result.stderr)

    def assert_staging(self, workflow):
        # Closed literal job/step layout, not a general YAML/shell interpreter.
        # A surprising boundary must fail instead of broadening the assertion.
        jobs = (("verify-tag", "gate"), ("gate", "judge"), ("judge", "attest"))
        self.assertEqual(workflow.count(STAGING.replace('\n', '\n          ')), 3)
        for name, following in jobs:
            start, stop = "\n  "+name+":\n", "\n  "+following+":\n"
            self.assertEqual(workflow.count(start), 1)
            self.assertEqual(workflow.count(stop), 1)
            job = workflow.split(start)[1].split(stop)[0]
            self.assertNotRegex(job, r"(?m)^  [^ #\r\n][^\n]*:")
            steps = [step for step in job.split("\n      - ")[1:] if 'GATE_REV=' in step]
            self.assertEqual(len(steps), 1)
            lines = steps[0].split("\n        run: |\n")
            self.assertEqual(len(lines), 2)
            run = lines[1]
            self.assertIn("set -euo pipefail", run.split("GATE_REV=")[0])
            self.assertIn(STAGING.replace('\n', '\n          '), run)
            self.assertNotIn("||", run)
            self.assertNotIn("set +e", run)
        # Preserve all existing gate calls, including the shell array in gate.
        calls = [line for line in workflow.splitlines() if 'python3' in line and '$RUNNER_TEMP/release_gate.py' in line]
        self.assertEqual(len(calls), 4)
        self.assertTrue(all('python3 -I "$RUNNER_TEMP/release_gate.py"' in line for line in calls))

    def test_all_three_same_main_revision_stages_and_isolated_calls_reject_mutations(self):
        workflow = WORKFLOW.read_text()
        self.assert_staging(workflow)
        changes = (
            (STAGING.splitlines()[2], "true"),
            (STAGING.splitlines()[2], STAGING.splitlines()[2].replace("$GATE_REV:", "HEAD:")),
            (STAGING.splitlines()[2], STAGING.splitlines()[2].replace("$GATE_REV:", "refs/remotes/origin/main:")),
            (STAGING.splitlines()[0], STAGING.splitlines()[0].replace("refs/remotes/origin/main", "HEAD")),
            ("set -euo pipefail", "set +e"),
            ('python3 -I "$RUNNER_TEMP/release_gate.py"', 'python3 "$RUNNER_TEMP/release_gate.py"'),
            (STAGING.splitlines()[2], STAGING.splitlines()[2]+" || true"),
            ("\n  judge:\n", "\n  renamed-judge:\n"),
        )
        for before, after in changes:
            self.assertIn(before, workflow)
            with self.subTest(before=before), self.assertRaises(AssertionError):
                self.assert_staging(workflow.replace(before, after))

    def test_actual_workflow_stage_uses_main_bytes_and_refuses_a_missing_main_dependency(self):
        repository = self.root/"repository"
        (repository/"code/scripts").mkdir(parents=True)

        def git(*args):
            result = subprocess.run(["git", "-c", "user.name=VER35 inert test", "-c", "user.email=ver35@example.invalid", *args],
                                    cwd=repository, capture_output=True, text=True, check=False, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)
            return result.stdout.strip()

        git("init", "-q")
        for name in ("release_gate.py", "ver35_candidate.py"):
            (repository/"code/scripts"/name).write_bytes((SCRIPTS/name).read_bytes())
        git("add", ".")
        git("commit", "-qm", "trusted two-file fixture")
        main = git("rev-parse", "HEAD")
        git("update-ref", "refs/remotes/origin/main", main)
        (repository/"code/scripts/ver35_candidate.py").write_text("raise RuntimeError('tag helper executed')\n")
        git("add", ".")
        git("commit", "-qm", "inert hostile tag helper")
        workflow = WORKFLOW.read_text()
        self.assert_staging(workflow)
        commands = STAGING.replace('\n', '\n          ')
        # Execute the literal staging commands extracted from each real site,
        # rather than a separately maintained imitation of the workflow.
        for index, match in enumerate(re.finditer(re.escape(commands), workflow)):
            stage = self.root/("staged-"+str(index))
            stage.mkdir()
            actual = match.group(0)
            # The asserted exact contiguous fragment above is the full fixed
            # staging program; remove only the YAML indentation for bash.
            result = subprocess.run(["bash", "-euo", "pipefail", "-c", actual.replace('\n          ', '\n')],
                                    cwd=repository, env=self.environment | {"RUNNER_TEMP": str(stage)},
                                    capture_output=True, text=True, check=False, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)
            for name in ("release_gate.py", "ver35_candidate.py"):
                self.assertEqual((stage/name).read_bytes(), (SCRIPTS/name).read_bytes())
        # Missing main helper must fail the actual paired extraction even
        # though a helper remains present in the tagged/working checkout.
        git("rm", "-q", "code/scripts/ver35_candidate.py")
        git("commit", "-qm", "inert missing-helper main")
        git("update-ref", "refs/remotes/origin/main", git("rev-parse", "HEAD"))
        (repository/"code/scripts/ver35_candidate.py").write_text("raise RuntimeError('checkout fallback')\n")
        result = subprocess.run(["bash", "-euo", "pipefail", "-c", STAGING], cwd=repository,
                                env=self.environment | {"RUNNER_TEMP": str(self.trusted)},
                                capture_output=True, text=True, check=False, timeout=10)
        self.assertNotEqual(result.returncode, 0)


if __name__ == "__main__":
    unittest.main()
