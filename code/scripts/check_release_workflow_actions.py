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

Local actions (``./.github/actions/<name>``) are our own code, but they could
call somebody else's. So a publishing workflow may use one only if its
``action.yml`` is a composite action made of ``run:`` steps alone: no ``uses:``
and no ``${{ }}`` inside a script or its ``shell:``. They may be nested
(``./.github/actions/a/b``); every ``action.yml`` below ``.github/actions`` is
read. Symbolic links are refused anywhere under ``.github/actions``: a link
can point at code this check never reads.

Some actions were replaced by first-party code and are *forbidden*: no workflow
(publishing or not) and no local action may use them again.

The list only shrinks in practice: an entry (or a workflow inside an entry)
that is no longer used fails the check, so removing an action removes its
permission to come back.

Release write jobs build nothing
================================

In a release workflow (``release`` in its file name or ``name:``, or a job
that creates, edits or uploads to a release), a job that may write repository
contents holds a token that can replace what users download. The scripts of the
local actions it uses count too, however deeply nested (to a fixed depth), and
a local action that cannot be read is an error. What such a job
may use and run is an allowlist, in ``release_write_jobs.py``; anything it
cannot classify fails. Build in a ``contents: read`` job and hand the files
over as artifacts.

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
import stat
import sys
from collections.abc import Iterator, Mapping
from pathlib import Path

import yaml

# The portfolio runner starts this script with ``python3 -I``, which leaves the
# script's own directory off the import path, so the sibling module below would
# not be found. Add it here, after ``yaml``, so a file in this directory cannot
# stand in for that package. See lessons.d/standalone-isolated-python-entries-
# must-stage-their-trusted-sibling-dependencies.md.
sys.path.insert(0, str(Path(__file__).resolve().parent))

from mosaic_capability_policy import printable
from release_write_jobs import job_problems

ROOT = Path(__file__).resolve().parents[2]
ALLOWLIST = ROOT / "code/scripts/config/release-third-party-actions.json"

FIRST_PARTY_OWNERS = {"actions", "github"}
#: Removed on purpose; never re-listable, and refused in every workflow.
#: softprops is replaced by publish_github_release.py, peaceiris by
#: deploy_gh_pages.py, and the other two by the local
#: ``.github/actions/setup-uv`` and ``.github/actions/setup-chrome``.
FORBIDDEN = {
    "softprops/action-gh-release",
    "peaceiris/actions-gh-pages",
    "astral-sh/setup-uv",
    "browser-actions/setup-chrome",
}
PUBLISH_SCOPES = {"contents", "packages", "id-token", "pages", "attestations"}
PUBLISH_WORDS = ("release", "deploy", "publish")
FULL_SHA = re.compile(r"[0-9a-fA-F]{40}")
DIGEST_IMAGE = re.compile(r"([a-z0-9._/:-]+)@sha256:[0-9a-f]{64}")
EXPRESSION = re.compile(r"\$\{\{(.*?)\}\}", re.DOTALL)
#: ``secrets`` used in an expression, with the name when it is a plain ``.NAME``.
SECRET = re.compile(r"\bsecrets\b(?:\s*\.\s*([A-Za-z0-9_-]+))?", re.IGNORECASE)
LOCAL_WORKFLOW = "./.github/workflows/"
LOCAL_ACTION = "./.github/actions/"
ACTION_FILES = {"action.yml", "action.yaml"}
#: Local actions may call local actions; follow at most this many in a row
#: (GitHub itself stops at ten).
MAX_ACTION_DEPTH = 10
MAKES_RELEASE = re.compile(
    r"\bgh\b[^\n;|&]*?\brelease\s+(?:create|edit|upload|delete|delete-asset)\b"
    r"|\bgh\b[^\n;|&]*?\bapi\b[^\n;|&]*?/releases\b"
    r"|\bgh\b[^\n;|&]*?(?:--repo|-R)[\s=]+\S+\s+release\b"
    r"|publish_github_release"
)


class PolicyError(Exception):
    """A publishing workflow or the allowlist breaks the rule.

    Each argument is one problem. File names, action names and scripts are
    chosen by whoever wrote the pull request, so every problem is printed as
    one escaped line behind ``- ``. A newline in a name therefore cannot start
    a line of its own, where the runner would read ``::...`` as a command.
    """

    def __str__(self) -> str:
        return "\n".join(f"- {printable(str(problem))}" for problem in self.args)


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


