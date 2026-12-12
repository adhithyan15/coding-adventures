"""Unsupported lanes have no build/upload authority; actual scripts refuse."""

from __future__ import annotations

import re
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT=Path(__file__).resolve().parents[3]
WORKFLOW=ROOT/".github/workflows/publish.yml"
PROFILES={
    "publish-python-pure":("Python pure publication","[parse-tag, verify-tag, judge]",
                           "needs.parse-tag.outputs.language == 'python' && needs.parse-tag.outputs.has_native == 'false'"),
    "publish-python-native-build":("Python native build","[parse-tag, verify-tag, judge]",
                                   "needs.parse-tag.outputs.language == 'python' && needs.parse-tag.outputs.has_native == 'true'"),
    "publish-python-native-upload":("Python native publication","[parse-tag, verify-tag, judge, publish-python-native-build]",
                                    "needs.parse-tag.outputs.language == 'python' && needs.parse-tag.outputs.has_native == 'true'"),
    "publish-ruby":("Ruby publication","[parse-tag, verify-tag, judge]","needs.parse-tag.outputs.language == 'ruby'"),
}


def blocks(text):
    if text.count("\njobs:\n")!=1:
        raise AssertionError("unsupported jobs boundary")
    jobs=text.split("\njobs:\n")[1]
    found=list(re.finditer(r"(?m)^  ([a-z0-9-]+):\n",jobs))
    result={}
    for index,item in enumerate(found):
        if item[1] in result:
            raise AssertionError("duplicate job boundary")
        result[item[1]]=jobs[item.end():found[index+1].start() if index+1<len(found) else len(jobs)]
    return result


class UnsupportedPublishersTests(unittest.TestCase):
    def check(self,text):
        jobs=blocks(text)
        result={}
        for job,(label,needs,condition) in PROFILES.items():
            self.assertIn(job,jobs)
            body=jobs[job]
            keys=re.findall(r"(?m)^    ([a-z0-9-]+):",body)
            self.assertEqual(set(keys),{"name","needs","if","runs-on","permissions","steps"})
            self.assertEqual(len(keys),6)
            self.assertIn("    name: "+label+" (unavailable)\n",body)
            self.assertIn("    needs: "+needs+"\n",body)
            self.assertIn("    if: "+condition+"\n",body)
            self.assertIn("    runs-on: ubuntu-latest\n",body)
            self.assertIn("    permissions:\n      contents: read\n    steps:\n",body)
            self.assertEqual(body.count("\n      - name:"),1)
            self.assertIn("      - name: Refuse unavailable package profile\n        run: |\n",body)
            self.assertEqual(re.findall(r"(?m)^        ([a-z0-9-]+):",body),["run"])
            for forbidden in ("environment:","id-token:","secrets.","uses:","matrix:","strategy:","continue-on-error:"):
                self.assertNotIn(forbidden,body)
            script_lines=[]
            for line in body.split("        run: |\n")[1].splitlines():
                if line and not line.startswith("          "): break
                script_lines.append(line[10:] if line else "")
            script="\n".join(script_lines).rstrip()+"\n"
            self.assertEqual(script,'echo "::error::'+label+' profile is unavailable; no build or upload is authorized."\nexit 1\n')
            result[job]=script
        return result

    def test_actual_unsupported_jobs_are_identity_free_and_closed(self):
        self.assertEqual(set(self.check(WORKFLOW.read_text())),set(PROFILES))

    def test_each_actual_refusal_ignores_forged_success_and_override_environment(self):
        for job,script in self.check(WORKFLOW.read_text()).items():
            with tempfile.TemporaryDirectory() as temporary:
                (Path(temporary)/"approved.json").write_text('{"decision":"publishable","approved":true}')
                result=subprocess.run(["/bin/bash","-e","-c",script],cwd=temporary,
                                      env={"PATH":"/usr/bin:/bin","QUALIFICATION_PASS":"1","APPROVED":"true"},
                                      capture_output=True,text=True,timeout=5,check=False)
            with self.subTest(job=job):
                self.assertEqual(result.returncode,1)
                self.assertIn("no build or upload is authorized",result.stdout)

    def test_identity_actions_skips_and_modified_source_selector_mutations_refuse(self):
        text=WORKFLOW.read_text()
        for job in PROFILES:
            original=blocks(text)[job]
            changes=[("    runs-on: ubuntu-latest","    environment: release\n    runs-on: ubuntu-latest"),
                     ("      contents: read","      contents: read\n      id-token: write"),
                     ("    steps:","    env:\n      KEY: ${{ secrets.INERT_PLACEHOLDER }}\n    steps:"),
                     ("        run: |","        if: false\n        run: |"),
                     ("        run: |","        continue-on-error: true\n        run: |"),
                     ("        run: |","        uses: inert/action\n        run: |"),
                     ("          exit 1","          exit 0"),
                     ("    if: "+PROFILES[job][2],"    if: true")]
            for before,after in changes:
                self.assertIn(before,original)
                altered=text.replace(original,original.replace(before,after),1)
                with self.subTest(job=job,before=before),self.assertRaises(AssertionError): self.check(altered)

    def test_duplicate_or_missing_job_boundaries_refuse(self):
        text=WORKFLOW.read_text()
        with self.assertRaises(AssertionError): self.check(text.replace("\n  publish-ruby:\n","\n  removed-ruby:\n"))
        with self.assertRaises(AssertionError): self.check(text+"\n  publish-ruby:\n    steps: []\n")

    def test_rust_quarantine_npm_and_floor_context_remain_present(self):
        jobs=blocks(WORKFLOW.read_text())
        self.assertIn("unavailable exact-byte publisher authorization",jobs["publish-crates"])
        self.assertNotIn("id-token:",jobs["publish-crates"])
        self.assertIn("environment: release",jobs["publish-npm"])
        self.assertIn("--ignore-scripts",jobs["publish-npm"])
        self.assertIn("judge decision",jobs["attest"])


if __name__=="__main__": unittest.main()
