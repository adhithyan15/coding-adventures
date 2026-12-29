"""Every release workflow says, in its own text, which ref may publish.

The problem
===========

A trigger is not a guard. ``workflow_dispatch`` runs on whichever branch the
person picks, and a tag can be pushed to a commit that was never merged. A job
holding a write token that relies on the trigger alone will release either one.

Which workflows
===============

Every ``release*.yml``, and every other workflow with a job that holds
``contents: write``, ``packages: write`` or ``id-token: write``. The others
in that second group are named one by one below (deploy lanes, ``publish.yml``
and ``retire-language-ladder.yml``); a new one fails until somebody says
which it is.

``human-languages-books.yml`` is a release lane of a third kind: it releases
on a push to ``main`` and its write job must say exactly that.

The rules for ``release*.yml``
==============================

A workflow is exactly one of two *lanes*, told apart by its triggers:

===========  ==========================  =====================================
lane         triggers                    every write job's ``if:``
===========  ==========================  =====================================
tag          ``push: tags: <p>-v*``      ``github.event_name == 'push' &&
                                         startsWith(github.ref,
                                         'refs/tags/<p>-v')``
dispatch     ``workflow_dispatch``,      ``github.event_name ==
             no ``push``                 'workflow_dispatch' &&
                                         github.ref == 'refs/heads/main'``
===========  ==========================  =====================================

A tag lane also has a guard job, ``require-main``, that checks out history,
fails unless the tagged commit is an ancestor of ``origin/main``, runs nothing
from the repository, and is in the ``needs`` of every other job.

In both lanes a job without write access may only have no ``if:`` or one of
the forms in ``BUILD_IFS``. GitHub drops a job's implicit ``success()`` as
soon as its ``if:`` names any status function, in any letter case, so a job
could otherwise run although the guard had failed.

A dispatch lane creates its own tag, atomically, and only ever *creates* a
release. Every action in every release workflow is pinned to a commit SHA.

Anything this file cannot classify is a problem, not a pass. The negative
controls at the bottom mutate copies of the live files and require each
mutation to be noticed: a check nobody has seen fail proves nothing.
"""

from __future__ import annotations

import functools
import re
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

import yaml

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

WORKFLOWS = Path(__file__).resolve().parents[3] / ".github" / "workflows"

#: Deploy lanes publish web pages and have their own tests. Listed, not
#: matched by prefix, so a new one is a decision somebody makes.
DEPLOY_LANES = {
    f"deploy-{site}.yml"
    for site in (
        "arithmetic arm1-web blog busicom code39 commonmark crypto "
        "electronics-visualizers engram-docs engram eniac journal "
        "lattice-docs logic-gates macsyma ml-learning mosaic-docs nib-web "
        "products root task-app transistors unix-history visicalc"
    ).split()
}
#: ``publish.yml`` has test_publish_workflow_jobs.py. The other only removes a
#: retired directory from gh-pages.
OTHERS = {"publish.yml", "retire-language-ladder.yml"}
#: Releases from a push to main: file name -> its write job's whole ``if:``.
MAIN_LANES = {
    "human-languages-books.yml": "github.event_name == 'push' && "
    "github.ref == 'refs/heads/main' && needs.detect.outputs.books == 'true'",
}
#: Scopes that let a job change what people download.
PUBLISHING_SCOPES = ("contents", "packages", "id-token")

#: Every ``if:`` a read-only job of a lane may have, by kind of lane.
BUILD_IFS = {
    "tag": {""},
    "dispatch": {"", "github.event_name == 'workflow_dispatch'"},
}

GUARD = "require-main"
DISPATCH_IF = "github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main'"
TAG_IF = "github.event_name == 'push' && startsWith(github.ref, 'refs/tags/{0}-v')"
GUARD_STEP_IF = "startsWith(github.ref, 'refs/tags/{0}-v')"

#: The guard's script, comments and blank lines removed. Kept equal to the one
#: in publish.yml: the fully qualified ref stops a tag named ``main`` winning.
ANCESTRY = [
    "git fetch --no-tags --filter=blob:none origin "
    "+refs/heads/main:refs/remotes/origin/main",
    'if ! git merge-base --is-ancestor "$GITHUB_SHA" refs/remotes/origin/main; then',
    'echo "::error::The release tag\'s commit ($GITHUB_SHA) is not on main; '
    'refusing to publish."',
    "exit 1",
    "fi",
]

