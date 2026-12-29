"""Every release workflow says, in its own text, which ref may publish.

The problem
===========

A trigger is not a guard. ``workflow_dispatch`` runs on whichever branch the
person picks, and a tag can be pushed to a commit that was never merged. A job
holding a write token that relies on the trigger alone will release either one.

Which workflows
===============

Every ``release*.yml``, and every other workflow with a job that may publish.
A job may publish if any of these is true:

* it holds ``contents: write``, ``packages: write`` or ``id-token: write``;
* it has a ``secrets:`` key (it hands secrets to a reusable workflow);
* anything in it, or in the workflow-level ``env`` it inherits, reads a secret
  other than ``secrets.GITHUB_TOKEN``. A registry token or a personal access
  token releases things whatever ``permissions:`` says.

The others in that second group are named one by one below (deploy lanes,
``publish.yml`` and ``retire-language-ladder.yml``); a new one fails until
somebody says which it is. Being named is not a blank cheque: ``RECORDED``
holds what each of them may do today, and any change fails until the record is
changed with it.

``human-languages-books.yml`` is a release lane of a third kind: it releases
on a push to ``main``, its write job must say exactly that and create its tag
atomically like a dispatch lane, and no job in it may call another workflow.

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

Anything this file cannot classify or cannot read (a duplicate key, a merge
key, an unexpected shape) is a problem, not a pass. The negative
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
#: What each skipped file holds today, as ``grants()`` spells it. A change to
#: a workflow's authority has to be made here too, where a reviewer sees it.
_DISPATCHED = {"on: push", "on: workflow_dispatch"}
_WITH_PULL_REQUESTS = _DISPATCHED | {"on: pull_request"}
_PREVIEWED = ("blog", "macsyma", "mosaic-docs", "root", "unix-history", "visicalc")
RECORDED: dict[str, set[str]] = {
    **{name: _DISPATCHED | {"deploy: write contents"} for name in DEPLOY_LANES},
    **{
        f"deploy-{site}.yml": _WITH_PULL_REQUESTS | {"deploy: write contents"}
        for site in _PREVIEWED
    },
    "deploy-products.yml": _WITH_PULL_REQUESTS
    | {"on: schedule", "deploy: write contents"},
    "retire-language-ladder.yml": _DISPATCHED | {"retire: write contents"},
    "publish.yml": {
        "on: release",
        "on: workflow_dispatch",
        "attest: write attestations",
        "attest: write id-token",
        "publish-crates: write id-token",
        "publish-npm: write id-token",
        "publish-python-pure: write id-token",
        "publish-python-native-upload: write id-token",
        "publish-ruby: secret RUBYGEMS_API_KEY",
    },
}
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
#: The one secret every job may read: GitHub scopes it by ``permissions:``.
OWN_TOKEN = re.compile(
    r"\bsecrets\s*(?:\.\s*GITHUB_TOKEN(?![\w-])|\[\s*'GITHUB_TOKEN'\s*\])", re.I
)
#: Any other mention of the ``secrets`` context. No name means the whole
#: context, or a name computed at run time (``toJSON(secrets)``).
SECRET = re.compile(
    r"\bsecrets\b(?:\s*\.\s*([\w-]+)|\s*\[\s*'([^']*)'\s*\])?", re.I
)
#: ``gh release``, with any global flags (``-R o/r``, ``--repo=o/r``) and their
#: values before the subcommand. Only flags, so that prose naming both is not one.
_GH_RELEASE = (
    r"\bgh\s+"
    r"(?:-[^\s;]+(?:\s+(?!release\b)(?:\"[^\"\n]*\"|'[^'\n]*'|[^\s;\"'-][^\s;]*))?\s+)*"
    r"release\b"
)
GH_RELEASE = re.compile(_GH_RELEASE)
GH_CREATE = re.compile(_GH_RELEASE + r"\s+create\b")
GH_OVERWRITE = re.compile(_GH_RELEASE + r"\s+(edit|upload|delete)\b")
#: Ways to carry on after a command failed.
IGNORES_FAILURE = re.compile(
    r"\|\|\s*(?:true\b|:(?![\w-]))|\bset\s+\+(?:[a-z]*e[a-z]*\b|o\s+errexit)"
)


class Unreadable(Exception):
    """A workflow in a shape this check does not understand."""


class StrictLoader(getattr(yaml, "CSafeLoader", yaml.SafeLoader)):
    """``safe_load`` keeps the last of two equal keys without a word."""

    def construct_mapping(self, node, deep=False):
        seen = set()
        for key_node, _ in node.value:
            if key_node.tag == "tag:yaml.org,2002:merge":
                raise Unreadable("a merge key (<<)")
            key = self.construct_object(key_node, deep=True)
            if key in seen:
                raise Unreadable(f"the key {key!r} twice")
            seen.add(key)
        return super().construct_mapping(node, deep)


def check_values(value: object) -> None:
    """Plain data only: a ``!!binary`` or ``!!set`` could hide a string."""
    if isinstance(value, dict):
        for key, item in value.items():
            if not isinstance(key, (str, bool)):
                raise Unreadable(f"a key that is not a string: {key!r}")
            check_values(item)
    elif isinstance(value, list):
        for item in value:
            check_values(item)
    elif not isinstance(value, (str, int, float, type(None))):
        raise Unreadable(f"a {type(value).__name__} value")


def check_permissions(holder: dict) -> None:
    if "permissions" not in holder:
        return
    value = holder["permissions"]
    if value in ("read-all", "write-all"):
        return
    if not isinstance(value, dict) or any(
        level not in ("read", "write", "none") for level in value.values()
    ):
        raise Unreadable(f"permissions: {value!r}")


@functools.lru_cache(maxsize=None)
def load(text: str) -> dict:
    """The workflow, or ``Unreadable``. Nothing is guessed. Do not mutate it."""
    try:
        workflow = yaml.load(text, Loader=StrictLoader)
        check_values(workflow)
    except (yaml.YAMLError, RecursionError, TypeError, ValueError) as error:
        raise Unreadable(str(error)) from error
    if not isinstance(workflow, dict):
        raise Unreadable("the file is not a mapping")
    if any(isinstance(key, bool) and key is not True for key in workflow) or (
        True in workflow and "on" in workflow
    ):
        raise Unreadable("an unexpected top-level key")
    check_permissions(workflow)
    jobs = workflow.get("jobs")
    if not isinstance(jobs, dict) or not jobs:
        raise Unreadable("jobs: is not a non-empty mapping")
    for name, job in jobs.items():
        if not isinstance(name, str) or not isinstance(job, dict):
            raise Unreadable(f"job {name!r} is not a mapping")
        check_permissions(job)
        if ("steps" in job) == ("uses" in job):
            raise Unreadable(f"job {name} needs exactly one of steps: and uses:")
        steps = job.get("steps", [])
        if not isinstance(steps, list) or not all(isinstance(s, dict) for s in steps):
            raise Unreadable(f"job {name}: steps: is not a list of mappings")
        for holder in [job, *steps]:
            for key in ("uses", "run"):
                if not isinstance(holder.get(key, ""), str):
                    raise Unreadable(f"job {name}: {key}: is not a string")
            for key in ("env", "with"):
                if not isinstance(holder.get(key, {}), (dict, str)):
                    raise Unreadable(f"job {name}: {key}: is not a mapping")
    return workflow


def expressions(value: object, key: object = ""):
    """Every piece of text GitHub may evaluate as an expression."""
    if isinstance(value, dict):
        for child_key, child in value.items():
            yield from expressions(child_key)
            yield from expressions(child, child_key)
    elif isinstance(value, list):
        for child in value:
            yield from expressions(child, key)
    elif isinstance(value, str):
        # An ``if:`` needs no ``${{``. Elsewhere, take everything from the
        # first one: finding where it ends would mean parsing its strings.
        if key == "if":
            yield value
        elif "${{" in value:
            yield value[value.index("${{") :]


def secret_names(workflow: dict, job: dict) -> set[str]:
    """Secrets other than ``GITHUB_TOKEN`` that reach this job; ``*`` is any."""
    inherited = {key: value for key, value in workflow.items() if key != "jobs"}
    found = set()
    for text in [*expressions(inherited), *expressions(job)]:
        for match in SECRET.finditer(OWN_TOKEN.sub("", text)):
            found.add((match[1] or match[2] or "*").upper())
    return found


def privileged(workflow: dict, job: dict) -> bool:
    """Holds something a branch must not have: a write scope or a secret."""
    return writes(workflow, job) or "secrets" in job or bool(secret_names(workflow, job))


def commands(script: str) -> str:
    """A step's commands: no comments, continued lines joined."""
    return "\n".join(code_lines(script)).replace("\\\n", " ")


