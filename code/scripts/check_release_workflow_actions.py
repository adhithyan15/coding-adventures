#!/usr/bin/env python3
"""Fail when a publishing workflow uses a third-party action nobody reviewed.

The risk
========

An action is a program somebody else wrote, run on our runner. In a workflow
that publishes (releases, Pages, package registries), that program sits next to
write tokens and the files users will download. One compromised upstream
repository would put its code into our app.

The rule
========

In every *publishing* workflow, each ``uses:`` must be one of:

* ``actions/*`` or ``github/*`` (GitHub already runs the runner);
* a workflow of this repository (``./.github/workflows/x.yml``), which is then
  checked too;
* a third-party action named in
  ``code/scripts/config/release-third-party-actions.json`` *for that workflow*,
  with a justification, and pinned to a full commit SHA.

Container images run code just the same, so ``container:``, ``services:`` and
``docker://`` images in a publishing workflow must be pinned by digest
(``@sha256:...``) and listed under ``images`` in the same file.

The list only shrinks in practice: an entry (or a workflow inside an entry)
that is no longer used fails the check, so removing an action removes its
permission to come back.

Release write jobs build nothing
================================

In a release workflow (``release`` in its file name or ``name:``, or a job
that creates, edits or uploads to a release), a job that may write repository
contents holds a token that can replace what users download. Installing
dependencies or building there hands that token to every lifecycle script and
build plugin. So such a job:

* calls no reusable workflow, and uses only ``WRITE_JOB_ACTIONS``;
* checks out only ``code/scripts``, without persisting credentials;
* downloads artifacts into a directory of their own, never over the checkout;
* runs no package manager or build tool, and fetches no other source.

Build in a ``contents: read`` job and hand the files over as artifacts. The
command patterns are a tripwire for review, not a shell parser: a determined
author can get around them.

A workflow counts as publishing when any of these hold (all case-insensitive):

* its file name or ``name:`` contains ``release``, ``deploy`` or ``publish``;
* a permission block in it grants a write scope that can publish;
* some job has no permission block at all (it would get the repository default,
  which may be write);
* it reads a secret other than ``GITHUB_TOKEN`` (a personal access token or a
  registry key can publish whatever ``permissions:`` says).

Dependency: this needs PyYAML. Nothing in the repository installs it; the
``contracts`` CI job runs the portfolio checks with the runner image's system
``python3``, which ships it. Running the check with another interpreter needs
PyYAML installed there.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections.abc import Iterator, Mapping
from pathlib import Path

import yaml

ROOT = Path(__file__).resolve().parents[2]
ALLOWLIST = ROOT / "code/scripts/config/release-third-party-actions.json"

FIRST_PARTY_OWNERS = {"actions", "github"}
#: Removed on purpose (replaced by publish_github_release.py); never re-listable.
FORBIDDEN = {"softprops/action-gh-release"}
PUBLISH_SCOPES = {"contents", "packages", "id-token", "pages", "attestations"}
PUBLISH_WORDS = ("release", "deploy", "publish")
FULL_SHA = re.compile(r"[0-9a-fA-F]{40}")
DIGEST_IMAGE = re.compile(r"([a-z0-9._/:-]+)@sha256:[0-9a-f]{64}")
EXPRESSION = re.compile(r"\$\{\{(.*?)\}\}", re.DOTALL)
#: ``secrets`` used in an expression, with the name when it is a plain ``.NAME``.
SECRET = re.compile(r"\bsecrets\b(?:\s*\.\s*([A-Za-z0-9_-]+))?", re.IGNORECASE)
LOCAL_WORKFLOW = "./.github/workflows/"

#: The only actions a release write job may use. None of them runs repo code.
WRITE_JOB_ACTIONS = {
    "actions/checkout",
    "actions/download-artifact",
    "actions/setup-python",
    # Pushes already-built files; still subject to the third-party list above.
    "peaceiris/actions-gh-pages",
}
#: ``with:`` keys a checkout in a release write job may set.
WRITE_JOB_CHECKOUT = {"ref", "persist-credentials", "sparse-checkout"}
MAKES_RELEASE = re.compile(
    r"\bgh\s+release\s+(?:create|edit|upload)\b|publish_github_release"
)
#: A tool name where the shell expects a command (fails closed on look-alikes).
BUILD_COMMAND = re.compile(
    r"(?:^|[;&|({`]|\b(?:then|do|else|exec|sudo|env|time|xargs)[ \t])[ \t]*"
    r"(?:\w+=[^\s;]*[ \t]+)*(?:[\w./~-]*/)?"
    r"(npm|npx|yarn|pnpm|bun|bunx|corepack|node|deno|tsc|vite|make|cmake|ninja|"
    r"cargo|rustc|gradle|gradlew|mvn|flutter|dart|swift|xcodebuild|dotnet|msbuild|"
    r"pip|pip3|pipx|uv|poetry|bundle|gem|rake|mix|"
    r"go[ \t]+(?:build|run|test|install|generate)|"
    r"python[\d.]*(?:[ \t]+-[A-Za-z]+)*[ \t]+-m[ \t]*(?:pip|build)|"
    r"git[ \t]+(?:clone|fetch|pull|checkout|sparse-checkout|submodule)|"
    r"gh[ \t]+repo[ \t]+clone)"
    r"(?=$|[\s;&|)}`])",
    re.MULTILINE,
)


class PolicyError(Exception):
    """A publishing workflow or the allowlist breaks the rule."""


def grants_publishing(permissions: object) -> bool:
    if isinstance(permissions, str):
        return permissions.lower() == "write-all"
    return isinstance(permissions, dict) and any(
        str(scope).lower() in PUBLISH_SCOPES and str(level).lower() == "write"
        for scope, level in permissions.items()
    )


def reads_other_secret(node: object, *, condition: bool = False) -> bool:
    """Does any expression reach a secret besides the job's own token?

    Looks inside ``${{ }}`` and ``if:`` values (which are expressions without the
    braces). ``secrets: inherit``, ``toJSON(secrets)`` and ``secrets[...]`` hand
    over secrets without naming them, so they count.
    """
    if isinstance(node, dict):
        return any(
            (str(key).lower() == "secrets" and str(value).lower() == "inherit")
            or reads_other_secret(value, condition=str(key).lower() == "if")
            for key, value in node.items()
        )
    if isinstance(node, list):
        return any(reads_other_secret(item) for item in node)
    if not isinstance(node, str):
        return False
    expressions = [node] if condition else EXPRESSION.findall(node)
    return any(
        (match[1] or "").lower() != "github_token"
        for text in expressions
        for match in SECRET.finditer(text)
    )


def is_publishing(name: str, workflow: dict) -> bool:
    titles = f"{name}\n{workflow.get('name', '')}".lower()
    if any(word in titles for word in PUBLISH_WORDS):
        return True
    jobs = (workflow.get("jobs") or {}).values()
    blocks = [workflow.get("permissions")] + [job.get("permissions") for job in jobs]
    if any(grants_publishing(block) for block in blocks):
        return True
    if "permissions" not in workflow and any("permissions" not in job for job in jobs):
        return True
    return reads_other_secret(workflow)


def may_write_contents(workflow: dict, job: dict) -> bool:
    """With no permissions block the repository default applies: assume write."""
    permissions = job.get("permissions", workflow.get("permissions"))
    if permissions is None:
        return True
    if isinstance(permissions, str):
        return permissions.lower() == "write-all"
    return any(
        str(scope).lower() == "contents" and str(level).lower() == "write"
        for scope, level in permissions.items()
    )


def is_release(name: str, workflow: dict) -> bool:
    if "release" in f"{name}\n{workflow.get('name', '')}".lower():
        return True
    return any(
        MAKES_RELEASE.search(str(step.get("run", "")))
        for job in (workflow.get("jobs") or {}).values()
        for step in job.get("steps") or []
    )


def release_write_jobs(
    workflows: Mapping[str, dict],
) -> Iterator[tuple[str, str, dict]]:
    """Every job of a release workflow that may write repository contents."""
    for name, workflow in sorted(workflows.items()):
        if not is_release(name, workflow):
            continue
        for job_name, job in (workflow.get("jobs") or {}).items():
            if may_write_contents(workflow, job):
                yield name, job_name, job


def safe_download_path(path: object) -> bool:
    """A literal relative directory that cannot land on the checked-out code."""
    if not isinstance(path, str) or "$" in path or path.startswith(("/", "~")):
        return False
    parts = [part for part in path.split("/") if part not in ("", ".")]
    return bool(parts) and ".." not in parts and parts[0].lower() != "code"


def step_problems(step: dict) -> Iterator[str]:
    """What one step of a release write job does that it must not."""
    if "uses" not in step:
        script = str(step.get("run", "")).replace("\\\n", " ")
        for match in BUILD_COMMAND.finditer(script):
            yield f"must not run {match[1]!r}"
        return
    action = str(step["uses"]).partition("@")[0].lower()
    options = step.get("with") or {}
    if action not in WRITE_JOB_ACTIONS:
        yield f"must not use {action}"
    elif action == "actions/checkout":
        if options.get("persist-credentials") is not False:
            yield "checkout must set persist-credentials: false"
        if str(options.get("sparse-checkout", "")).split() != ["code/scripts"]:
            yield "checkout must be sparse-checkout: code/scripts only"
        for key in sorted(set(options) - WRITE_JOB_CHECKOUT):
            yield f"checkout must not set {key}"
    elif action == "actions/download-artifact":
        if not safe_download_path(options.get("path")):
            yield "download-artifact needs its own directory as path"


def release_write_problems(workflows: Mapping[str, dict]) -> list[str]:
    problems = []
    for name, job_name, job in release_write_jobs(workflows):
        where = f"{name}: release write job {job_name!r}"
        if "uses" in job:
            problems.append(f"{where} must not call a reusable workflow")
        for step in job.get("steps") or []:
            problems += [f"{where} {problem}" for problem in step_problems(step)]
    return problems


def uses_of(workflow: dict) -> Iterator[str]:
    """Every action or reusable workflow the file invokes."""
    for job in (workflow.get("jobs") or {}).values():
        for holder in [job, *(job.get("steps") or [])]:
            if "uses" in holder:
                yield str(holder["uses"])


def images_of(workflow: dict) -> Iterator[str]:
    """Every job container, service and ``docker://`` step image."""
    for job in (workflow.get("jobs") or {}).values():
        containers = []
        if "container" in job:
            containers.append(job["container"])
        services = job.get("services")
        if isinstance(services, dict):
            containers += services.values()
        elif services is not None:
            containers.append(services)  # an expression: refused below
        for container in containers:
            if isinstance(container, dict):
                container = container.get("image", "")
            yield str(container)
    for use in uses_of(workflow):
        if use.lower().startswith("docker://"):
            yield use[len("docker://") :]