PINNED = re.compile(r"[\w.-]+(?:/[\w.-]+)+@[0-9a-f]{40}")
USES_LINE = re.compile(r"^\s*(?:-\s+)?uses:\s*(\S+)(.*)$", re.MULTILINE)
VERSION_COMMENT = re.compile(r"\s+#\s*\S+.*")
#: Naming one of these replaces the implicit ``success()`` of a job's ``if:``.
#: A second check behind ``BUILD_IFS``; expressions ignore letter case.
STATUS_FUNCTION = re.compile(r"\b(?:success|always|failure|cancelled)\s*\(", re.I)


def triggers(workflow: dict) -> dict | None:
    """The ``on:`` mapping. YAML 1.1 reads the bare key ``on`` as ``True``."""
    on = workflow.get("on", workflow.get(True))
    return on if isinstance(on, dict) else None


def lane(workflow: dict) -> tuple[str, str] | None:
    """``("tag", prefix)``, ``("dispatch", "")`` or ``None`` when unclear."""
    on = triggers(workflow)
    if on is None or set(on) - {"push", "pull_request", "workflow_dispatch"}:
        return None
    if "push" not in on:
        return ("dispatch", "") if "workflow_dispatch" in on else None
    push = on["push"]
    if not isinstance(push, dict) or set(push) != {"tags"}:
        return None
    tags = push["tags"]
    if not isinstance(tags, list) or len(tags) != 1:
        return None
    match = re.fullmatch(r"([a-z0-9][a-z0-9-]*)-v\*", str(tags[0]))
    return ("tag", match[1]) if match else None


def writes(workflow: dict, job: dict) -> bool:
    """Any write scope at all. No permissions block means the default: assume so."""
    permissions = job.get("permissions", workflow.get("permissions"))
    if isinstance(permissions, str):
        return permissions != "read-all"
    if not isinstance(permissions, dict):
        return True
    return any(level not in ("read", "none") for level in permissions.values())


def may_publish(workflow: dict, job: dict) -> bool:
    permissions = job.get("permissions", workflow.get("permissions"))
    if isinstance(permissions, str):
        return permissions != "read-all"
    if not isinstance(permissions, dict):
        return True
    return any(permissions.get(scope) == "write" for scope in PUBLISHING_SCOPES)


def needs(job: dict) -> list[str]:
    value = job.get("needs", [])
    return [value] if isinstance(value, str) else list(value)


def condition(holder: dict) -> str:
    return " ".join(str(holder.get("if", "")).split())


def code_lines(script: str) -> list[str]:
    stripped = (line.strip() for line in script.splitlines())
    return [line for line in stripped if line and not line.startswith("#")]


def guard_problems(workflow: dict, prefix: str) -> list[str]:
    """Why the ``require-main`` job would not stop an unmerged tag."""
    job = (workflow.get("jobs") or {}).get(GUARD)
    if job is None:
        return [f"has no {GUARD} job"]
    problems = []
    if set(job) - {"name", "runs-on", "steps", "timeout-minutes"}:
        problems.append(f"{GUARD} may only set name, runs-on and steps")
    if writes(workflow, job):
        problems.append(f"{GUARD} must be read-only")
    if "defaults" in workflow or "env" in workflow:
        problems.append("workflow-level env or defaults could change the guard")
    steps = job.get("steps") or []
    if len(steps) != 2:
        return problems + [f"{GUARD} must be a checkout and the check, nothing else"]
    checkout, check = steps
    options = checkout.get("with") or {}
    if (
        set(checkout) - {"name", "uses", "with"}
        or not str(checkout.get("uses", "")).startswith("actions/checkout@")
        or options.get("fetch-depth") != 0
        or set(options) - {"fetch-depth", "filter", "persist-credentials"}
    ):
        problems.append(f"{GUARD} must first check out full history (fetch-depth: 0)")
    if set(check) - {"name", "run", "if"}:
        problems.append(f"{GUARD}'s check may only set name, run and if")
    if code_lines(str(check.get("run", ""))) != ANCESTRY:
        problems.append(f"{GUARD} does not run the ancestry check")
    # Only a lane with other triggers may skip the check, and only off its tags.
    on = triggers(workflow) or {}
    allowed = {""}
    if set(on) != {"push"}:
        allowed.add(GUARD_STEP_IF.format(prefix))
    if condition(check) not in allowed:
        problems.append(f"{GUARD}'s check has an unexpected if:")
    return problems


