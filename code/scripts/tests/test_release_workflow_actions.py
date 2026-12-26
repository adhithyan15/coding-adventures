"""Tests for check_release_workflow_actions.py, on in-memory workflows."""

from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

import yaml

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import check_release_workflow_actions as policy

SHA = "a" * 40
EMPTY = {"version": 1, "actions": []}


def workflow(*uses: str, permissions: object = None) -> dict:
    return {
        "permissions": permissions or {"contents": "read"},
        "jobs": {"j": {"steps": [{"uses": use} for use in uses]}},
    }


def allow(action: str, *workflows: str, why: str = "reviewed") -> dict:
    entry = {"action": action, "justification": why, "workflows": list(workflows)}
    return {"version": 1, "actions": [entry]}


class LiveRepositoryTests(unittest.TestCase):
    def test_live_workflows_satisfy_the_policy(self) -> None:
        workflows = policy.load_workflows(policy.ROOT / ".github/workflows")
        document = json.loads(policy.ALLOWLIST.read_text(encoding="utf-8"))
        actions = policy.load_local_actions(policy.ROOT / ".github/actions")
        self.assertIn("./.github/actions/setup-uv", actions)
        self.assertIn("./.github/actions/setup-chrome", actions)
        self.assertGreater(policy.check(workflows, document, actions), 0)

    def test_every_release_step_uses_our_script_or_gh(self) -> None:
        directory = policy.ROOT / ".github/workflows"
        for path in directory.glob("*.yml"):
            with self.subTest(path=path.name):
                self.assertNotIn(
                    "uses: softprops/", path.read_text(encoding="utf-8").lower()
                )

    def test_release_write_jobs_do_not_persist_checkout_credentials(self) -> None:
        workflows = policy.load_workflows(policy.ROOT / ".github/workflows")
        for name in (
            "release-bookmarks-extension.yml",
            "release-engram.yml",
            "release-hello-world-extension.yml",
            "release-twig-vscode.yml",
            "release-venture.yml",
            "human-languages-books.yml",
        ):
            document = workflows[name]
            for job_name, job in document["jobs"].items():
                permissions = job.get("permissions", document.get("permissions"))
                if not policy.grants_publishing(permissions):
                    continue
                for step in job["steps"]:
                    if str(step.get("uses", "")).startswith("actions/checkout@"):
                        with self.subTest(workflow=name, job=job_name):
                            self.assertIs(step["with"]["persist-credentials"], False)

    def test_release_scripts_never_receive_expressions_inline(self) -> None:
        # `${{ }}` in run: text is shell source; release values go through env.
        directory = policy.ROOT / ".github/workflows"
        for name, document in policy.load_workflows(directory).items():
            for job in document["jobs"].values():
                for step in job.get("steps") or []:
                    run = step.get("run", "")
                    if "publish_github_release.py" in run or "gh release" in run:
                        with self.subTest(workflow=name, step=step.get("name")):
                            self.assertNotIn("${{", run)


