r"""The only publishing pipelines a proof may rest on.

The proofs reason about a few facts per step: it builds, it checks, it
uploads, it downloads, it publishes.  Everything else a job does is invisible
to them, and each review of this model found another invisible thing that
changes what gets published: a ``cp`` between download and publish, a write
to ``$GITHUB_ENV``, a second download into the same directory, a re-run check
that lives in a job which "Re-run failed jobs" does not run again.

So the model no longer tries to understand arbitrary jobs.  The two jobs a
publication passes through must be, step for step, one of the sequences the
repository's workflows really use::

    build job     checkout, node, install..., build, check?, upload
                      |  artifact (uploaded once, by name)
                      v
    publish job   checkout code/scripts, re-run check, download, publish
    (generator)   re-run check, download, inline publisher

Every other job may run what the rest of the model understands, provided it
holds no write permission, names no upload the publisher downloads, and takes
its actions from a commit or one of the two accepted tags.  That does **not**
show it cannot affect the publication: ``permissions:`` does not govern the
runner's own artifact and cache tokens, so hostile code in any job of the run
could replace the artifact.  A proof assumes that none does (CI-S25, "What a
proof still assumes").

Anything else is a *problem*, the workflow is UNRESOLVED, and nothing is
proved about it.  Adding a shape is a small change with a test; the test over
the real workflows fails on a shape that none of them uses.
"""

from __future__ import annotations

import re
from collections.abc import Mapping
from typing import TYPE_CHECKING

from .recognise import (
    built_app,
    checked_app,
    inline_publisher,
    installs_only,
    is_rerun_check,
    script_publisher,
)

if TYPE_CHECKING:  # pragma: no cover - types only, no import cycle
    from .model import Job, Workflow

_SHA_CHECKOUT = "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1"
_SHA_DOWNLOAD = "actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333"
_SHA_UPLOAD = "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9"
_SHA_NODE = "actions/setup-node@949feb2413d6458794dcd2491c4babbbce0c15c1"

# The exact `uses:` texts accepted, by the role they play.  The publishing job
# holds the write token, so its actions are pinned to commits.  The build job
# holds no write permission, and some real workflows name a tag there.
BUILD_USES = {
    "checkout": ("actions/checkout@v7", _SHA_CHECKOUT),
    "node": ("actions/setup-node@v7", _SHA_NODE),
    "upload": (_SHA_UPLOAD,),
}
PUBLISH_USES = {"checkout": _SHA_CHECKOUT, "download": _SHA_DOWNLOAD}
NODE_VERSIONS = ("20", "20.20.2", "22.23.5")
VALIDATE_SCRIPT = "python3 code/scripts/validate_reference_fixture_catalog.py"
PUBLISH_SCRIPT = (
    "python3 -I code/scripts/deploy_gh_pages.py"
    ' --publish-dir "$PUBLISH_DIR" --destination-dir "$DESTINATION_DIR"'
)
RERUN_CONDITION = "github.run_attempt != '1'"
SITE = "site"  # the one directory a publisher downloads into and publishes

_NODE_BUILD = ("checkout", "node")
BUILD_SEQUENCES = frozenset(
    (*_NODE_BUILD, *middle, "upload")
    for middle in (
        ("install", "install", "build"),
        ("install", "install", "build", "check"),
        ("install", "install", "install", "build"),
        ("install", "build-with-base"),
        ("validate", "install", "install", "build", "check"),
    )
)
PUBLISH_SEQUENCES = frozenset(
    {
        ("checkout", "rerun-origin", "download", "publish"),
        ("rerun-url", "download", "inline"),
    }
)

_WORKFLOW_KEYS = {"name", "on", "permissions", "concurrency", "jobs"}
_BUILD_JOB_KEYS = {
    "name",
    "needs",
    "runs-on",
    "permissions",
    "steps",
    "timeout-minutes",
}
_PUBLISH_JOB_KEYS = _BUILD_JOB_KEYS | {"if", "concurrency"}
_NAME = re.compile(r"[a-z0-9][a-z0-9-]*")
_COMMIT_PINNED = re.compile(r"[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)+@[0-9a-f]{40}")