def publishing_problems(job: dict) -> list[str]:
    """A dispatch lane's write job: atomic tag, then create only."""
    script = "\n".join(
        line
        for step in job.get("steps") or []
        for line in code_lines(str(step.get("run", "")))
    )
    problems = []
    for needed in (
        'gh api --method POST "repos/$REPOSITORY/git/refs"',
        '-f ref="refs/tags/$RELEASE_TAG" -f sha="$RELEASE_COMMIT"',
        'if [[ "$tagged_commit" != "$RELEASE_COMMIT" ]]; then',
        'gh release view "$RELEASE_TAG"',
        "git ls-remote --exit-code --tags origin",
        "--verify-tag",
    ):
        if needed not in script:
            problems.append(f"does not run: {needed}")
    for refused in (
        "--clobber",
        "--target",
        "publish_github_release",
        "gh release edit",
        "gh release upload",
    ):
        if refused in script:
            problems.append(f"must not use {refused}")
    if script.find("git/refs") > script.find("gh release create"):
        problems.append("must create the tag before the release")
    return problems


def pin_problems(text: str, workflow: dict) -> list[str]:
    jobs = (workflow.get("jobs") or {}).values()
    parsed = [
        str(holder["uses"])
        for job in jobs
        for holder in [job, *(job.get("steps") or [])]
        if "uses" in holder
    ]
    problems = [f"not pinned to a SHA: {use}" for use in parsed if not PINNED.fullmatch(use)]
    lines = USES_LINE.findall(text)
    if sorted(ref for ref, _ in lines) != sorted(parsed):
        problems.append("has a uses: written in a form this check cannot read")
    problems += [
        f"no version comment: {ref}"
        for ref, rest in lines
        if not VERSION_COMMENT.fullmatch(rest)
    ]
    return problems


def workflow_problems(text: str) -> list[str]:
    workflow = yaml.safe_load(text)
    problems = pin_problems(text, workflow)
    jobs = workflow.get("jobs") or {}
    writers = {name: job for name, job in jobs.items() if writes(workflow, job)}
    kind = lane(workflow)
    if kind is None:
        return problems + ["cannot classify the triggers: neither a tag nor a dispatch lane"]
    for name, job in jobs.items():
        if STATUS_FUNCTION.search(condition(job)):
            problems.append(f"{name}: a status function lets it run after a failure")
        if name not in writers and condition(job) not in BUILD_IFS[kind[0]]:
            problems.append(f"{name} has an if: that is not on the allow-list")
        if "uses" in job:
            problems.append(f"{name} calls a workflow this check cannot see into")
    expected = DISPATCH_IF if kind[0] == "dispatch" else TAG_IF.format(kind[1])
    for name, job in writers.items():
        if condition(job) != expected:
            problems.append(f"write job {name} needs exactly: if: {expected}")
        if kind[0] == "dispatch":
            problems += [f"write job {name} {p}" for p in publishing_problems(job)]
    if kind[0] == "tag":
        problems += guard_problems(workflow, kind[1])
        for name, job in jobs.items():
            if name == GUARD:
                continue
            if GUARD not in needs(job):
                problems.append(f"{name} must need {GUARD}")
            for step in job.get("steps") or []:
                ref = (step.get("with") or {}).get("ref")
                checkout = str(step.get("uses", "")).startswith("actions/checkout@")
                if checkout and ref not in (None, "${{ github.sha }}"):
                    problems.append(f"{name} checks out a commit the guard did not check")
    return problems


def main_lane_problems(text: str, expected: str) -> list[str]:
    """A release from main: the write job names the ref; nothing else writes."""
    workflow = yaml.safe_load(text)
    problems = pin_problems(text, workflow)
    push = (triggers(workflow) or {}).get("push")
    if not isinstance(push, dict) or push.get("branches") != ["main"] or "tags" in push:
        problems.append("must be pushed from main only")
    jobs = (workflow.get("jobs") or {}).items()
    writers = {name: job for name, job in jobs if writes(workflow, job)}
    if not writers:
        problems.append("has no write job left: remove it from MAIN_LANES")
    for name, job in writers.items():
        if condition(job) != expected:
            problems.append(f"write job {name} needs exactly: if: {expected}")
    return problems


def release_files(directory: Path) -> list[Path]:
    """Every workflow that is, or could be, a release lane."""
    return sorted(
        path
        for path in directory.iterdir()
        if path.suffix in {".yml", ".yaml"}
        and path.name not in DEPLOY_LANES | OTHERS
        and (path.name.startswith("release") or publishes(path.read_text("utf-8")))
    )


@functools.lru_cache(maxsize=None)
def publishes(text: str) -> bool:
    workflow = yaml.safe_load(text)
    jobs = (workflow.get("jobs") or {}).values()
    return any(may_publish(workflow, job) for job in jobs)