def grants(workflow: dict) -> set[str]:
    """The triggers, and each job's write scopes and secrets, one line each."""
    on = workflow.get("on", workflow.get(True))
    if isinstance(on, str):
        on = [on]
    if not isinstance(on, (dict, list)) or not all(isinstance(e, str) for e in on):
        raise Unreadable("on: is not a trigger, a list or a mapping")
    found = {f"on: {event}" for event in on}
    for name, job in workflow["jobs"].items():
        permissions = job.get("permissions", workflow.get("permissions"))
        if permissions is None:
            found.add(f"{name}: write by default")
        elif permissions == "write-all":
            found.add(f"{name}: write-all")
        elif isinstance(permissions, dict):
            found |= {
                f"{name}: write {scope}"
                for scope, level in permissions.items()
                if level == "write"
            }
        found |= {f"{name}: secret {s}" for s in secret_names(workflow, job)}
        if "secrets" in job:
            found.add(f"{name}: has a secrets: key")
        if "uses" in job:
            found.add(f"{name}: calls {job['uses']}")
        steps = job.get("steps", [])
        if any(GH_RELEASE.search(commands(s.get("run", ""))) for s in steps):
            found.add(f"{name}: runs gh release")
    return found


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
    if "secrets" in job or secret_names(workflow, job):
        return True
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
    """A dispatch or main lane's write job: atomic tag, then create only."""
    script = "\n".join(
        line
        for step in job.get("steps") or []
        for line in code_lines(str(step.get("run", "")))
    )
    problems = []
    for needed in (
        'gh release create "$RELEASE_TAG"',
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
    ):
        if refused in script:
            problems.append(f"must not use {refused}")
    for step in job.get("steps") or []:
        run = commands(step.get("run", ""))
        for verb in GH_OVERWRITE.findall(run):
            problems.append(f"must not use gh release {verb}")
        if "git/refs" in run and IGNORES_FAILURE.search(run):
            problems.append("must not ignore failures in the step that makes the tag")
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
    workflow = load(text)
    problems = pin_problems(text, workflow)
    jobs = workflow.get("jobs") or {}
    writers = {name: job for name, job in jobs.items() if privileged(workflow, job)}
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
    """A release from main: each write job names the ref and tags atomically."""
    workflow = load(text)
    problems = pin_problems(text, workflow)
    push = (triggers(workflow) or {}).get("push")
    if not isinstance(push, dict) or push.get("branches") != ["main"] or "tags" in push:
        problems.append("must be pushed from main only")
    jobs = workflow["jobs"].items()
    problems += [f"job {name} must not call a workflow" for name, job in jobs if "uses" in job]
    writers = {name: job for name, job in jobs if privileged(workflow, job)}
    if not writers:
        problems.append("has no write job left: remove it from MAIN_LANES")
    for name, job in writers.items():
        if condition(job) != expected:
            problems.append(f"write job {name} needs exactly: if: {expected}")
        problems += [f"write job {name} {p}" for p in publishing_problems(job)]
        created = sum(
            len(GH_CREATE.findall(commands(step.get("run", ""))))
            for step in job.get("steps", [])
        )
        if created != 1:
            problems.append(f"write job {name} needs exactly one gh release create")
        if any("${{" in step.get("run", "") for step in job.get("steps", [])):
            problems.append(f"write job {name} must pass expressions in through env:")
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
    try:
        workflow = load(text)
    except Unreadable:
        return True  # so that file_problems reports it
    return any(may_publish(workflow, job) for job in workflow["jobs"].values())


