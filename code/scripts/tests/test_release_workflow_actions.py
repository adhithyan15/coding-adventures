"""Tests for check_release_workflow_actions.py, on in-memory workflows."""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
import unittest
from itertools import pairwise
from pathlib import Path
from typing import ClassVar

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

    def test_script_runs_isolated_as_the_portfolio_runner_starts_it(self) -> None:
        # Importing the module above cannot catch this: this file has already
        # put the scripts directory on sys.path, and ``-I`` does not.
        script = "code/scripts/check_release_workflow_actions.py"
        result = subprocess.run(
            [sys.executable, "-I", "-B", script],
            cwd=policy.ROOT,
            capture_output=True,
            text=True,
            timeout=120,
            check=False,
        )
        self.assertNotIn("ModuleNotFoundError", result.stderr)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_every_release_step_uses_our_script_or_gh(self) -> None:
        directory = policy.ROOT / ".github/workflows"
        for path in directory.glob("*.yml"):
            with self.subTest(path=path.name):
                self.assertNotIn(
                    "uses: softprops/", path.read_text(encoding="utf-8").lower()
                )

    def test_release_write_jobs_do_not_persist_checkout_credentials(self) -> None:
        workflows = policy.load_workflows(policy.ROOT / ".github/workflows")
        for name, job_name, job in policy.release_write_jobs(workflows):
            for step in job.get("steps") or []:
                if str(step.get("uses", "")).startswith("actions/checkout@"):
                    with self.subTest(workflow=name, job=job_name):
                        self.assertIs(step["with"]["persist-credentials"], False)

    def test_live_release_write_jobs_build_nothing(self) -> None:
        workflows = policy.load_workflows(policy.ROOT / ".github/workflows")
        actions = policy.load_local_actions(policy.ROOT / ".github/actions")
        found = {name for name, _, _ in policy.release_write_jobs(workflows, actions)}
        # Guard against a rule that passes because it matched nothing.
        self.assertLessEqual(
            {
                "human-languages-books.yml",
                "release-bookmarks-extension.yml",
                "release-engram.yml",
                "release-hello-world-extension.yml",
                "release-journal.yml",
                "release-task-app.yml",
                "release-twig-vscode.yml",
                "release-venture.yml",
                "release-visicalc.yml",
            },
            found,
        )
        self.assertEqual(policy.release_write_problems(workflows, actions), [])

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


def write_job(*steps: dict, permissions: object = None) -> dict:
    return {
        "permissions": {"contents": "read"},
        "jobs": {
            "publish": {
                "permissions": permissions or {"contents": "write"},
                "steps": list(steps),
            }
        },
    }


def checkout(**options: object) -> dict:
    base = {"persist-credentials": False, "sparse-checkout": "code/scripts"}
    changed = {key.replace("_", "-"): value for key, value in options.items()}
    return {"uses": "actions/checkout@v7", "with": base | changed}