class PolicyTests(unittest.TestCase):
    def refused(
        self,
        workflows: dict,
        message: str,
        document: dict = EMPTY,
        local_actions: dict | None = None,
    ) -> None:
        with self.assertRaisesRegex(policy.PolicyError, message):
            policy.check(workflows, document, local_actions)

    def test_first_party_actions_pass(self) -> None:
        uses = ("actions/checkout@v7", "github/codeql-action/init@v3")
        self.assertEqual(policy.check({"release-x.yml": workflow(*uses)}, EMPTY), 1)

    def test_unlisted_third_party_action_is_refused(self) -> None:
        self.refused({"release-x.yml": workflow(f"other/thing@{SHA}")}, "not allowed")

    def test_listing_is_per_workflow_and_needs_a_full_sha(self) -> None:
        document = allow("other/thing", "release-x.yml")
        good = {"release-x.yml": workflow(f"Other/Thing@{SHA}")}
        self.assertEqual(policy.check(good, document), 1)
        spread = good | {"deploy-y.yml": workflow(f"other/thing@{SHA}")}
        self.refused(spread, "deploy-y.yml: third-party action not allowed", document)
        self.refused(
            {"release-x.yml": workflow("other/thing@v1")}, "full SHA", document
        )

    def test_stale_entries_fail(self) -> None:
        self.refused(
            {"release-x.yml": workflow()},
            "stale",
            allow("other/thing", "release-x.yml"),
        )

    def test_write_permissions_make_a_workflow_publishing(self) -> None:
        bad = f"other/thing@{SHA}"
        for permissions in ({"contents": "write"}, {"id-token": "write"}, "write-all"):
            with self.subTest(permissions=permissions):
                self.refused(
                    {"ci.yml": workflow(bad, permissions=permissions)}, "not allowed"
                )
        job_level = workflow(bad)
        job_level["jobs"]["j"]["permissions"] = {"packages": "write"}
        self.refused({"ci.yml": job_level}, "not allowed")
        inherited = workflow(bad)
        del inherited["permissions"]
        self.refused({"ci.yml": inherited}, "not allowed")
        self.assertEqual(policy.check({"ci.yml": workflow(bad)}, EMPTY), 0)

    def test_a_secret_other_than_the_job_token_means_publishing(self) -> None:
        for expression in (
            "${{ secrets.RELEASE_PAT }}",
            "${{ Secrets.release_pat }}",
            "${{ secrets['RELEASE_PAT'] }}",
            "${{ toJSON(secrets) }}",
        ):
            ci = workflow("evil/publish@main")
            ci["jobs"]["j"]["steps"][0]["with"] = {"token": expression}
            with self.subTest(expression=expression):
                self.refused({"ci.yml": ci}, "not allowed")
        conditional = workflow("evil/publish@main")
        conditional["jobs"]["j"]["if"] = "secrets.KEY != ''"
        self.refused({"ci.yml": conditional}, "not allowed")
        inherit = workflow("evil/publish@main")
        inherit["jobs"]["k"] = {
            "uses": "./.github/workflows/h.yml",
            "secrets": "inherit",
        }
        self.refused({"ci.yml": inherit, "h.yml": workflow()}, "not allowed")
        own = workflow(f"other/thing@{SHA}")
        own["jobs"]["j"]["steps"][0]["env"] = {"T": "${{ secrets.GITHUB_TOKEN }}"}
        self.assertEqual(policy.check({"ci.yml": own}, EMPTY), 0)

    def test_publishing_names_match_in_any_case_and_anywhere(self) -> None:
        empty = workflow("evil/publish@main")
        empty["permissions"] = {}
        self.refused({"Release-x.yml": empty}, "not allowed")
        self.refused({"nightly-DEPLOY.yml": empty}, "not allowed")
        self.refused({"x.yml": empty | {"name": "Publish things"}}, "not allowed")
        shouting = workflow("evil/x@main", permissions={"Contents": "WRITE"})
        self.refused({"x.yml": shouting}, "not allowed")

    def test_containers_and_services_need_a_digest_and_a_listing(self) -> None:
        digest = "sha256:" + "b" * 64
        for job in (
            {"container": "evil/image:latest"},
            {"container": {"image": "evil/image:latest"}},
            {"services": {"db": {"image": "evil/image"}}},
            {"container": "${{ matrix.image }}"},
            {"steps": [{"uses": "docker://evil/image:latest"}]},
        ):
            bad = workflow()
            bad["jobs"]["j"].update(job)
            with self.subTest(job=job):
                self.refused({"release-x.yml": bad}, "pinned by digest")
        pinned = workflow(f"docker://tool/step@{digest}")
        pinned["jobs"]["j"]["container"] = f"tool/box@{digest}"
        files = {"release-x.yml": pinned}
        self.refused(files, "image not allowed: tool/box")
        images = [
            {"image": image, "justification": "why", "workflows": ["release-x.yml"]}
            for image in ("tool/box", "tool/step")
        ]
        document = EMPTY | {"images": images}
        self.assertEqual(policy.check(files, document), 1)
        self.refused({"release-x.yml": workflow()}, "stale", document)

    def test_called_workflows_and_other_forms_cannot_hide_actions(self) -> None:
        caller = workflow()
        caller["jobs"]["call"] = {"uses": "./.github/workflows/helper.yml"}
        self.refused(
            {"release-x.yml": caller, "helper.yml": workflow(f"other/thing@{SHA}")},
            "helper.yml: third-party",
        )
        self.refused({"release-x.yml": caller}, "does not exist")
        for use in ("./.github/actions/x", "${{ matrix.a }}"):
            with self.subTest(use=use):
                self.refused({"release-x.yml": workflow(use)}, "unreviewable")

    def test_quoted_and_flow_yaml_cannot_hide_an_action(self) -> None:
        text = f'permissions: {{}}\njobs: {{j: {{steps: [{{"uses": o/t@{SHA}}}]}}}}'
        self.refused({"release-x.yml": yaml.safe_load(text)}, "not allowed")

    def test_replaced_actions_are_refused_in_any_workflow(self) -> None:
        for use in (
            f"astral-sh/setup-uv@{SHA}",
            "Astral-SH/Setup-UV@v10",
            f"browser-actions/setup-chrome@{SHA}",
            "browser-actions/setup-chrome/sub/path@v2",
            "softprops/action-gh-release@v2",
        ):
            with self.subTest(use=use):
                # ci.yml here is not publishing, and it is refused all the same.
                self.refused({"ci.yml": workflow(use)}, "is forbidden")
        for name in ("astral-sh/setup-uv", "browser-actions/setup-chrome"):
            with self.assertRaisesRegex(policy.PolicyError, "forbidden"):
                policy.read_allowlist(allow(name, "release-x.yml"))

    def test_local_actions_are_reviewed(self) -> None:
        path = "./.github/actions/x"
        files = {"release-x.yml": workflow(path)}

        def action(*steps: dict, using: str = "composite") -> dict:
            return {path: {"runs": {"using": using, "steps": list(steps)}}}

        good = action({"run": "echo hi", "shell": "bash"})
        self.assertEqual(policy.check(files, EMPTY, good), 1)
        for bad, message in (
            (action({"uses": f"other/thing@{SHA}"}), "must not use"),
            (action({"uses": "actions/checkout@v7"}), "must not use"),
            (action({"uses": f"astral-sh/setup-uv@{SHA}"}), "forbidden"),
            (action({"run": "echo ${{ inputs.a }}"}), "to run: through env"),
            (
                action({"run": "echo hi", "shell": "${{ inputs.a }} {0}"}),
                "to shell: through env",
            ),
            (action(using="node20"), "must be composite"),
            ({}, "unreviewable"),
        ):
            with self.subTest(message=message):
                self.refused(files, message, EMPTY, bad)

    def test_nested_local_actions_are_scanned(self) -> None:
        path = "./.github/actions/a/b"
        with tempfile.TemporaryDirectory() as scratch:
            nested = Path(scratch) / "a" / "b"
            nested.mkdir(parents=True)
            (nested / "action.yml").write_text(
                "runs:\n  using: composite\n  steps:\n"
                f"    - uses: astral-sh/setup-uv@{SHA}\n",
                encoding="utf-8",
            )
            actions = policy.load_local_actions(Path(scratch))
        self.assertEqual(list(actions), [path])
        # Refused even when nothing that publishes calls it.
        self.refused(
            {"ci.yml": workflow()}, f"{path}: astral-sh/setup-uv is forbidden",
            EMPTY, actions,
        )
        # A publishing caller resolves to the nested file and reviews it.
        self.refused(
            {"release-x.yml": workflow(path)}, f"{path}: a local action must not use",
            EMPTY, actions,
        )

    def test_bad_allowlists_fail(self) -> None:
        for document in (
            [],
            allow("softprops/action-gh-release", "release-x.yml"),
            allow("other/thing", "release-x.yml", why=" "),
            allow("Other/Thing", "release-x.yml"),
            allow("other/thing"),
        ):
            refused = self.assertRaises(policy.PolicyError)
            with self.subTest(document=document), refused:
                policy.read_allowlist(document)


if __name__ == "__main__":
    unittest.main()