@functools.lru_cache(maxsize=None)
def file_problems(name: str, text: str) -> tuple[str, ...]:
    try:
        load(text)
        if name in MAIN_LANES:
            found = main_lane_problems(text, MAIN_LANES[name])
        elif name.startswith("release"):
            found = workflow_problems(text)
        else:
            found = ["unclassified: it can publish, and no list here says what it is"]
    except Unreadable as error:
        found = [f"cannot read: {error}"]
    return tuple(found)


@functools.lru_cache(maxsize=None)
def record_problems(name: str, text: str) -> tuple[str, ...]:
    """How a skipped file differs from what ``RECORDED`` says it holds."""
    try:
        held = grants(load(text))
    except Unreadable as error:
        return (f"cannot read: {error}",)
    recorded = RECORDED.get(name, set())
    return tuple(
        [f"holds what is not recorded: {g}" for g in sorted(held - recorded)]
        + [f"no longer holds what is recorded: {g}" for g in sorted(recorded - held)]
    )


def directory_problems(directory: Path) -> list[str]:
    listed = DEPLOY_LANES | OTHERS | set(MAIN_LANES)
    missing = [
        f"{name}: listed here but does not exist"
        for name in sorted(listed)
        if not (directory / name).is_file()
    ]
    changed = [
        f"{name}: {problem}"
        for name in sorted(DEPLOY_LANES | OTHERS)
        if (directory / name).is_file()
        for problem in record_problems(name, (directory / name).read_text("utf-8"))
    ]
    return missing + changed + [
        f"{path.name}: {problem}"
        for path in release_files(directory)
        for problem in file_problems(path.name, path.read_text(encoding="utf-8"))
    ]