@functools.lru_cache(maxsize=None)
def file_problems(name: str, text: str) -> tuple[str, ...]:
    if name in MAIN_LANES:
        found = main_lane_problems(text, MAIN_LANES[name])
    elif name.startswith("release"):
        found = workflow_problems(text)
    else:
        found = ["unclassified: it can publish, and no list here says what it is"]
    return tuple(found)


def directory_problems(directory: Path) -> list[str]:
    listed = DEPLOY_LANES | OTHERS | set(MAIN_LANES)
    missing = [
        f"{name}: listed here but does not exist"
        for name in sorted(listed)
        if not (directory / name).is_file()
    ]
    return missing + [
        f"{path.name}: {problem}"
        for path in release_files(directory)
        for problem in file_problems(path.name, path.read_text(encoding="utf-8"))
    ]


class LiveWorkflowTests(unittest.TestCase):
    def test_every_release_workflow_is_guarded(self) -> None:
        self.assertEqual(directory_problems(WORKFLOWS), [])

    def test_the_rule_matched_the_workflows_it_is_for(self) -> None:
        lanes = {
            path.name: lane(yaml.safe_load(path.read_text(encoding="utf-8")))
            for path in release_files(WORKFLOWS)
            if path.name not in MAIN_LANES
        }
        expected = {
            f"release-{name}.yml": ("tag", name)
            for name in (
                "bookmarks-extension",
                "hello-world-extension",
                "twig-vscode",
                "venture",
                "visicalc",
            )
        }
        for name in ("engram", "journal", "task-app"):
            expected[f"release-{name}.yml"] = ("dispatch", "")
        self.assertLessEqual(expected.items(), lanes.items())
        found = {path.name for path in release_files(WORKFLOWS)}
        self.assertEqual(found, set(lanes) | set(MAIN_LANES))