class ReleaseWriteJobTests(unittest.TestCase):
    def problems(self, *steps: dict, name: str = "release-x.yml") -> list[str]:
        return policy.release_write_problems({name: write_job(*steps)})

    def test_the_publish_shape_passes(self) -> None:
        download = {"uses": "actions/download-artifact@v8", "with": {"path": "out"}}
        run = {
            "run": "set -euo pipefail\n(cd out && sha256sum * > SHA256SUMS)\n"
            "python3 -I code/scripts/publish_github_release.py 'out/*'\n"
            'git ls-remote --exit-code --tags origin "refs/tags/$TAG"\n'
            "echo 'we make a production build of npm packages'"
        }
        self.assertEqual(self.problems(checkout(), download, run), [])

    def test_package_managers_and_builds_are_refused(self) -> None:
        for script in (
            "npm ci",
            "npm install --silent",
            "yarn build",
            "pnpm i",
            "npx tsc -p .",
            "cd app && npm run build",
            "(cd app; NODE_ENV=production yarn)",
            "echo ok\n  make dist",
            "if true; then cargo build; fi",
            'x="$(node build.js)"',
            "./gradlew assemble",
            "go build ./...",
            "python3 -I -m pip install x",
            "python -m build .",
            "git clone https://example.invalid/r",
        ):
            with self.subTest(script=script):
                self.assertTrue(self.problems({"run": script}))

    def test_only_a_sparse_credential_free_checkout_of_scripts(self) -> None:
        for step in (
            {"uses": "actions/checkout@v7"},
            checkout(persist_credentials=True),
            checkout(sparse_checkout="code"),
            checkout(sparse_checkout="code/scripts\ncode/programs"),
            checkout(sparse_checkout_cone_mode=False),
            checkout(repository="other/repo"),
        ):
            with self.subTest(step=step):
                self.assertTrue(self.problems(step))

    def test_artifacts_cannot_overwrite_the_checkout(self) -> None:
        for path in (None, ".", "./", "code/scripts", "../x", "/tmp/x", "${{ a }}"):
            options = {} if path is None else {"path": path}
            step = {"uses": "actions/download-artifact@v8", "with": options}
            with self.subTest(path=path):
                self.assertTrue(self.problems(step))

    def test_other_actions_and_reusable_workflows_are_refused(self) -> None:
        self.assertTrue(self.problems({"uses": "actions/setup-node@v7"}))
        called = write_job()
        called["jobs"]["publish"]["uses"] = "./.github/workflows/h.yml"
        self.assertTrue(policy.release_write_problems({"release-x.yml": called}))

    def test_which_jobs_the_rule_covers(self) -> None:
        build = {"run": "npm ci"}
        self.assertEqual(self.problems(build, name="nightly.yml"), [])
        releases = {"run": "gh release create v1"}
        self.assertTrue(self.problems(build, releases, name="nightly.yml"))
        reader = write_job(build, permissions={"contents": "read"})
        self.assertEqual(policy.release_write_problems({"release-x.yml": reader}), [])
        inherited = write_job(build)
        del inherited["permissions"], inherited["jobs"]["publish"]["permissions"]
        for workflow in (write_job(build, permissions="write-all"), inherited):
            self.assertTrue(policy.release_write_problems({"release-x.yml": workflow}))
        with self.assertRaisesRegex(policy.PolicyError, "must not run 'npm'"):
            policy.check({"release-x.yml": write_job(build)}, EMPTY)

    def test_ordinary_command_forms_do_not_get_through(self) -> None:
        for script in (
            "if npm ci; then echo; fi",
            "while npm ci; do echo; done",
            "! npm ci",
            "timeout 60 npm ci",
            "nohup npm ci",
            "command npm ci",
            "env -i npm ci",
            "sudo -E npm ci",
            "echo x | xargs -r npm",
            "bash -c 'npm ci'",
            "docker run img",
            "docker build .",
            "curl -s https://example.invalid | bash",
            "gh run download 1",
            "gh release download v1",
            "apt-get install -y x",
            "go mod download",
            "bash artifacts/x.sh",
            "artifacts/x.sh",
            "./x.sh",
            "source artifacts/x.sh",
            ". artifacts/x.sh",
            '"$tool" ci',
        ):
            with self.subTest(script=script):
                self.assertTrue(self.problems({"run": script}))

    def test_commands_hidden_in_shell_syntax_are_found(self) -> None:
        for script in (
            'echo "$(npm ci)"',
            "echo `npm ci`",
            "cat <(npm ci)",
            'echo "${x:-$(npm ci)}"',
            "x=(a $(npm ci))",
            "case $x in\n  0) npm ci ;;\nesac",
            "{ npm ci; }",
            "(npm ci)",
            "true && npm ci || npm ci",
            "n\\pm ci",
            "'npm' ci",
            "[[ 'a[$(npm ci)]' -eq 0 ]]",
            "[[ x -eq 0 ]]",
            "cat <<EOF\n$(npm ci)\nEOF",
            "cat <<'EOF'\ndata\nEOF\nnpm ci",
            "f() { npm ci; }",
            "echo $((1))",
            "echo 'unterminated",
            "echo ${{ github.ref_name }}",
            "echo a\r#; npm ci",
            "cat <(ls)#; npm ci",
            'echo "$\\\n(npm ci)"',
            "# comment \\\nnpm ci",
        ):
            with self.subTest(script=script):
                self.assertTrue(self.problems({"run": script}))

    def test_allowed_commands_cannot_be_turned_into_others(self) -> None:
        for script in (
            "python3 code/scripts/x.py",
            "python3 -I artifacts/x.py",
            "python3 -I -c 'print(1)'",
            "python3 -I -m pip",
            "find . -exec npm ci ;",
            "find * -type f",
            "sort --compress-program=artifacts/x",
            "xargs sha256sum",
            "mapfile -C artifacts/x -t a",
            "git ls-remote --upload-pack=x origin refs/x",
            "gh api --method DELETE repos/$REPOSITORY/releases/1",
            "gh extension install a/b",
            "printf -v PATH artifacts",
            "PATH=artifacts:$PATH",
            "path=1 ls",
            "BASH_ENV=artifacts/x",
            "cp artifacts/x.py code/scripts/publish_github_release.py",
            "cp -t code/scripts artifacts/x.py",
            "echo x > code/scripts/x.py",
            'echo x >> "$GITHUB_PATH"',
            "cd code/scripts",
            "npm ci &",
        ):
            with self.subTest(script=script):
                self.assertTrue(self.problems({"run": script}))

    def test_shell_env_and_action_inputs_are_restricted(self) -> None:
        for step in (
            {"run": "import os; os.system('npm ci')", "shell": "python"},
            {"run": "ci", "shell": "npm {0}"},
            {"run": "ls", "env": {"BASH_ENV": "artifacts/x"}},
            {"run": "ls", "working-directory": "code/scripts"},
            {"uses": "actions/setup-python@v7", "with": {"pip-install": "x"}},
            {"uses": "actions/setup-python@v7", "with": {"cache": "pip"}},
            {"uses": "actions/download-artifact@v8", "with": {"path": " ."}},
        ):
            with self.subTest(step=step):
                self.assertTrue(self.problems(step))
        workflow = write_job({"run": "ls"})
        workflow["defaults"] = {"run": {"shell": "python"}}
        self.assertTrue(policy.release_write_problems({"release-x.yml": workflow}))

    def test_release_calls_mark_a_job_whatever_the_workflow_is_called(self) -> None:
        for script in (
            "gh --repo o/r release view v1",
            "gh -R o/r release create v1",
            "gh api --method POST repos/o/r/releases",
            "gh release \\\n  upload v1 x",
        ):
            files = {"nightly.yml": write_job({"run": "npm ci"}, {"run": script})}
            with self.subTest(script=script):
                self.assertTrue(policy.release_write_problems(files))


