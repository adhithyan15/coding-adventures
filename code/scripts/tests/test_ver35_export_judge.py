"""Actual harmless Git/archive handoff; no candidate package manager runs."""

from __future__ import annotations

import contextlib
import hashlib
import io
import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ver35_export_judge as judge
from test_release_gate import _tgz
from test_ver35_export import core_alloc_fixture, fixture

ROOT = Path(__file__).resolve().parents[3]


class JudgeTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.work = Path(self.temp.name)
        self.repo = self.work / "repo"
        self.repo.mkdir()
        self.source, self.members = core_alloc_fixture() if getattr(self, "core_alloc", False) else fixture()
        for name, payload in self.source.items():
            path = self.repo / "code/packages/rust/wasm-leb128" / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(payload)
            path.chmod(0o644)
        # An inert candidate-config marker is data; the judge never launches
        # Cargo or interprets it. No malicious configuration is executed.
        (self.repo / ".cargo").mkdir()
        (self.repo / ".cargo/config.toml").write_text("inert invalid config marker")
        self.git("init", "-q", "--template=")
        self.git("add", ".")
        self.git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "commit", "--no-gpg-sign", "-qm", "fixture")
        self.revision = self.git("rev-parse", "HEAD").decode().strip()
        self.members[".cargo_vcs_info.json"] = json.dumps({
            "git": {"sha1": self.revision}, "path_in_vcs": "code/packages/rust/wasm-leb128",
        }).encode()
        self.artifact = self.work / "wasm-leb128-0.2.0.crate"
        self.write_artifact()
        self.arguments = {
            "package": "code/packages/rust/wasm-leb128", "version": "0.2.0",
            "source_revision": self.revision, "artifact": str(self.artifact),
            "git_dir": str(self.repo / ".git"),
        }

    def git(self, *args):
        return subprocess.run(["/usr/bin/git", "-C", str(self.repo), "-c", "core.hooksPath=/dev/null", *args],
                              check=True, capture_output=True).stdout

    def write_artifact(self):
        self.artifact.write_bytes(_tgz({"wasm-leb128-0.2.0/" + key: value for key, value in self.members.items()}))

    def cli(self):
        result = []
        for name, value in self.arguments.items():
            result.extend(["--" + name.replace("_", "-"), value])
        return result

    def test_real_git_and_archive_correspondence_is_not_eligibility(self):
        result = judge.judge_export(**self.arguments)
        self.assertEqual(result["correspondence"], "matched")
        self.assertEqual(result["eligibility"], "not-evaluated")
        self.assertEqual(result["source_revision"], self.revision)
        self.assertEqual(result["artifact"], {"sha256": hashlib.sha256(self.artifact.read_bytes()).hexdigest(),
                                               "length": self.artifact.stat().st_size})
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(judge.main(self.cli()), 0)

    def test_unsupported_profile_refuses_before_artifact_or_host_tools(self):
        arguments = self.arguments | {"package": "code/packages/rust/other"}
        with patch.object(judge, "inspect_artifact", side_effect=AssertionError("must not read")), patch.object(
            judge, "GitObjects", side_effect=AssertionError("must not launch")
        ), self.assertRaisesRegex(judge.JudgeError, "unsupported"):
            judge.judge_export(**arguments)

    def test_expected_revision_version_and_artifact_mutations_refuse(self):
        for change in [{"source_revision": "bad"}, {"source_revision": "b" * 40},
                       {"version": "01.2.3"}, {"version": "0.3.0"}, {"artifact": None}, {"git_dir": "relative"}]:
            with self.subTest(change=change), self.assertRaises(judge.JudgeError):
                judge.judge_export(**(self.arguments | change))
        self.members["src/lib.rs"] += b"drift"
        self.write_artifact()
        with self.assertRaises(judge.JudgeError):
            judge.judge_export(**self.arguments)
        self.artifact.write_bytes(b"malformed archive")
        with self.assertRaises(judge.JudgeError):
            judge.judge_export(**self.arguments)

    def test_cli_fixed_refusal_has_no_raw_paths_or_payloads(self):
        self.artifact.write_bytes(b"private marker must never be printed")
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            self.assertEqual(judge.main(self.cli()), 1)
        result = json.loads(output.getvalue())
        self.assertEqual(result["correspondence"], "refused")
        self.assertNotIn(str(self.work), output.getvalue())
        self.assertNotIn("private marker", output.getvalue())

    def test_isolated_entry_loads_only_trusted_sibling_helpers(self):
        shadows = self.work / "shadows"
        shadows.mkdir()
        for name in ["release_gate", "ver35_source", "ver35_export", "json", "sitecustomize"]:
            (shadows / (name + ".py")).write_text("raise RuntimeError('untrusted import shadow')")
        environment = os.environ | {"PYTHONPATH": str(shadows), "GIT_DIR": "/not-the-repo", "GIT_CONFIG_COUNT": "bad"}
        result = subprocess.run([sys.executable, "-I", str(Path(judge.__file__)), *self.cli()],
                                check=False, cwd=shadows, env=environment, capture_output=True, text=True, timeout=10)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(result.stdout)["correspondence"], "matched")

    def assert_workflow_wiring(self, workflow):
        # This checks our fixed literal workflow layout, not arbitrary YAML or
        # shell semantics. Unexpected boundaries fail rather than broadening the
        # scope. Keeping fixtures standard-library-only matters: later installed
        # tests import this module in the clean metadata CI interpreter too.
        judge_header, attest_header = "\n  judge:\n", "\n  attest:\n"
        self.assertEqual(workflow.count(judge_header), 1)
        self.assertEqual(workflow.count(attest_header), 1)
        judge = workflow.split(judge_header)[1].split(attest_header)[0]
        self.assertNotRegex(judge, r"(?m)^  [^ #\r\n][^\n]*:")
        step_header = "\n      - "
        self.assertIn("\n    steps:", judge)
        steps = judge.split(step_header)[1:]
        entry_header = "name: Check pilot source and crate correspondence without Cargo (Rust)\n"
        entries = [step for step in steps if step.startswith(entry_header)]
        self.assertEqual(len(entries), 1)
        entry = entries[0]
        self.assertEqual(entry.count("\n        run: |\n"), 1)
        environment, run = entry.split("\n        run: |\n")
        self.assertIn("\n        env:\n", environment)
        self.assertIn("\n          SOURCE_REVISION: ${{ github.sha }}\n", environment+"\n")
        self.assertIn('python3 -I "$RUNNER_TEMP/main/code/scripts/ver35_export_judge.py"', run)
        self.assertIn('--git-dir "$GITHUB_WORKSPACE/.git"', run)
        for step in steps:
            self.assertNotIn("cargo package", step)
            self.assertNotIn("cargo publish", step)
            self.assertNotIn("npm run", step)
            if "cargo run" in step:
                self.assertIn('cd "$RUNNER_TEMP/main/code/packages/rust"', step)

    def test_workflow_uses_trusted_entry_and_expected_github_source(self):
        self.assert_workflow_wiring((ROOT / ".github/workflows/publish.yml").read_text())

    def test_workflow_wiring_mutations_fail_without_parsing_candidate_code(self):
        workflow = (ROOT / ".github/workflows/publish.yml").read_text()
        changes = [("\n  judge:\n", "\n  renamed-judge:\n"),
                   ("\n  attest:\n", "\n  renamed-attest:\n"),
                   ("          SOURCE_REVISION: ${{ github.sha }}", "          SOURCE_REVISION: candidate"),
                   ('python3 -I "$RUNNER_TEMP/main/code/scripts/ver35_export_judge.py"', 'python3 candidate.py'),
                   ('--git-dir "$GITHUB_WORKSPACE/.git"', '--git-dir candidate'),
                   ('--git-dir "$GITHUB_WORKSPACE/.git"', 'cargo package'),
                   ('--git-dir "$GITHUB_WORKSPACE/.git"', 'cargo publish'),
                   ('--git-dir "$GITHUB_WORKSPACE/.git"', 'npm run build')]
        for before, after in changes:
            self.assertIn(before, workflow)
            with self.subTest(before=before), self.assertRaises(AssertionError):
                self.assert_workflow_wiring(workflow.replace(before, after))
        with self.assertRaises(AssertionError):
            self.assert_workflow_wiring(workflow.replace("\n  attest:\n", "\n  outside:\n    steps: []\n\n  attest:\n"))
        # Publisher commands are outside this bounded judge contract. Their
        # exact-byte/credential boundary remains a separate release requirement.
        self.assert_workflow_wiring(workflow+"\n# publisher cargo publish is separately checked\n")


if __name__ == "__main__":
    unittest.main()