class NegativeControls(unittest.TestCase):
    """Each edit of a copied workflow must produce a complaint."""

    def setUp(self) -> None:
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        for path in sorted(WORKFLOWS.glob("*.yml")):
            shutil.copy(path, self.root / path.name)

    def rejects(self, name: str, old: str, new: str, *, expect: str) -> None:
        path = self.root / name
        original = path.read_text(encoding="utf-8")
        self.assertIn(old, original, f"the fixture edit no longer applies to {name}")
        path.write_text(original.replace(old, new, 1), encoding="utf-8")
        problems = directory_problems(self.root)
        self.assertTrue(any(expect in p for p in problems), (old, new, problems))
        path.write_text(original, encoding="utf-8")

    def test_the_untouched_copies_pass(self) -> None:
        self.assertEqual(directory_problems(self.root), [])

    def test_tag_lane_write_job_guard(self) -> None:
        name = "release-venture.yml"
        good = f"    if: {TAG_IF.format('venture')}\n"
        for bad in (
            "",
            "    if: startsWith(github.ref, 'refs/tags/venture-v')\n",
            good.rstrip() + " || true\n",
            good.replace("venture-v", "other-v"),
        ):
            with self.subTest(bad=bad):
                self.rejects(name, good, bad, expect="needs exactly")

    def test_dispatch_lane_write_job_guard(self) -> None:
        for app in ("engram", "journal", "task-app"):
            with self.subTest(app=app):
                self.rejects(
                    f"release-{app}.yml",
                    f"    if: {DISPATCH_IF}\n",
                    "    if: github.event_name == 'workflow_dispatch'\n",
                    expect="needs exactly",
                )

    def test_dispatch_lane_publishing(self) -> None:
        for app in ("engram", "journal", "task-app"):
            name = f"release-{app}.yml"
            for old, new, expect in (
                ("--verify-tag \\", '--target "$RELEASE_COMMIT" \\', "--target"),
                ('gh api --method POST "repos', 'echo "repos', "does not run"),
                ('!= "$RELEASE_COMMIT" ]]', '!= "$tagged_commit" ]]', "does not run"),
            ):
                with self.subTest(app=app, old=old):
                    self.rejects(name, old, new, expect=expect)

    def test_the_ancestry_guard(self) -> None:
        name = "release-bookmarks-extension.yml"
        for old, new, expect in (
            ("  require-main:\n", "  other:\n", "has no require-main"),
            ("fetch-depth: 0", "fetch-depth: 1", "full history"),
            ("--is-ancestor", "--all", "ancestry check"),
            ("refs/remotes/origin/main; then", "main; then", "ancestry check"),
            ("            exit 1\n", "", "ancestry check"),
            ("      - name: Require the tagged commit to be on main\n",
             "      - run: python3 code/scripts/x.py\n\n"
             "      - name: Require the tagged commit to be on main\n",
             "nothing else"),
            ("        run: |\n          # Fully",
             "        continue-on-error: true\n        run: |\n          # Fully",
             "may only set"),
            ("        run: |\n          # Fully",
             "        if: false\n        run: |\n          # Fully",
             "unexpected if"),
            ("    needs: require-main\n", "", "build must need"),
            ("    needs: [require-main, build]\n", "    needs: build\n", "release must need"),
            ("    needs: require-main\n",
             "    needs: require-main\n    if: always()\n", "status function"),
        ):
            with self.subTest(old=old, new=new):
                self.rejects(name, old, new, expect=expect)

    def test_a_build_job_cannot_outlive_a_failed_guard(self) -> None:
        anchor = "    needs: require-main\n"
        for expression in (
            "${{ success() || true }}",
            "${{ Always() }}",
            "${{ !success() }}",
            "${{ FAILURE() }}",
            "${{ cancelled () }}",
        ):
            for name in ("release-bookmarks-extension.yml",):
                with self.subTest(expression=expression):
                    new = f"{anchor}    if: {expression}\n"
                    for expect in ("status function", "allow-list"):
                        self.rejects(name, anchor, new, expect=expect)

    def test_a_build_job_if_must_be_a_known_form(self) -> None:
        anchor = "    needs: require-main\n"
        for name, old, new in (
            ("release-venture.yml", anchor, anchor + "    if: true\n"),
            ("release-engram.yml", "    if: github.event_name == 'workflow_dispatch'\n",
             "    if: github.event_name != 'push'\n"),
        ):
            with self.subTest(name=name):
                self.rejects(name, old, new, expect="allow-list")

    def test_the_main_lane(self) -> None:
        name = "human-languages-books.yml"
        head = "windows_shard_boundary, publication_preflight]\n    if: >-\n"
        event = "      github.event_name == 'push' &&\n"
        ref = "      github.ref == 'refs/heads/main' &&\n"
        anchor = head + event + ref
        self.rejects(name, anchor, head + event, expect="needs exactly")
        self.rejects(name, "    branches: [main]\n", "    branches: [\"**\"]\n", expect="from main")

    def test_a_publishing_workflow_must_be_classified(self) -> None:
        path = self.root / "nightly.yml"
        head = "name: n\non: workflow_dispatch\njobs:\n  j:\n    runs-on: ubuntu-latest\n"
        for grant in (
            "    permissions:\n      contents: write\n",
            "    permissions:\n      packages: write\n",
            "    permissions:\n      id-token: write\n",
            "    permissions: write-all\n",
            "",
        ):
            with self.subTest(grant=grant):
                path.write_text(head + grant + "    steps: []\n", encoding="utf-8")
                problems = directory_problems(self.root)
                self.assertTrue(any("unclassified" in p for p in problems), problems)
        path.write_text(head + "    permissions:\n      contents: read\n    steps: []\n")
        self.assertEqual(directory_problems(self.root), [])

    def test_a_new_deploy_workflow_is_not_skipped_by_its_name(self) -> None:
        source = self.root / "deploy-root.yml"
        shutil.copy(source, self.root / "deploy-new.yml")
        problems = directory_problems(self.root)
        self.assertTrue(any(p.startswith("deploy-new.yml") for p in problems), problems)

    def test_action_pins(self) -> None:
        name = "release-visicalc.yml"
        pinned = re.search(
            r"actions/checkout@[0-9a-f]{40} # \S+",
            (self.root / name).read_text(encoding="utf-8"),
        )[0]
        self.rejects(name, pinned, "actions/checkout@v7", expect="not pinned")
        self.rejects(name, pinned, pinned.split(" #")[0], expect="no version comment")

    def test_what_cannot_be_classified_is_refused(self) -> None:
        for name, old, new in (
            ("release-venture.yml", '      - "venture-v*"\n',
             '      - "venture-v*"\n      - "*"\n'),
            ("release-venture.yml", "    tags:\n", "    branches: [main]\n    tags:\n"),
            ("release-engram.yml", "  workflow_dispatch:\n", "  schedule:\n"),
        ):
            with self.subTest(name=name, new=new):
                self.rejects(name, old, new, expect="cannot classify")

    def test_a_new_write_job_is_held_to_the_rule(self) -> None:
        extra = (
            "\n  sneaky:\n    needs: require-main\n    runs-on: ubuntu-latest\n"
            "    permissions:\n      packages: write\n    steps:\n      - run: echo\n"
        )
        path = self.root / "release-venture.yml"
        path.write_text(path.read_text(encoding="utf-8") + extra, encoding="utf-8")
        self.assertTrue(any("sneaky" in p for p in directory_problems(self.root)))


if __name__ == "__main__":
    unittest.main()