def local_workflow(use: str) -> str | None:
    """The file name when ``use`` calls a workflow of this repository."""
    if use.lower().startswith(LOCAL_WORKFLOW):
        return use[len(LOCAL_WORKFLOW) :]
    return None


def publishing_uses(workflows: Mapping[str, dict]) -> dict[str, list[str]]:
    """``uses:`` values per publishing workflow, following local workflow calls."""
    pending = sorted(n for n, w in workflows.items() if is_publishing(n, w))
    found: dict[str, list[str]] = {}
    while pending:
        name = pending.pop()
        if name in found:
            continue
        if name not in workflows:
            raise PolicyError(f"called workflow does not exist: {name}")
        found[name] = list(uses_of(workflows[name]))
        pending += [c for c in map(local_workflow, found[name]) if c is not None]
    return found


def read_allowlist(document: object, kind: str = "action") -> dict[str, set[str]]:
    """The ``actions`` or ``images`` section as name -> allowed workflows."""
    if not isinstance(document, dict) or document.get("version") != 1:
        raise PolicyError("allowlist must be a version-1 object")
    allowed: dict[str, set[str]] = {}
    for entry in document.get(f"{kind}s", []):
        name = entry.get(kind, "")
        workflows = entry.get("workflows")
        justification = entry.get("justification", "")
        if not name or name != name.lower() or name in allowed:
            raise PolicyError(f"invalid or duplicate allowlist {kind}: {name!r}")
        if name in FORBIDDEN:
            raise PolicyError(f"{name} is forbidden and cannot be allowlisted")
        if not isinstance(justification, str) or not justification.strip():
            raise PolicyError(f"{name}: a justification is required")
        if not isinstance(workflows, list) or not workflows:
            raise PolicyError(f"{name}: list the workflows that may use it")
        allowed[name] = set(workflows)
    return allowed


