"""Tests for check_release_workflow_actions.py, on in-memory workflows."""

from __future__ import annotations

import json
import subprocess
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
        found = {name for name, _, _ in policy.release_write_jobs(workflows)}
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
        self.assertEqual(policy.release_write_problems(workflows), [])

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


UV = "./.github/actions/setup-uv"
UV_GLOB = ".github/actions/setup-uv/**"
PINS = "code/specs/data/third-party-dependencies/python-constraints.txt"


def filtered(
    paths: object, *steps: dict, event: str = "pull_request", key: str = "paths"
) -> dict:
    """A workflow with one path filter; ``on`` is True, as PyYAML reads it."""
    return {True: {event: {key: paths}}, "jobs": {"a": {"steps": list(steps)}}}


class PathFilterTests(unittest.TestCase):
    def problems(self, document: dict, actions: dict | None = None) -> list[str]:
        return policy.path_filter_problems({"w.yml": document}, actions or {})

    def test_the_old_release_task_app_shape_is_refused(self) -> None:
        document = yaml.safe_load(
            "on:\n"
            "  pull_request:\n"
            "    paths: [.github/workflows/release-task-app.yml]\n"
            "jobs:\n"
            "  validate:\n"
            "    steps:\n"
            f"      - uses: {UV}\n"
            f"      - env: {{UV_CONSTRAINT: '${{{{ github.workspace }}}}/{PINS}'}}\n"
            "        run: uv pip install pytest\n"
        )
        self.assertEqual(
            self.problems(document),
            [
                f"w.yml: pull_request.paths must list {UV_GLOB}",
                f"w.yml: pull_request.paths must list {PINS}",
            ],
        )

    def test_the_live_release_task_app_filter_is_what_passes(self) -> None:
        workflows = policy.load_workflows(policy.ROOT / ".github/workflows")
        actions = policy.load_local_actions(policy.ROOT / ".github/actions")
        self.assertEqual(policy.path_filter_problems(workflows, actions), [])
        live = workflows["release-task-app.yml"][True]["pull_request"]["paths"]
        for entry in (UV_GLOB, PINS):
            live.remove(entry)
            with self.subTest(removed=entry):
                found = policy.path_filter_problems(workflows, actions)
                self.assertEqual(len(found), 1, found)
                self.assertIn(entry, found[0])
            live.append(entry)

    def test_covering_entries(self) -> None:
        step = {"uses": UV}
        for entry in (UV_GLOB, ".github/actions/**", ".github/**", "**"):
            with self.subTest(entry=entry):
                self.assertEqual(self.problems(filtered([entry], step)), [])
        for entry in (
            ".github/actions/setup-uv",
            ".github/actions/setup-uv/*",
            ".github/actions/setup-uv/action.yml",
            ".github/actions/setup-u/**",
            ".github/actions/setup-chrome/**",
        ):
            with self.subTest(entry=entry):
                self.assertTrue(self.problems(filtered([entry], step)))

    def test_every_filtered_event_is_checked(self) -> None:
        for event in policy.FILTERED_EVENTS:
            document = filtered(["src/**"], {"uses": UV + "/"}, event=event)
            with self.subTest(event=event):
                self.assertEqual(
                    self.problems(document),
                    [f"w.yml: {event}.paths must list {UV_GLOB}"],
                )

    def test_exclusions_and_unreadable_filters_fail(self) -> None:
        step = {"uses": UV}
        late = filtered([UV_GLOB, "!**/*.txt"], step)
        self.assertTrue(self.problems(late))
        self.assertEqual(self.problems(filtered(["!**/*.md", UV_GLOB], step)), [])
        self.assertTrue(self.problems(filtered(UV_GLOB, step)))
        ignored = filtered(["docs/**"], step, key="paths-ignore")
        self.assertIn("paths-ignore", self.problems(ignored)[0])

    def test_nothing_is_asked_of_unaffected_workflows(self) -> None:
        unfiltered = {"on": {"pull_request": None}, **workflow(UV)}
        for document in (
            unfiltered,
            {"on": ["push", "pull_request"], **workflow(UV)},
            filtered(["src/**"], {"uses": "actions/checkout@v7"}),
        ):
            with self.subTest(document=document):
                self.assertEqual(self.problems(document), [])

    def test_nested_actions_and_called_workflows_are_followed(self) -> None:
        action = {"runs": {"steps": [{"uses": UV}, {"run": f"cat {PINS}"}]}}
        called = {"on": "workflow_call", **workflow("./.github/actions/a/b")}
        caller = filtered(["src/**"])
        caller["jobs"] = {"c": {"uses": "./.github/workflows/called.yml"}}
        found = policy.path_filter_problems(
            {"w.yml": caller, "called.yml": called},
            {"./.github/actions/a/b": action},
        )
        self.assertEqual(
            [line.rpartition(" ")[2] for line in found],
            [
                ".github/actions/a/b/**",
                UV_GLOB,
                ".github/workflows/called.yml",
                PINS,
            ],
        )

    def test_the_whole_check_reports_filter_problems(self) -> None:
        with self.assertRaisesRegex(policy.PolicyError, "paths must list"):
            policy.check({"w.yml": filtered(["src/**"], {"uses": UV})}, EMPTY)


if __name__ == "__main__":
    unittest.main()