def _same(found: object, wanted: Mapping[str, object]) -> bool:
    """Equal keys and equal values *of equal types*: ``1`` is not ``True``."""
    return (
        isinstance(found, Mapping)
        and set(found) == set(wanted)
        and all(
            type(found[key]) is type(value) and found[key] == value
            for key, value in wanted.items()
        )
    )


def _named(value: object) -> bool:
    return isinstance(value, str) and _NAME.fullmatch(value) is not None


def _upload_app(inputs: object) -> str:
    """The app whose ``dist`` this upload takes, if it is exactly that."""
    if not isinstance(inputs, Mapping):
        return ""
    name, path = inputs.get("name"), inputs.get("path")
    match = re.fullmatch(
        r"code/programs/typescript/([a-z0-9][a-z0-9-]*)/dist", str(path)
    )
    wanted = {
        "name": name,
        "path": path,
        "include-hidden-files": True,
        "if-no-files-found": "error",
        "retention-days": 7,
    }
    return match[1] if match and _named(name) and _same(inputs, wanted) else ""


def build_token(step: Mapping) -> tuple[str, str]:
    """What a build-job step is, and which app it names; ``("", "")`` if neither.

    Each branch names the step's keys exactly, so ``shell``, ``if``,
    ``continue-on-error`` and an unexpected ``env`` all make it unknown.
    """
    keys = set(step) - {"name"}
    uses, inputs = step.get("uses"), step.get("with")
    if keys == {"uses", "with"}:
        if uses in BUILD_USES["checkout"]:
            if _same(inputs, {"persist-credentials": False}):
                return "checkout", ""
        elif uses in BUILD_USES["node"]:
            if any(_same(inputs, {"node-version": v}) for v in NODE_VERSIONS):
                return "node", ""
        elif uses in BUILD_USES["upload"] and _upload_app(inputs):
            return "upload", _upload_app(inputs)
        return "", ""
    run = step.get("run")
    if not isinstance(run, str) or not keys <= {"run", "env"}:
        return "", ""
    if "env" in keys:
        app = built_app(run)
        base = {"VITE_BASE": f"/coding-adventures/{app}/"}
        return ("build-with-base", app) if app and step["env"] == base else ("", "")
    if run.removesuffix("\n") == VALIDATE_SCRIPT:
        return "validate", ""
    if built_app(run):
        return "build", built_app(run)
    if checked_app(run):
        return "check", checked_app(run)
    return ("install", "") if installs_only(run) else ("", "")


def publish_token(step: Mapping) -> str:
    """What a publishing-job step is; ``""`` if it is none of the four."""
    keys = set(step) - {"name"}
    uses, inputs = step.get("uses"), step.get("with")
    if keys == {"uses", "with"}:
        checkout = {"persist-credentials": False, "sparse-checkout": "code/scripts"}
        if uses == PUBLISH_USES["checkout"] and _same(inputs, checkout):
            return "checkout"
        if (
            uses == PUBLISH_USES["download"]
            and isinstance(inputs, Mapping)
            and _named(inputs.get("name"))
            and _same(inputs, {"name": inputs["name"], "path": SITE})
        ):
            return "download"
        return ""
    run, env = step.get("run"), step.get("env")
    if not (isinstance(run, str) and isinstance(env, Mapping)):
        return ""
    text = {str(key): str(value) for key, value in env.items()}
    if keys == {"if", "env", "run"}:
        if step["if"] != RERUN_CONDITION or not is_rerun_check(run, text):
            return ""
        return "rerun-url" if "REMOTE_URL" in text else "rerun-origin"
    if keys != {"env", "run"}:
        return ""
    if inline_publisher(run, text):
        return "inline"
    exact = run == PUBLISH_SCRIPT and text.get("PUBLISH_DIR") == SITE
    return "publish" if exact and script_publisher(run, text) else ""