def stale(allowed: Mapping[str, set[str]], used: Mapping[str, set[str]]) -> list[str]:
    return [
        f"stale allowlist entry: {item} is not used by {name}"
        for item, names in sorted(allowed.items())
        for name in sorted(names - used.get(item, set()))
    ]


def check(workflows: Mapping[str, dict], document: object) -> int:
    """Return the number of publishing workflows, or raise with every problem."""
    allowed = read_allowlist(document)
    allowed_images = read_allowlist(document, "image")
    used: dict[str, set[str]] = {}
    used_images: dict[str, set[str]] = {}
    problems = []
    found = publishing_uses(workflows)
    for name, uses in sorted(found.items()):
        for use in uses:
            if local_workflow(use) is not None or use.lower().startswith("docker://"):
                continue  # checked as its own workflow, or as an image below
            path, _, ref = use.partition("@")
            parts = path.lower().split("/")
            if use.startswith(".") or "${{" in use or len(parts) < 2:
                problems.append(f"{name}: unreviewable action form {use!r}")
                continue
            if parts[0] in FIRST_PARTY_OWNERS:
                continue
            action = "/".join(parts)
            used.setdefault(action, set()).add(name)
            if name not in allowed.get(action, set()):
                problems.append(f"{name}: third-party action not allowed: {action}")
            if FULL_SHA.fullmatch(ref) is None:
                problems.append(f"{name}: {action} must be pinned to a full SHA")
        for image in images_of(workflows[name]):
            match = DIGEST_IMAGE.fullmatch(image.lower())
            if match is None:
                problems.append(f"{name}: image must be pinned by digest: {image!r}")
                continue
            used_images.setdefault(match[1], set()).add(name)
            if name not in allowed_images.get(match[1], set()):
                problems.append(f"{name}: image not allowed: {match[1]}")
    problems += stale(allowed, used) + stale(allowed_images, used_images)
    problems += release_write_problems(workflows)
    if problems:
        raise PolicyError("\n".join(problems))
    return len(found)


def load_workflows(directory: Path) -> dict[str, dict]:
    paths = sorted(
        p for p in directory.iterdir() if p.suffix.lower() in {".yml", ".yaml"}
    )
    if not paths:
        raise PolicyError(f"no workflows found in {directory}")
    return {p.name: yaml.safe_load(p.read_text(encoding="utf-8")) for p in paths}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--workflows", type=Path, default=ROOT / ".github/workflows")
    parser.add_argument("--allowlist", type=Path, default=ALLOWLIST)
    args = parser.parse_args(argv)
    try:
        count = check(
            load_workflows(args.workflows),
            json.loads(args.allowlist.read_text(encoding="utf-8")),
        )
    except (PolicyError, OSError, ValueError, AttributeError, yaml.YAMLError) as error:
        print(f"Release workflow action policy failed:\n{error}", file=sys.stderr)
        return 1
    print(f"Release workflow actions: {count} publishing workflows reviewed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