def unscannable(
    use: str, local_actions: Mapping[str, dict], chain: tuple[str, ...]
) -> str | None:
    """Why the scripts behind a local ``uses:`` cannot be read, if they cannot."""
    if use in chain:
        return "local actions call each other in a cycle"
    if len(chain) >= MAX_ACTION_DEPTH:
        return f"local actions are nested more than {MAX_ACTION_DEPTH} deep"
    if use not in local_actions:
        return "no action.yml was read for local action"
    document = local_actions[use]
    runs = document.get("runs") if isinstance(document, dict) else None
    if not isinstance(runs, dict) or runs.get("using") != "composite":
        return "cannot scan a local action that is not composite"
    steps = runs.get("steps")
    if not isinstance(steps, list) or not all(isinstance(s, dict) for s in steps):
        return "cannot read the steps of local action"
    return None


def step_scripts(
    steps: list[dict],
    local_actions: Mapping[str, dict],
    problems: list[str],
    chain: tuple[str, ...] = (),
) -> Iterator[str]:
    """The script text ``steps`` run, including inside local composite actions.

    A workflow that runs ``./.github/actions/x`` runs x's ``run:`` steps, and
    those of any local action x uses in turn, so they are read the same way.
    A local action that cannot be read is added to ``problems``, never skipped:
    it might be the one that makes the release.

        workflow step ─uses→ x ─uses→ y ─run→ "gh release create"
    """
    for step in steps:
        for key in ("run", "shell"):  # `shell:` is a command line too
            yield str(step.get(key, "")).replace("\\\n", " ")
        use = str(step.get("uses", ""))
        # `./...` (and `$/...`) name code in this repository.
        if not use.strip().startswith((".", "$")):
            continue
        why = unscannable(use, local_actions, chain)
        if why is not None:
            problems.append(f"{why}: {use!r}")
            continue
        inner = local_actions[use]["runs"]["steps"]
        yield from step_scripts(inner, local_actions, problems, (*chain, use))


def local_action_scan_problems(
    workflows: Mapping[str, dict], local_actions: Mapping[str, dict]
) -> list[str]:
    """Every local action, used by any workflow, that could not be scanned."""
    found: list[str] = []
    for name, workflow in sorted(workflows.items()):
        for job_name, job in (workflow.get("jobs") or {}).items():
            problems: list[str] = []
            # Run the generator to the end; only its problems matter here.
            list(step_scripts(job.get("steps") or [], local_actions, problems))
            found += [f"{name}: job {job_name!r}: {p}" for p in problems]
    return found


def is_release(
    name: str, workflow: dict, local_actions: Mapping[str, dict] | None = None
) -> bool:
    if "release" in f"{name}\n{workflow.get('name', '')}".lower():
        return True
    return any(
        MAKES_RELEASE.search(script)
        for job in (workflow.get("jobs") or {}).values()
        # Unreadable actions are reported by local_action_scan_problems.
        for script in step_scripts(job.get("steps") or [], local_actions or {}, [])
    )


def release_write_jobs(
    workflows: Mapping[str, dict], local_actions: Mapping[str, dict] | None = None
) -> Iterator[tuple[str, str, dict]]:
    """Every job of a release workflow that may write repository contents."""
    for name, workflow in sorted(workflows.items()):
        if not is_release(name, workflow, local_actions):
            continue
        for job_name, job in (workflow.get("jobs") or {}).items():
            if may_write_contents(workflow, job):
                yield name, job_name, job


def release_write_problems(
    workflows: Mapping[str, dict], local_actions: Mapping[str, dict] | None = None
) -> list[str]:
    return local_action_scan_problems(workflows, local_actions or {}) + [
        f"{name}: release write job {job_name!r} {problem}"
        for name, job_name, job in release_write_jobs(workflows, local_actions)
        for problem in job_problems(workflows[name], job)
    ]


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


def forbidden_uses(
    workflows: Mapping[str, dict], local_actions: Mapping[str, dict]
) -> list[str]:
    """Every use of a replaced action, anywhere in CI.

    The allowlist rule looks only at publishing workflows. A removed action must
    not creep back through an ordinary CI job or one of our own local actions.
    """
    everywhere = [(name, uses_of(w)) for name, w in workflows.items()]
    for path, document in local_actions.items():
        steps = (document.get("runs") or {}).get("steps") or []
        everywhere.append((path, (str(s["uses"]) for s in steps if "uses" in s)))
    problems = []
    for name, uses in sorted(everywhere, key=lambda pair: pair[0]):
        for use in uses:
            # `owner/repo/sub/path@ref` still runs `owner/repo`.
            action = "/".join(use.partition("@")[0].lower().split("/")[:2])
            if action in FORBIDDEN:
                problems.append(f"{name}: {action} is forbidden")
    return problems


