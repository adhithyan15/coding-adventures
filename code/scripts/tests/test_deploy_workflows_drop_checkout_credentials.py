"""Deploy workflows must not leave a write token in the checkout.

`actions/checkout` stores the job's GITHUB_TOKEN in `.git/config` unless told
`persist-credentials: false`. The Pages deploy workflows run with
`contents: write` -- the token can push to any branch -- and between the
checkout and the publish step they run third-party build code: `npm install`
or `npm ci` of hundreds of packages, Vite, Rust build scripts. Any of it can
read `.git/config`.

None of them needs the stored token. Every one publishes through
`peaceiris/actions-gh-pages` with the token passed explicitly as
`github_token`, which clones `gh-pages` into its own directory, and no step
fetches or pushes with the checkout's git. So the checkout drops it:

    checkout (persist-credentials: false)  ->  build (no token on disk)
                                           ->  peaceiris (github_token: input)

This test fails when a workflow that publishes through peaceiris has a
checkout that keeps its credentials, so a new deploy workflow copied from an
old template cannot quietly reintroduce the exposure.

Some go further and keep the write token out of the building job altogether:

    build   (contents: read)   checkout -> npm ci -> build -> upload dist/
    publish (contents: write)  download -> peaceiris        (nothing else)

Every ``deploy-*.yml`` that publishes through peaceiris is held to that shape,
except those still listed in ``code/specs/data/deploy-split/exempt.json``. That
list only shrinks: it may not gain an entry relative to ``origin/main``, and an
entry for a workflow that no longer needs it is an error.

The split rules read a real YAML parse (PyYAML, which the runner's system
``python3`` ships), so quoting and layout cannot change their meaning.
"""

from __future__ import annotations

import json
import re
import subprocess
import unittest
from collections.abc import Iterator
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[3]
WORKFLOWS = ROOT / ".github" / "workflows"
EXEMPT_FILE = "code/specs/data/deploy-split/exempt.json"
BASE_REF = "origin/main"
PUBLISHER = re.compile(r"peaceiris/actions-gh-pages@", re.IGNORECASE)


# Any spelling GitHub accepts: quoted or not, extra spaces, any letter case
# (owner/repo names resolve case-insensitively).
CHECKOUT = re.compile(
    r"^(?P<indent>\s*)(?P<dash>-\s+)?uses:\s*[\"']?actions/checkout@", re.IGNORECASE
)
# The setting only counts inside the step's `with:` block.
WITH_DROPS_CREDENTIALS = re.compile(
    r"(?ms)^\s+with:\s*$.*?^\s+persist-credentials:\s*false\s*$"
)


# Everything the job with the write token may use, each pinned to a commit.
PUBLISH_ACTIONS = (
    "actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333",
    "peaceiris/actions-gh-pages@84c30a85c19949d7eee79c4ff27748b70285e453",
)
# Keys allowed on that job and its steps. Anything else (`if`, `env`,
# `container`, `run`, `continue-on-error`, ...) can change what runs or when.
PUBLISH_JOB_KEYS = {"name", "needs", "runs-on", "timeout-minutes", "permissions", "steps"}
PUBLISH_STEP_KEYS = {"name", "uses", "with"}

EXPRESSION = re.compile(r"\$\{\{(.*?)\}\}", re.DOTALL)
SECRET = re.compile(r"\bsecrets\b(?:\s*\.\s*([A-Za-z0-9_-]+))?", re.IGNORECASE)
# `npm install` and every alias npm accepts for it, after any flags.
NPM_INSTALL = re.compile(
    r"\bnpm\b[^\n;&|]*?\s"
    r"(?:install|i|in|ins|inst|insta|instal|isnt|isnta|isntal|isntall|add|it|install-test)"
    r"(?![\w-])"
)