def _publishes(job: Job) -> bool:
    return any(step.publisher for step in job.steps)


def _publisher_problems(raw: Mapping, job: Job, workflow: Workflow) -> list[str]:
    """Why ``job`` is not a canonical publishing job fed by a canonical build."""
    problems = []
    if set(map(str, raw)) - _PUBLISH_JOB_KEYS or raw.get("runs-on") != (
        "ubuntu-latest"
    ):
        problems.append("job keys or runner of a publishing job")
    if raw.get("permissions") != {"contents": "write"}:
        problems.append("a publishing job asks for exactly `contents: write`")
    steps = raw.get("steps") or []
    if tuple(publish_token(step) for step in steps) not in PUBLISH_SEQUENCES:
        return [*problems, "not a canonical publishing sequence"]
    wanted = next(
        step["with"]["name"]
        for step in steps
        if str(step.get("uses")) == PUBLISH_USES["download"]
    )
    producers = [
        other
        for other in workflow.jobs
        for step in other.steps
        if step.kind == "upload" and _artifact(step) == wanted.casefold()
    ]
    if len(producers) != 1 or producers[0].id not in workflow.ancestors(job.id):
        problems.append(f"`{wanted}` is not uploaded by exactly one job it needs")
    return problems


def _build_problems(raw: Mapping) -> list[str]:
    """Why the job that uploads the site is not a canonical build job."""
    problems = []
    if set(map(str, raw)) - _BUILD_JOB_KEYS or raw.get("runs-on") != ("ubuntu-latest"):
        problems.append("job keys or runner of the build job")
    if raw.get("permissions", {"contents": "read"}) != {"contents": "read"}:
        problems.append("the build job's permissions are not `contents: read`")
    tokens = [build_token(step) for step in raw.get("steps") or []]
    if tuple(token for token, _ in tokens) not in BUILD_SEQUENCES:
        return [*problems, "not a canonical build sequence"]
    if len({app for _, app in tokens if app}) != 1:
        problems.append("it builds, checks and uploads different apps")
    return problems


def _artifact(step) -> str:
    """The artifact a step names, as the service compares names."""
    return step.input("name", "artifact").casefold()


def _loose_actions(raw: Mapping) -> list[str]:
    """``uses:`` refs that can be moved and are not one of the two tags."""
    tags = {BUILD_USES["checkout"][0], BUILD_USES["node"][0]}
    return [
        uses
        for uses in (
            str(step["uses"]) for step in raw.get("steps") or [] if "uses" in step
        )
        if uses not in tags and not _COMMIT_PINNED.fullmatch(uses)
    ]


def job_shape_problems(document: Mapping, workflow: Workflow) -> list[str]:
    """Everything that keeps ``workflow`` outside the shapes a proof covers."""
    extra = sorted(set(map(str, document)) - _WORKFLOW_KEYS)
    notes = [f"workflow key `{key}` is outside the proved shapes" for key in extra]
    raw = {str(key): value for key, value in document["jobs"].items()}
    publishers = [job for job in workflow.jobs if _publishes(job)]
    uploaded = set()
    for job in publishers:
        notes += [
            f"{job.id}: {problem}"
            for problem in _publisher_problems(raw[job.id], job, workflow)
        ]
        uploaded |= {_artifact(s) for s in job.steps if s.kind == "download"}
    for job in workflow.jobs:
        if job in publishers:
            continue
        if workflow.holds_any_write(job):
            notes.append(f"{job.id}: a write permission outside a publishing job")
        notes += [
            f"{job.id}: `{uses}` is not pinned to a commit"
            for uses in _loose_actions(raw[job.id])
        ]
        if any(
            step.kind == "upload" and _artifact(step) in uploaded for step in job.steps
        ):
            notes += [f"{job.id}: {p}" for p in _build_problems(raw[job.id])]
    return notes
