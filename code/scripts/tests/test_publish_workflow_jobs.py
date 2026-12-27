"""publish.yml: the jobs that hold a publishing credential build nothing."""

from __future__ import annotations

import re
import sys
import unittest
from pathlib import Path

import tomllib
import yaml

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import check_release_workflow_actions as policy

ROOT = policy.ROOT
WORKFLOW = yaml.safe_load((ROOT / ".github/workflows/publish.yml").read_text("utf-8"))

#: Commands that run package code, a build backend or a resolver. A blocklist,
#: so it catches the usual mistakes, not every possible one.
BUILDS = re.compile(
    r"-m (build|pip)\b|\bsetup\.py\b|\bpip3? (install|wheel)\b|\b(pipx|uvx?|yarn|pnpm)\b|"
    r"\bgem (build|install|exec)\b|\b(bundle|rake|make|cmake|gradle|mvn|maturin|rustc)\b|"
    r"\bnpm (run|run-script|pack|ci|install|i|exec|x|test|start|rebuild)\b|\bnpx\b|"
    r"\bcargo(\s+\+\S+)?\s+(build|b|test|t|run|r|check|c|install|bench|doc|rustc|"
    r"tarpaulin|clippy)\b|\brustup run\b|\bgo (build|run|generate)\b|"
    r"\b(ba)?sh\s+(-c\b|\S+\.sh\b)|(^|[;&|(]\s*)(source|\.)\s|/BUILD\b",
    re.MULTILINE,
)


def holds_credential(job: dict) -> bool:
    return (
        job.get("environment") == "release"
        or policy.grants_publishing(job.get("permissions", WORKFLOW["permissions"]))
        or policy.reads_other_secret(job)
    )


def problems(job: dict) -> list[str]:
    """Why ``job`` may not hold a credential; empty when it may."""
    found = []
    for step in job.get("steps") or []:
        use = str(step.get("uses", ""))
        if use and use.split("/")[0] not in policy.FIRST_PARTY_OWNERS:
            found.append(f"third-party action {use}")
        if use.startswith("actions/checkout@"):
            if step["with"].get("persist-credentials") is not False:
                found.append("checkout persists credentials")
            if not step["with"].get("sparse-checkout"):
                found.append("full checkout")
        run = str(step.get("run", ""))
        joined = run.replace("\\\n", " ")
        if BUILDS.search(joined):
            found.append(f"build or install command in {step.get('name')!r}")
        for line in joined.splitlines():
            if (
                re.search(r"\bcargo(\s+\+\S+)?\s+(package|publish)\b", line)
                and "--no-verify" not in line
                and not line.lstrip().startswith("#")
                and "echo " not in line
            ):
                found.append(f"cargo would compile: {line.strip()}")
        if "${{" in run:
            found.append(f"expression inside run in {step.get('name')!r}")
    return found


class CredentialJobTests(unittest.TestCase):
    jobs = WORKFLOW["jobs"]

    def test_the_credential_holders_are_exactly_these(self) -> None:
        self.assertEqual(
            {name for name, job in self.jobs.items() if holds_credential(job)},
            {"attest", "publish-crates", "publish-npm", "publish-python-pure",
             "publish-python-native-upload", "publish-ruby"},
        )

    def test_no_credential_job_builds_or_runs_third_party_actions(self) -> None:
        for name, job in self.jobs.items():
            if holds_credential(job):
                with self.subTest(job=name):
                    self.assertEqual(problems(job), [])

    def test_build_jobs_are_read_only(self) -> None:
        builders = [name for name in self.jobs if name.startswith("build-")]
        self.assertEqual(len(builders), 4)
        for name in builders:
            with self.subTest(job=name):
                self.assertEqual(self.jobs[name]["permissions"], {"contents": "read"})
                self.assertFalse(holds_credential(self.jobs[name]))

    def test_publishers_verify_before_they_upload(self) -> None:
        for name, builder in (
            ("publish-python-pure", "build-python-pure"),
            ("publish-python-native-upload", "build-python-native-dist"),
            ("publish-ruby", "build-ruby"),
        ):
            with self.subTest(job=name):
                job = self.jobs[name]
                self.assertIn(builder, job["needs"])
                runs = [str(step.get("run", "")) for step in job["steps"]]
                verify = next(i for i, r in enumerate(runs) if "manifest.py verify" in r)
                upload = next(
                    i for i, r in enumerate(runs) if "publish_pypi.py" in r or "gem push" in r
                )
                self.assertLess(verify, upload)
                environment = job["steps"][verify]["env"]["MANIFEST_SHA256"]
                self.assertIn(f"needs.{builder}.outputs.manifest_sha256", environment)

    def test_the_checker_catches_what_it_is_for(self) -> None:
        for step in (
            {"run": "python3 -I -m build x"},
            {"run": "gem build *.gemspec"},
            {"run": "pip install twine"},
            {"run": "cargo publish -p x"},
            {"run": "cargo +stable publish -p x"},
            {"run": "cargo +1.100.0 build"},
            {"run": "python3 setup.py sdist"},
            {"run": "python3 -I -m pip download x"},
            {"run": "npm exec thing"},
            {"run": "npm x thing"},
            {"run": "pip3 wheel ."},
            {"run": "cd x && make"},
            {"run": "bash build.sh"},
            {"run": "sh -c \"$line\""},
            {"run": "source ./env"},
            {"run": "echo ${{ github.ref }}"},
            {"uses": "pypa/gh-action-pypi-publish@x"},
        ):
            with self.subTest(step=step):
                self.assertNotEqual(problems({"steps": [step]}), [])

    def test_the_ruby_push_names_its_host(self) -> None:
        runs = [str(s.get("run", "")) for s in self.jobs["publish-ruby"]["steps"]]
        pushes = [line for r in runs for line in r.splitlines() if "gem push" in line
                  and not line.lstrip().startswith("#")]
        self.assertEqual(len(pushes), 1)
        self.assertIn("gem push --host https://rubygems.org ", pushes[0])

    def test_cargo_config_is_checked_before_cargo_runs(self) -> None:
        runs = [str(s.get("run", "")) for s in self.jobs["publish-crates"]["steps"]]
        check = next(i for i, r in enumerate(runs) if "release_cargo_config.py" in r)
        package = next(i for i, r in enumerate(runs) if "cargo package" in r)
        publish = next(i for i, r in enumerate(runs) if "publish_crates.py" in r)
        self.assertLess(check, package)
        self.assertLess(package, publish)
        self.assertIn("env -u ACTIONS_ID_TOKEN_REQUEST_URL", runs[package])

    def test_rustup_toolchains_are_the_pinned_one(self) -> None:
        pinned = tomllib.loads((ROOT / "mise.toml").read_text("utf-8"))["tools"]["rust"]
        runs = "\n".join(
            str(step.get("run", "")) for job in self.jobs.values() for step in job["steps"]
        )
        used = re.findall(r"rustup (?:toolchain install|default) (\S+)", runs)
        self.assertTrue(used)
        self.assertEqual(set(used), {pinned})


if __name__ == "__main__":
    unittest.main()