def strings(value: object, key: str = "") -> Iterator[tuple[str, str]]:
    """Every (nearest mapping key, string) in a parsed document."""
    if isinstance(value, str):
        yield key, value
    elif isinstance(value, dict):
        for name, item in value.items():
            yield from strings(item, str(name))
    elif isinstance(value, list):
        for item in value:
            yield from strings(item, key)


def secret_problems(document: object) -> list[str]:
    """Uses of any secret other than ``GITHUB_TOKEN``."""
    problems = []
    for key, text in strings(document):
        # `if:` is an expression with or without `${{ }}`.
        bodies = [text] if key == "if" else EXPRESSION.findall(text)
        if key == "secrets":
            problems.append(f"secrets are handed on: {text}")
        for body in bodies:
            for match in SECRET.finditer(body):
                if (match[1] or "").upper() != "GITHUB_TOKEN":
                    problems.append(f"uses a secret other than GITHUB_TOKEN: {body.strip()}")
    return problems


def is_flow(node: yaml.Node) -> bool:
    """Whether ``node`` or anything in it is written ``{...}`` or ``[...]``."""
    if isinstance(node, yaml.MappingNode):
        children = [item for pair in node.value for item in pair]
    elif isinstance(node, yaml.SequenceNode):
        children = node.value
    else:
        return False
    return bool(node.flow_style) or any(is_flow(child) for child in children)


def publish_steps_are_flow(text: str) -> bool:
    def value_of(node: yaml.Node, name: str) -> yaml.Node | None:
        if isinstance(node, yaml.MappingNode):
            for key, value in node.value:
                if key.value == name:
                    return value
        return None

    node = yaml.compose(text, Loader=yaml.SafeLoader)
    for name in ("jobs", "publish"):
        if isinstance(node, yaml.MappingNode) and node.flow_style:
            return True
        node = value_of(node, name)
    if isinstance(node, yaml.MappingNode) and node.flow_style:
        return True
    steps = value_of(node, "steps")
    return steps is not None and is_flow(steps)


def writes(permissions: object) -> bool:
    if isinstance(permissions, dict):
        return any(str(level).strip().lower() == "write" for level in permissions.values())
    return str(permissions).strip().lower() == "write-all"


def split_problems(text: str) -> list[str]:
    """Why ``text`` does not keep the write token away from the build."""
    document = yaml.safe_load(text)
    jobs = document.get("jobs") or {}
    problems = secret_problems(document)

    if document.get("permissions") != {"contents": "read"}:
        problems.append("the workflow default is not exactly `contents: read`")
    writers = [n for n, job in jobs.items() if writes(job.get("permissions", {}))]
    if writers != ["publish"]:
        problems.append(f"write access belongs to `publish` alone, not {writers}")

    publish = jobs.get("publish") or {}
    steps = publish.get("steps") or []
    if publish.get("needs") not in ("build", ["build"]):
        problems.append("`publish` does not need `build` alone")
    if publish.get("permissions") != {"contents": "write"}:
        problems.append("`publish` permissions are not exactly `contents: write`")
    for extra in sorted(set(publish) - PUBLISH_JOB_KEYS):
        problems.append(f"`publish` may not set `{extra}`")
    for step in steps:
        for extra in sorted(set(step) - PUBLISH_STEP_KEYS):
            problems.append(f"a `publish` step may not set `{extra}`")
        download = "download-artifact@" in str(step.get("uses"))
        if download and set(step.get("with") or {}) != {"name", "path"}:
            problems.append("the download takes exactly `name` and `path`")
    used = tuple(str(step.get("uses")) for step in steps)
    if used != PUBLISH_ACTIONS:
        problems.append(f"`publish` uses {list(used)}")
    if publish_steps_are_flow(text):
        problems.append("`publish` must be written in block style")

    for name, job in jobs.items():
        for step in [job, *(job.get("steps") or [])]:
            run = str(step.get("run", "")).replace("\\\n", " ")
            if NPM_INSTALL.search(run):
                problems.append(f"`{name}` uses `npm install` where `npm ci` belongs")

    build = jobs.get("build") or {}
    if build.get("permissions") != {"contents": "read"}:
        problems.append("`build` does not declare exactly `contents: read`")
    build_steps = build.get("steps") or []
    for step in [build, *build_steps]:
        # Either one lets the check be skipped or its failure be ignored.
        for key in ("continue-on-error", "if"):
            if key in step:
                problems.append(f"`build` may not set `{key}`")
    described = [f"{step.get('run', '')} {step.get('uses', '')}" for step in build_steps]
    order = [
        next((i for i, step in enumerate(described) if wanted in step), -1)
        for wanted in ("npm ci", "npm run build", "check-dist-cli.mjs dist", "actions/upload-artifact@")
    ]
    if -1 in order or order != sorted(order):
        problems.append("`build` must install, build, check, then upload")
    return problems