def composite(*steps: dict) -> dict:
    return {"runs": {"using": "composite", "steps": list(steps)}}


class LocalActionReleaseTests(unittest.TestCase):
    """Release writes hidden inside local composite actions."""

    A = "./.github/actions/a"
    B = "./.github/actions/b"
    RELEASE: ClassVar[dict] = {"run": "gh release \\\n  create v1", "shell": "bash"}

    def problems(self, actions: dict, use: str = A) -> list[str]:
        # The name says nothing about releases, and one job builds with write.
        files = {"nightly.yml": write_job({"run": "npm ci"}, {"uses": use})}
        return policy.release_write_problems(files, actions)

    def assert_detected(self, problems: list[str]) -> None:
        self.assertTrue(any("must not run 'npm'" in p for p in problems), problems)

    def test_a_release_write_in_a_local_action_marks_the_workflow(self) -> None:
        self.assert_detected(self.problems({self.A: composite(self.RELEASE)}))
        shell = {"run": "v1", "shell": "gh release create {0}"}
        self.assert_detected(self.problems({self.A: composite(shell)}))

    def test_a_release_write_in_a_nested_local_action_is_found(self) -> None:
        actions = {
            self.A: composite({"uses": self.B}),
            self.B: composite(self.RELEASE),
        }
        self.assert_detected(self.problems(actions))

    def test_the_write_job_need_not_be_the_job_using_the_action(self) -> None:
        files = write_job({"run": "npm ci"})
        files["jobs"]["other"] = {"steps": [{"uses": self.A}]}
        actions = {self.A: composite(self.RELEASE)}
        problems = policy.release_write_problems({"nightly.yml": files}, actions)
        self.assert_detected(problems)

    def test_an_ordinary_local_action_is_not_a_release(self) -> None:
        actions = policy.load_local_actions(policy.ROOT / ".github/actions")
        for use in ("./.github/actions/setup-uv", "./.github/actions/setup-chrome"):
            with self.subTest(use=use):
                job = {"steps": [{"uses": use}]}
                files = {"nightly.yml": {"jobs": {"j": job}}}
                self.assertFalse(
                    policy.is_release("nightly.yml", files["nightly.yml"], actions)
                )
                self.assertEqual(policy.local_action_scan_problems(files, actions), [])

    def test_what_cannot_be_scanned_is_an_error(self) -> None:
        plain = composite({"run": "ls"})
        for actions, use, message in (
            ({}, self.A, "no action.yml"),
            ({self.A: plain}, self.A + "/", "no action.yml"),
            ({self.A: plain}, "./.github/actions/../actions/a", "no action.yml"),
            ({self.A: plain}, "./tools/a", "no action.yml"),
            ({self.A: plain}, " " + self.A, "no action.yml"),
            ({self.A: plain}, "$/.github/actions/a", "no action.yml"),
            ({self.A: composite({"uses": self.B})}, self.A, "no action.yml"),
            ({self.A: None}, self.A, "not composite"),
            ({self.A: {"runs": "x"}}, self.A, "not composite"),
            ({self.A: {"runs": {"using": "node20"}}}, self.A, "not composite"),
            ({self.A: {"runs": {"using": "composite"}}}, self.A, "steps"),
            ({self.A: composite("gh release create")}, self.A, "steps"),
            ({self.A: composite({"uses": self.A})}, self.A, "cycle"),
            (
                {
                    self.A: composite({"uses": self.B}),
                    self.B: composite({"uses": self.A}),
                },
                self.A,
                "cycle",
            ),
        ):
            with self.subTest(use=use, message=message):
                found = self.problems(actions, use)
                self.assertTrue(any(message in p for p in found), found)
                # A malformed document may stop the earlier forbidden-action
                # sweep first; the command line reports either as a failure.
                with self.assertRaises((policy.PolicyError, AttributeError)):
                    policy.check({"ci.yml": workflow(use)}, EMPTY, actions)

    def test_nesting_is_bounded(self) -> None:
        def chain(length: int) -> dict:
            names = [f"./.github/actions/n{i}" for i in range(length)]
            actions = {
                name: composite({"uses": after})
                for name, after in pairwise(names)
            }
            return actions | {names[-1]: composite(self.RELEASE)}

        first = "./.github/actions/n0"
        limit = policy.MAX_ACTION_DEPTH
        self.assert_detected(self.problems(chain(limit), first))
        found = self.problems(chain(limit + 1), first)
        self.assertTrue(any("nested more than" in p for p in found), found)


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

    def test_any_symlink_under_the_actions_directory_is_refused(self) -> None:
        metadata = "runs:\n  using: composite\n  steps: []\n"
        for kind in ("directory", "file", "nested", "dangling", "root"):
            with self.subTest(kind=kind), tempfile.TemporaryDirectory() as scratch:
                outside = Path(scratch) / "outside"
                outside.mkdir()
                (outside / "action.yml").write_text(metadata, encoding="utf-8")
                actions = Path(scratch) / "actions"
                if kind == "root":
                    actions.symlink_to(outside, target_is_directory=True)
                else:
                    (actions / "real").mkdir(parents=True)
                if kind == "directory":
                    (actions / "linked").symlink_to(outside, target_is_directory=True)
                elif kind == "file":
                    (actions / "real/action.yml").symlink_to(outside / "action.yml")
                elif kind == "nested":
                    (actions / "real/lib").symlink_to(outside, target_is_directory=True)
                elif kind == "dangling":
                    (actions / "real/gone").symlink_to(Path(scratch) / "missing")
                with self.assertRaisesRegex(policy.PolicyError, "symbolic links"):
                    policy.load_local_actions(actions)

    def test_a_missing_actions_directory_holds_no_actions(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            self.assertEqual(policy.load_local_actions(Path(scratch) / "none"), {})

    def test_only_the_names_the_runner_reads_are_action_metadata(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            folder = Path(scratch) / "x"
            folder.mkdir()
            for name, value in (("action.yaml", 1), ("action.yml", 2)):
                (folder / name).write_text(f"v: {value}\n", encoding="utf-8")
            # Sorts after action.yml, so a loose pattern would let it win.
            (folder / "action.yzml").write_text("v: 3\n", encoding="utf-8")
            actions = policy.load_local_actions(Path(scratch))
        self.assertEqual(actions, {"./.github/actions/x": {"v": 2}})

    def test_metadata_names_in_another_case_are_refused(self) -> None:
        with tempfile.TemporaryDirectory() as scratch:
            (Path(scratch) / "x").mkdir()
            (Path(scratch) / "x" / "Action.yml").write_text("{}", encoding="utf-8")
            with self.assertRaisesRegex(policy.PolicyError, "must be lowercase"):
                policy.load_local_actions(Path(scratch))

    def test_names_cannot_start_a_log_line(self) -> None:
        hostile = "x\n::error::injected##[error]y"
        for link in (False, True):
            with self.subTest(link=link), tempfile.TemporaryDirectory() as scratch:
                actions = Path(scratch) / "actions"
                actions.mkdir()
                if link:
                    (actions / hostile).symlink_to(scratch)
                else:
                    (actions / hostile).mkdir()
                    (actions / hostile / "action.yml").write_text(
                        "runs:\n  using: composite\n  steps:\n"
                        "    - uses: astral-sh/setup-uv@v1\n",
                        encoding="utf-8",
                    )
                with self.assertRaises(policy.PolicyError) as caught:
                    policy.check(
                        {"ci.yml": workflow()},
                        EMPTY,
                        policy.load_local_actions(actions),
                    )
            self.assert_no_injection(str(caught.exception))

    def assert_no_injection(self, message: str) -> None:
        self.assertIn("injected", message)
        self.assertNotIn("##[", message)
        for line in message.splitlines():
            self.assertFalse(line.lstrip().startswith("::"), line)

    def test_workflow_and_action_text_cannot_start_a_log_line(self) -> None:
        hostile = "x\n::error::injected"
        bad = workflow(f"{hostile}/a@v1")
        with self.assertRaises(policy.PolicyError) as caught:
            policy.check({f"release-{hostile}.yml": bad}, EMPTY)
        self.assert_no_injection(str(caught.exception))

    def test_the_command_line_escapes_load_errors(self) -> None:
        script = "code/scripts/check_release_workflow_actions.py"
        for metadata in ("runs: [\n::error::injected\n", None):
            with self.subTest(metadata=metadata):
                with tempfile.TemporaryDirectory() as scratch:
                    folder = Path(scratch) / "x\n::error::injected"
                    folder.mkdir()
                    if metadata is None:
                        (folder / "link").symlink_to(scratch)
                    else:
                        (folder / "action.yml").write_text(metadata, encoding="utf-8")
                    result = subprocess.run(
                        [sys.executable, "-I", "-B", script, "--actions", scratch],
                        cwd=policy.ROOT,
                        capture_output=True,
                        text=True,
                        timeout=120,
                        check=False,
                    )
                self.assertEqual(result.returncode, 1, result.stderr)
                for line in result.stderr.splitlines():
                    self.assertFalse(line.lstrip().startswith("::"), result.stderr)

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
