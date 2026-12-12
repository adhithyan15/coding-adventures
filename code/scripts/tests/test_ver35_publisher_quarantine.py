"""Actual workflow layout/refusal controls, standard library only; no upload."""

from __future__ import annotations

import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parents[3]
WORKFLOW=ROOT/".github/workflows/publish.yml"
NAMES=("Checkout trusted main tools","Download the judged artifact","Fetch candidate source as objects only",
       "Prepare exact crate bytes without credentials","Refuse unavailable exact-byte publisher authorization")


def script(step):
    if step.count("\n        run: |\n")!=1:
        raise AssertionError("unsupported literal script boundary")
    lines=[]
    for line in step.split("\n        run: |\n")[1].splitlines():
        if line and not line.startswith("          "):
            break
        lines.append(line[10:] if line else "")
    return "\n".join(lines).rstrip()+"\n"


class QuarantineTests(unittest.TestCase):
    def job(self,text):
        start,end="\n  publish-crates:\n","\n  publish-npm:\n"
        self.assertEqual(text.count(start),1)
        self.assertEqual(text.count(end),1)
        job=text.split(start)[1].split(end)[0]
        self.assertNotRegex(job,r"(?m)^  [^ #\r\n][^\n]*:")
        return job

    def check(self,text):
        job=self.job(text)
        keys=re.findall(r"(?m)^    ([A-Za-z0-9_-]+):",job)
        self.assertEqual(set(keys),{"name","needs","if","runs-on","permissions","steps"})
        self.assertEqual(len(keys),6)
        self.assertIn("    needs: [parse-tag, verify-tag, judge, attest]\n",job)
        self.assertIn("    if: github.event_name == 'release' && needs.parse-tag.outputs.language == 'rust'\n",job)
        self.assertIn("    permissions:\n      contents: read\n    steps:",job)
        for forbidden in ("id-token:","environment:","crates-io-auth","CARGO_REGISTRY","cargo package","cargo publish","cargo run","curl ","wget "):
            self.assertNotIn(forbidden,job)
        steps=job.split("\n      - name: ")[1:]
        self.assertEqual(tuple(step.splitlines()[0] for step in steps),NAMES)
        expected_keys=({"uses","with"},{"uses","with"},{"env","run"},{"env","run"},{"run"})
        for step,expected in zip(steps,expected_keys,strict=True):
            actual=re.findall(r"(?m)^        ([A-Za-z0-9_-]+):",step)
            self.assertEqual(set(actual),expected)
            self.assertEqual(len(actual),len(expected))
        def fields(step): return dict(re.findall(r"(?m)^          ([A-Za-z0-9_-]+): (.+)$",step))
        self.assertEqual(fields(steps[0]),{"ref":"refs/heads/main","persist-credentials":"false","fetch-depth":"0","submodules":"false","lfs":"false"})
        self.assertIn("uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1",steps[0])
        self.assertEqual(fields(steps[1]),{"name":"judged-release","path":"${{ runner.temp }}/judged"})
        self.assertIn("uses: actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333",steps[1])
        self.assertEqual(fields(steps[2]),{"SOURCE_REVISION":"${{ github.sha }}","REPOSITORY":"${{ github.repository }}"})
        self.assertEqual(fields(steps[3]),{"SOURCE_REVISION":"${{ github.sha }}","PKG_DIR":"${{ needs.parse-tag.outputs.pkg_dir }}",
                                         "VERSION":"${{ needs.parse-tag.outputs.version }}","ARTIFACT_FILE":"${{ needs.judge.outputs.artifact_file }}"})
        fetch=script(steps[2])
        for required in ("^[0-9a-f]{40}$","GIT_CONFIG_NOSYSTEM=1","GIT_CONFIG_GLOBAL=/dev/null","GIT_TERMINAL_PROMPT=0",
                         "env -i","/usr/bin/git --no-replace-objects","core.hooksPath=/dev/null","core.fsmonitor=false",
                         "protocol.file.allow=never","protocol.ext.allow=never","--no-recurse-submodules",
                         '"https://github.com/$REPOSITORY.git" "$SOURCE_REVISION"'):
            self.assertIn(required,fetch)
        self.assertNotIn("checkout",fetch)
        prepare=script(steps[3])
        self.assertIn('python3 -I "$GITHUB_WORKSPACE/code/scripts/ver35_crate_upload.py"',prepare)
        self.assertIn('--source-revision "$SOURCE_REVISION" --git-dir "$GITHUB_WORKSPACE/.git"',prepare)
        self.assertIn('--artifact "$RUNNER_TEMP/judged/$ARTIFACT_FILE"',prepare)
        self.assertEqual(script(steps[4]),'echo "::error::Exact-byte publisher authorization is unavailable; preparation is not approval."\nexit 1\n')
        return steps

    def test_actual_lane_has_no_publishing_identity_and_always_refuses(self):
        self.check(WORKFLOW.read_text())

    def test_wiring_mutations_refuse_instead_of_broadening_trust(self):
        text=WORKFLOW.read_text()
        changes=[("          ref: refs/heads/main","          ref: ${{ github.sha }}"),
                 ("      contents: read\n    steps:\n      - name: Checkout trusted main tools","      contents: read\n      id-token: write\n    steps:\n      - name: Checkout trusted main tools"),
                 ("    name: Rust upload preparation (publication unavailable)","    name: Rust upload preparation (publication unavailable)\n    environment: release"),
                 ("      - name: Refuse unavailable exact-byte publisher authorization\n        run: |","      - name: Refuse unavailable exact-byte publisher authorization\n        if: false\n        run: |"),
                 ('python3 -I "$GITHUB_WORKSPACE/code/scripts/ver35_crate_upload.py"','cargo publish'),
                 ("GIT_CONFIG_GLOBAL=/dev/null","GIT_CONFIG_GLOBAL=/candidate/config"),
                 ("          SOURCE_REVISION: ${{ github.sha }}","          SOURCE_REVISION: candidate"),
                 ('echo "::error::Exact-byte publisher authorization is unavailable; preparation is not approval."','echo "approved"')]
        for before,after in changes:
            self.assertIn(before,text)
            with self.subTest(before=before),self.assertRaises(AssertionError): self.check(text.replace(before,after))

    def test_actual_constant_refusal_ignores_forged_success_data(self):
        steps=self.check(WORKFLOW.read_text())
        with tempfile.TemporaryDirectory() as temporary:
            (Path(temporary)/"prepared.json").write_text('{"decision":"publishable","approved":true}')
            result=subprocess.run(["/bin/bash","-e","-c",script(steps[4])],cwd=temporary,
                                  env={"PATH":"/usr/bin:/bin","QUALIFICATION_PASS":"1","PUBLICATION_AUTHORIZED":"true"},
                                  capture_output=True,text=True,timeout=5,check=False)
        self.assertEqual(result.returncode,1)
        self.assertIn("preparation is not approval",result.stdout)

    def test_invalid_source_context_fails_before_any_fetch(self):
        steps=self.check(WORKFLOW.read_text())
        for revision,repository in (("bad","owner/name"),("a"*40,"../repo"),("a"*40,"owner/name?bad")):
            result=subprocess.run(["/bin/bash","-e","-c",script(steps[2])],cwd=ROOT,
                                  env={"PATH":"/usr/bin:/bin","SOURCE_REVISION":revision,"REPOSITORY":repository},
                                  capture_output=True,text=True,timeout=5,check=False)
            with self.subTest(repository=repository):
                self.assertEqual(result.returncode,1)
                self.assertIn("invalid source context",result.stdout)

    def test_other_lane_and_global_floor_guards_remain_present(self):
        text=WORKFLOW.read_text()
        boundary="\n  publish-python-pure:\n"
        self.assertEqual(text.count(boundary),1)
        npm=text.split("\n  publish-npm:\n")[1].split(boundary)[0]
        self.assertIn("    environment: release",npm)
        self.assertIn("      id-token: write",npm)
        self.assertIn("https://registry.npmjs.org",npm)
        self.assertIn("judge decision",text)
        self.assertIn("python3 -I",text)


if __name__=="__main__": unittest.main()