def publishing_deploys() -> dict[str, str]:
    """``deploy-*.yml`` files that publish through peaceiris: name -> text."""
    found = {}
    for path in sorted(WORKFLOWS.glob("deploy-*.y*ml")):
        text = path.read_text(encoding="utf-8")
        if PUBLISHER.search(text):
            found[path.name] = text
    return found


def parse_exempt(text: str) -> list[str]:
    data = json.loads(text)
    entries = data["entries"]
    if data["schema"] != 1 or entries != sorted(set(entries)):
        raise ValueError(f"{EXEMPT_FILE}: schema 1 with sorted, unique entries")
    return entries


def base_exempt(ref: str) -> list[str] | None:
    """The list at ``ref``, or ``None`` if the file is not there yet.

    An unknown ref raises, so the growth check cannot silently switch off.
    """

    def git(*args: str) -> str:
        return subprocess.run(
            ["git", *args], cwd=ROOT, check=True, capture_output=True, text=True
        ).stdout

    sha = git("rev-parse", "--verify", f"{ref}^{{commit}}").strip()
    if not git("ls-tree", "--name-only", sha, "--", EXEMPT_FILE).strip():
        return None
    return parse_exempt(git("show", f"{sha}:{EXEMPT_FILE}"))


def exemption_problems(
    exempt: list[str], base: list[str] | None, workflows: dict[str, str]
) -> list[str]:
    problems = []
    for name, text in workflows.items():
        found = split_problems(text)
        if name not in exempt:
            problems += [f"{name}: {problem}" for problem in found]
        elif not found:
            problems.append(f"{name}: is split now; remove it from {EXEMPT_FILE}")
    for name in exempt:
        if name not in workflows:
            problems.append(f"{name}: no such publishing workflow; remove the entry")
    if base is not None:
        for name in sorted(set(exempt) - set(base)):
            problems.append(f"{name}: the exemption list may only shrink")
    return problems


def workflow_files() -> list[Path]:
    return sorted([*WORKFLOWS.glob("*.yml"), *WORKFLOWS.glob("*.yaml")])


def checkout_steps(text: str):
    """Yield (line number, step text) for each `actions/checkout` step.

    Read as text rather than parsed as YAML, so the test needs nothing beyond
    the standard library. A step runs from its `uses:` line until a line
    indented less than the step's keys, or the next `- ` item at the step's
    own level.
    """
    lines = text.splitlines()
    for number, line in enumerate(lines):
        match = CHECKOUT.match(line)
        if not match:
            continue
        key_indent = len(match["indent"]) + len(match["dash"] or "")
        block = [line]
        for following in lines[number + 1 :]:
            stripped = following.strip()
            indent = len(following) - len(following.lstrip())
            if stripped and (
                indent < key_indent
                or (indent == key_indent - 2 and stripped.startswith("- "))
            ):
                break
            block.append(following)
        yield number + 1, "\n".join(block)