class LiveWorkflowTests(unittest.TestCase):
    def test_every_release_workflow_is_guarded(self) -> None:
        self.assertEqual(directory_problems(WORKFLOWS), [])

    def test_every_skipped_file_has_a_record(self) -> None:
        self.assertEqual(set(RECORDED), DEPLOY_LANES | OTHERS)

    def test_the_reusable_calls_in_ci_stay_allowed(self) -> None:
        workflow = load((WORKFLOWS / "ci.yml").read_text(encoding="utf-8"))
        calls = [j for j in workflow["jobs"].values() if "uses" in j]
        self.assertEqual(len(calls), 3)
        self.assertFalse(any(may_publish(workflow, job) for job in calls))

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
        try:
            problems = directory_problems(self.root)
        finally:
            path.write_text(original, encoding="utf-8")
        self.assertTrue(any(expect in p for p in problems), (old, new, problems))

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

    #: A read-only workflow; each case below adds one way of using a secret.
    HEAD = (
        "name: n\non: workflow_dispatch\npermissions:\n  contents: read\njobs:\n"
        "  j:\n    runs-on: ubuntu-latest\n"
    )

    def problems_of(self, text: str) -> list[str]:
        (self.root / "nightly.yml").write_text(text, encoding="utf-8")
        return directory_problems(self.root)

    def test_a_secret_makes_a_read_only_workflow_publishing(self) -> None:
        ref = "${{ secrets.NPM_TOKEN }}"
        call = "name: n\non: workflow_dispatch\npermissions: {}\njobs:\n  j:\n"
        cases = {
            "secrets inherit": call + "    uses: o/r/.github/workflows/p.yml@main\n"
            "    secrets: inherit\n",
            "secrets mapping": call + "    uses: ./x.yml\n    secrets:\n      a: b\n",
            "step run": self.HEAD + f"    steps:\n      - run: echo {ref}\n",
            "step env": self.HEAD + "    steps:\n      - run: npm publish\n"
            f"        env:\n          T: {ref}\n",
            "step with": self.HEAD + "    steps:\n      - uses: a/b@v1\n"
            f"        with:\n          token: {ref}\n",
            "job env": self.HEAD + f"    env:\n      T: {ref}\n    steps: []\n",
            "workflow env": f"env:\n  T: {ref}\n" + self.HEAD + "    steps: []\n",
            "bare if": self.HEAD + "    if: secrets.PAT != ''\n    steps: []\n",
        }
        for label, expression in {
            "upper case": "${{ SECRETS.npm_token }}",
            "index": "${{ secrets['NPM_TOKEN'] }}",
            "spaced index": "${{ Secrets [ 'NPM_TOKEN' ] }}",
            "computed index": "${{ secrets[matrix.name] }}",
            "whole context": "${{ toJSON(secrets) }}",
            "look-alike": "${{ secrets.GITHUB_TOKEN_PAT }}",
            "beside the token": "${{ secrets.GITHUB_TOKEN || secrets.PAT }}",
            "braces in a string": "${{ format('}}', secrets.PAT) }}",
        }.items():
            step = f'    steps:\n      - run: |\n          echo "{expression}"\n'
            cases[label] = self.HEAD + step
        for label, text in cases.items():
            with self.subTest(label):
                problems = self.problems_of(text)
                self.assertTrue(any("unclassified" in p for p in problems), problems)

    def test_the_workflow_token_and_the_word_secrets_are_allowed(self) -> None:
        for text in (
            "${{ secrets.GITHUB_TOKEN }}",
            "${{ secrets.github_token }}",
            "${{ secrets['GITHUB_TOKEN'] }}",
            "no secrets here",
        ):
            with self.subTest(text):
                step = f'    steps:\n      - run: |\n          echo "{text}"\n'
                self.assertEqual(self.problems_of(self.HEAD + step), [])

    def test_a_secret_in_a_release_lane_needs_the_write_guard(self) -> None:
        self.rejects(
            "release-venture.yml",
            "    needs: require-main\n",
            "    needs: require-main\n    env:\n      T: ${{ secrets.PAT }}\n",
            expect="needs exactly",
        )

    def test_the_main_lane_calls_no_workflow(self) -> None:
        for extra in ("", "    secrets: inherit\n"):
            with self.subTest(extra=extra):
                self.rejects(
                    "human-languages-books.yml",
                    "\njobs:\n",
                    "\njobs:\n  call:\n    permissions:\n      contents: read\n"
                    f"    uses: o/r/.github/workflows/p.yml@main\n{extra}",
                    expect="must not call",
                )

    def test_the_main_lane_publishing(self) -> None:
        name = "human-languages-books.yml"
        for old, new, expect in (
            ("--verify-tag \\", '--target "$RELEASE_COMMIT" \\', "--target"),
            ("--verify-tag \\", "\\", "--verify-tag"),
            ('gh api --method POST "repos', 'echo "repos', "does not run"),
            ('!= "$RELEASE_COMMIT" ]]', '!= "$tagged_commit" ]]', "does not run"),
            ("git ls-remote --exit-code", "true", "does not run"),
            ('gh release create "$RELEASE_TAG"', "gh release edit x", "gh release edit"),
            ("--latest\n", "--latest\n          gh -R o/r release upload t f\n",
             "gh release upload"),
            ("--latest\n", "--latest\n          gh release create v2\n", "exactly one"),
            ("--latest\n", "--latest\n          gh --repo=o/r release create v2\n",
             "exactly one"),
            ("--latest\n", "--latest\n          gh -R o/r \\\n            release create v2\n",
             "exactly one"),
            ('sha="$RELEASE_COMMIT" >/dev/null', 'sha="$RELEASE_COMMIT" >/dev/null || true',
             "ignore failures"),
            ('sha="$RELEASE_COMMIT" >/dev/null', 'sha="$RELEASE_COMMIT" >/dev/null ||:',
             "ignore failures"),
            ('          gh api --method POST', '          set +e\n          gh api --method POST',
             "ignore failures"),
            ('          gh api --method POST',
             '          set +o errexit\n          gh api --method POST', "ignore failures"),
            ('-f sha="$RELEASE_COMMIT"', '-f sha="${{ github.sha }}"', "through env"),
        ):
            with self.subTest(old=old, new=new):
                self.rejects(name, old, new, expect=expect)

    def test_a_skipped_file_cannot_change_its_authority(self) -> None:
        token = "GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}"
        deploy = "      contents: write\n"
        jobs = "\njobs:\n"
        build = (
            "  build:\n    runs-on: ubuntu-latest\n"
            "    permissions:\n      contents: read\n"
        )
        for name, old, new, expect in (
            ("deploy-root.yml", deploy, deploy + "      packages: write\n",
             "not recorded: deploy: write packages"),
            ("deploy-root.yml", build, build.replace("read", "write"),
             "not recorded: build: write contents"),
            ("deploy-root.yml", token, "T: ${{ secrets.PAT }}",
             "not recorded: build: secret PAT"),
            ("deploy-root.yml", token, "T: ${{ secrets['PAT'] }}", "secret PAT"),
            ("deploy-root.yml", jobs, "\nenv:\n  T: ${{ Secrets.pat }}" + jobs, "secret PAT"),
            ("retire-language-ladder.yml", jobs,
             jobs + "  more:\n    uses: ./x.yml\n    secrets: inherit\n", "secrets: key"),
            ("retire-language-ladder.yml", jobs,
             jobs + "  more:\n    permissions: write-all\n    steps: []\n",
             "more: write-all"),
            ("publish.yml", "secrets.RUBYGEMS_API_KEY", "secrets.OTHER_KEY",
             "no longer holds"),
            ("publish.yml", jobs,
             jobs + "  more:\n    permissions: {}\n    steps:\n"
             "      - run: gh release create v1\n", "runs gh release"),
            *[
                ("publish.yml", jobs,
                 jobs + "  more:\n    permissions: {}\n    steps:\n"
                 f"      - run: {command}\n", "runs gh release")
                for command in (
                    "gh -R o/r release create v1",
                    "gh --repo o/r release upload v1 f",
                    'gh --repo="$R" release delete v1',
                )
            ],
            ("deploy-root.yml", "\non:\n", "\non:\n  pull_request_target:\n",
             "not recorded: on: pull_request_target"),
            ("publish.yml", "\non:\n", "\non:\n  workflow_run:\n",
             "not recorded: on: workflow_run"),
            ("retire-language-ladder.yml", "\non:\n", "\non:\n  pull_request_target:\n",
             "not recorded: on: pull_request_target"),
        ):
            with self.subTest(name=name, new=new):
                self.rejects(name, old, new, expect=expect)

    def test_what_cannot_be_read_is_refused(self) -> None:
        ok = self.HEAD + "    steps: []\n"
        self.assertEqual(self.problems_of(ok), [])
        for label, text in {
            "not yaml": "a: [",
            "a list": "- a\n",
            "empty": "",
            "two documents": ok + "---\n" + ok,
            "duplicate key": ok + "    steps:\n      - run: echo\n",
            "merge key": ok.replace("    steps", "    <<: {env: {}}\n    steps"),
            "binary": ok + "    env:\n      T: !!binary c2VjcmV0cw==\n",
            "recursive": "a: &a [*a]\n" + ok,
            "no jobs": "name: n\n",
            "jobs is a list": "jobs: [a]\n",
            "job is a string": "jobs:\n  j: x\n",
            "steps is a string": self.HEAD + "    steps: x\n",
            "step is a string": self.HEAD + "    steps: [x]\n",
            "neither steps nor uses": self.HEAD,
            "odd permissions": ok + "    permissions: ${{ x }}\n",
            "odd level": ok + "    permissions:\n      contents: admin\n",
            "null permissions": ok + "    permissions:\n",
            "env is a list": ok + "    env: [a]\n",
        }.items():
            with self.subTest(label):
                problems = self.problems_of(text)
                self.assertTrue(
                    any(p.startswith("nightly.yml: cannot read") for p in problems),
                    problems,
                )
        (self.root / "nightly.yml").unlink()
        self.rejects("deploy-root.yml", "\njobs:\n", "\njobs: x\nold:\n", expect="cannot read")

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