def local_action_problems(path: str, document: dict) -> list[str]:
    """Why a publishing workflow may not use this local action (empty: it may)."""
    runs = document.get("runs") or {}
    if runs.get("using") != "composite":
        return [f"{path}: a local action must be composite"]
    problems = []
    for step in runs.get("steps") or []:
        if "uses" in step:
            problems.append(f"{path}: a local action must not use {step['uses']!r}")
        # `shell:` is a command line too, so it gets the same rule as `run:`.
        for key in ("run", "shell"):
            if "${{" in str(step.get(key, "")):
                problems.append(
                    f"{path}: pass values to {key}: through env, not ${{{{ }}}}"
                )
    return problems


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


def check(
    workflows: Mapping[str, dict],
    document: object,
    local_actions: Mapping[str, dict] | None = None,
) -> int:
    """Return the number of publishing workflows, or raise with every problem.

    ``local_actions`` maps ``./.github/actions/<name>`` to its parsed
    ``action.yml``; a local action that is not in it cannot be reviewed.
    """
    local_actions = local_actions or {}
    allowed = read_allowlist(document)
    allowed_images = read_allowlist(document, "image")
    used: dict[str, set[str]] = {}
    used_images: dict[str, set[str]] = {}
    problems = forbidden_uses(workflows, local_actions)
    found = publishing_uses(workflows)
    for name, uses in sorted(found.items()):
        for use in uses:
            if local_workflow(use) is not None or use.lower().startswith("docker://"):
                continue  # checked as its own workflow, or as an image below
            if use.startswith(LOCAL_ACTION) and use in local_actions:
                problems += local_action_problems(use, local_actions[use])
                continue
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
    problems += release_write_problems(workflows, local_actions)
    if problems:
        raise PolicyError(*problems)
    return len(found)


def load_workflows(directory: Path) -> dict[str, dict]:
    paths = sorted(
        p for p in directory.iterdir() if p.suffix.lower() in {".yml", ".yaml"}
    )
    if not paths:
        raise PolicyError(f"no workflows found in {directory}")
    return {p.name: yaml.safe_load(p.read_text(encoding="utf-8")) for p in paths}


def action_files(directory: Path) -> list[Path]:
    """Every ``action.yml``/``action.yaml`` under ``directory``, with no links.

    ``Path.rglob`` does not descend into a linked directory, so an action
    behind a link would go unread although ``uses:`` can run it. Rather than
    follow links (which can leave the repository or loop), refuse them all.
    ``lstat`` looks at the link itself, at every level, files and folders.
    """
    found: list[Path] = []
    refused: list[str] = []
    pending = [directory]
    while pending:
        path = pending.pop()
        try:
            mode = path.lstat().st_mode
        except FileNotFoundError:
            if path == directory:
                return []  # a repository with no local actions
            raise
        if stat.S_ISLNK(mode):
            refused.append(f"symbolic links are not allowed: {str(path)!r}")
        elif stat.S_ISDIR(mode):
            pending += path.iterdir()
        elif path.name in ACTION_FILES:  # exact names, as the runner reads them
            found.append(path)
        elif path.name.lower() in ACTION_FILES:
            # A case-insensitive runner (macOS, Windows) would read it.
            refused.append(f"action metadata must be lowercase: {str(path)!r}")
    if refused:
        raise PolicyError(*sorted(refused))
    return sorted(found)  # action.yml sorts last, so it wins, as on the runner


def load_local_actions(directory: Path) -> dict[str, dict]:
    """``./.github/actions/<path>`` -> parsed metadata, for each local action.

    A ``uses:`` may name a directory at any depth, so the key is the action's
    whole path below ``directory``, not just its last folder.
    """
    return {
        LOCAL_ACTION
        + p.parent.relative_to(directory).as_posix(): yaml.safe_load(
            p.read_text(encoding="utf-8")
        )
        for p in action_files(directory)
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--workflows", type=Path, default=ROOT / ".github/workflows")
    parser.add_argument("--actions", type=Path, default=ROOT / ".github/actions")
    parser.add_argument("--allowlist", type=Path, default=ALLOWLIST)
    args = parser.parse_args(argv)
    try:
        count = check(
            load_workflows(args.workflows),
            json.loads(args.allowlist.read_text(encoding="utf-8")),
            load_local_actions(args.actions),
        )
    except (
        PolicyError,
        OSError,
        ValueError,
        AttributeError,
        TypeError,
        KeyError,
        RecursionError,
        yaml.YAMLError,
    ) as error:
        # A PolicyError escapes each problem itself. Anything else (a YAML
        # error quotes the file) is escaped whole, onto one line.
        text = str(error) if isinstance(error, PolicyError) else printable(str(error))
        print(f"Release workflow action policy failed:\n{text}", file=sys.stderr)
        return 1
    print(f"Release workflow actions: {count} publishing workflows reviewed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