class DeployWorkflowsDropCheckoutCredentialsTests(unittest.TestCase):
    def test_publishing_workflows_exist(self) -> None:
        # Guards the test itself: if the publisher were renamed, every check
        # below would pass vacuously.
        publishing = [
            path
            for path in workflow_files()
            if PUBLISHER.search(path.read_text(encoding="utf-8"))
        ]
        self.assertGreaterEqual(len(publishing), 10)

    def test_checkouts_in_publishing_workflows_drop_credentials(self) -> None:
        for path in sorted(workflow_files()):
            text = path.read_text(encoding="utf-8")
            if not PUBLISHER.search(text):
                continue
            for line, step in checkout_steps(text):
                with self.subTest(workflow=path.name, line=line):
                    self.assertRegex(
                        step,
                        WITH_DROPS_CREDENTIALS,
                        f"{path.name}:{line} checks out with the write token "
                        "left in .git/config; add `persist-credentials: false`",
                    )

    def test_deploy_workflows_are_split_or_listed(self) -> None:
        exempt = parse_exempt((ROOT / EXEMPT_FILE).read_text(encoding="utf-8"))
        workflows = publishing_deploys()
        self.assertGreaterEqual(len(workflows), 10)
        self.assertEqual(exemption_problems(exempt, base_exempt(BASE_REF), workflows), [])

    def test_the_four_split_workflows_are_not_exempt(self) -> None:
        workflows = publishing_deploys()
        for name in ("code39", "crypto", "ml-learning", "nib-web"):
            with self.subTest(workflow=name):
                self.assertEqual(split_problems(workflows[f"deploy-{name}.yml"]), [])

    def test_exemption_list_rules_can_fail(self) -> None:
        good = publishing_deploys()["deploy-code39.yml"]
        bad = good.replace("    needs: build\n", "")
        self.assertEqual(exemption_problems(["a.yml"], ["a.yml"], {"a.yml": bad}), [])
        cases = {
            "unlisted": ([], None, {"a.yml": bad}),
            "stale: now split": (["a.yml"], None, {"a.yml": good}),
            "stale: gone": (["a.yml"], None, {}),
            "grown": (["a.yml"], [], {"a.yml": bad}),
        }
        for label, (exempt, base, workflows) in cases.items():
            with self.subTest(case=label):
                self.assertNotEqual(exemption_problems(exempt, base, workflows), [])

    def test_an_unknown_base_ref_is_an_error(self) -> None:
        with self.assertRaises(subprocess.CalledProcessError):
            base_exempt("origin/no-such-branch-for-this-test")

    # Negative controls: each edit to a good workflow must be reported, and
    # for the stated reason.
    def assert_reported(self, reason: str, old: str, new: str) -> None:
        good = publishing_deploys()["deploy-code39.yml"]
        self.assertEqual(split_problems(good), [])
        self.assertIn(old, good)
        problems = split_problems(good.replace(old, new, 1))
        self.assertTrue(any(reason in p for p in problems), f"{new!r}: {problems}")

    def test_reports_a_writable_default(self) -> None:
        self.assert_reported(
            "workflow default",
            "\npermissions:\n  contents: read\n",
            "\npermissions:\n  contents: write\n",
        )

    def test_reports_quoted_write_on_a_job_other_than_publish(self) -> None:
        for quoted in ("'write'", '"write"'):
            with self.subTest(value=quoted):
                self.assert_reported(
                    "alone",
                    "    permissions:\n      contents: read\n",
                    f"    permissions:\n      contents: {quoted}\n",
                )
                self.assert_reported(
                    "alone",
                    "jobs:\n",
                    f"jobs:\n  extra:\n    permissions:\n      contents: {quoted}\n    steps: []\n",
                )

    def test_reports_flow_style_publish_steps(self) -> None:
        self.assert_reported(
            "block style",
            "        with:\n          name: site\n          path: site\n",
            "        with: {name: site, path: site}\n",
        )
        good = publishing_deploys()["deploy-code39.yml"]
        head, _, _ = good.partition("\n  publish:\n")
        flow = (
            head + "\n  publish:\n    needs: build\n    runs-on: ubuntu-latest\n"
            "    permissions:\n      contents: write\n"
            f"    steps: [{{uses: '{PUBLISH_ACTIONS[0]}', with: {{name: site, path: site}}}},"
            f" {{uses: '{PUBLISH_ACTIONS[1]}'}}]\n"
        )
        self.assertEqual(split_problems(flow), ["`publish` must be written in block style"])

    def test_reports_npm_install_and_its_aliases(self) -> None:
        for command in ("npm i", "npm install", "npm --prefix x install", "npm add", "npm it"):
            with self.subTest(command=command):
                self.assert_reported("npm install", "npm ci --ignore-scripts", command)

    def test_reports_any_other_secret(self) -> None:
        for expression in (
            "${{ secrets.DEPLOY_KEY }}",
            "${{ secrets['GITHUB_TOKEN'] }}",
            "${{ toJSON(secrets) }}",
        ):
            with self.subTest(expression=expression):
                self.assert_reported("secret", "${{ secrets.GITHUB_TOKEN }}", expression)
        self.assert_reported("secrets are handed on", "  publish:\n", "  other:\n    uses: ./x.yml\n    secrets: inherit\n  publish:\n")

    def test_reports_continue_on_error_or_if_in_build(self) -> None:
        check = "      - name: Check the built output\n"
        self.assert_reported("continue-on-error", check, check + "        continue-on-error: true\n")
        self.assert_reported("`build` may not set `if`", check, check + "        if: false\n")

    def test_reports_if_on_publish(self) -> None:
        self.assert_reported(
            "may not set `if`", "    needs: build\n", "    needs: build\n    if: always()\n"
        )

    def test_reports_extra_download_keys(self) -> None:
        for extra in ("run-id: 1", "github-token: x", "repository: a/b"):
            with self.subTest(key=extra):
                self.assert_reported(
                    "exactly `name` and `path`",
                    "          path: site\n",
                    f"          path: site\n          {extra}\n",
                )
        self.assert_reported("exactly `name` and `path`", "          name: site\n          path: site\n", "          path: site\n")

    def test_reports_anything_run_or_added_in_publish(self) -> None:
        anchor = "          path: site\n"
        self.assert_reported("may not set `run`", anchor, anchor + "\n      - run: npm ci\n")
        self.assert_reported("`publish` uses", anchor, anchor + "\n      - uses: actions/checkout@v7\n")
        self.assert_reported("`publish` uses", PUBLISH_ACTIONS[0], "actions/download-artifact@v8")

    def test_reports_a_missing_dependency_or_check(self) -> None:
        self.assert_reported("does not need", "    needs: build\n", "")
        self.assert_reported("then upload", "check-dist-cli.mjs dist", "true")

    def test_step_reader_sees_both_step_shapes(self) -> None:
        text = (
            "    steps:\n"
            "      - uses: actions/checkout@v7\n"
            "        with:\n"
            "          persist-credentials: false\n"
            "      - name: Checkout again\n"
            "        uses: actions/checkout@v7\n"
            "      - run: echo persist-credentials: false\n"
        )
        steps = list(checkout_steps(text))
        self.assertEqual([line for line, _ in steps], [2, 6])
        self.assertIn("persist-credentials: false", steps[0][1])
        self.assertNotIn("persist-credentials", steps[1][1])

    def test_step_reader_sees_unusual_spellings(self) -> None:
        text = (
            "    steps:\n"
            '      -   uses:  "Actions/Checkout@v7"\n'
            "          env:\n"
            "            persist-credentials: false\n"
        )
        steps = list(checkout_steps(text))
        self.assertEqual(len(steps), 1)
        # Under `env:` it does nothing, so it must not count.
        self.assertNotRegex(steps[0][1], WITH_DROPS_CREDENTIALS)


if __name__ == "__main__":
    unittest.main()
