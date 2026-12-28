#!/usr/bin/env python3
"""Keep "pushing a branch costs no CI" true (CI-S19, "Why a PR-less branch is free").

The warehouse pattern backs work up by pushing branches without opening a pull
request. That is free only while no workflow runs on such a push. This check
reads every workflow and fails when one would.

    on: push                                  -> fails (every branch)
    on: {push: {paths: [a]}}                  -> fails (no branch filter)
    on: {push: {branches: [main, "dev/*"]}}   -> fails (matches dev/x)
    on: {push: {branches-ignore: [main]}}     -> fails (everything else)
    on: create                                -> fails (a new branch)
    on: delete, check_suite, check_run or status -> fails (branch events)
    on: {workflow_run: {workflows: [X]}}      -> fails when X fails here
    on: {push: {branches: [main]}}            -> passes
    on: {push: {tags: ["v*"]}}                -> passes (tags only)

One YAML trap: a bare `on:` key is YAML 1.1 for the boolean true, so a loaded
workflow usually has the key `True`, not `"on"`. Both are read.

Another trap: PyYAML silently keeps the LAST of two equal keys, so a file
could show this check a harmless trigger while another reader sees the first
one. The loader below refuses a repeated key in any mapping, at any depth.

    on: push
    true: {pull_request: null}     -> refused (`on` and `true` are one key)

Anything the check cannot read is a failure, never a pass. An error in the
check itself is not caught: it ends the run with a traceback and a non-zero
status.

`workflow_run` is followed along the chain: a workflow started by one that
runs on a branch push runs too. It passes when its own branch filter is `main`
only. A name that no file here carries cannot be followed, so it is refused.

This is deliberately stricter than "matches a warehouse name": any branch
filter other than `main` fails, because a warehouse branch may be named freely.

The decision is a pure function of the loaded documents. `main` receives the
workflow reader and the printer; only the block at the bottom touches the host
(it reads `.github/workflows/*.yml` and `*.yaml`, and writes stdout). PyYAML is
the one third-party need, as for check_release_workflow_actions.py.
"""

from __future__ import annotations

import re
import stat
import sys
from collections.abc import Callable, Mapping
from pathlib import Path

import yaml

ALLOWED_BRANCH = "main"
# Triggers that need no pull request and can follow from a branch's life alone.
BRANCH_EVENTS = {
    "create": "runs when a branch is first pushed",
    "delete": "runs when a branch is deleted",
    "check_suite": "runs on a check suite of any commit",
    "check_run": "runs on a check run of any commit",
    "status": "runs on a commit status of any commit",
}
_MERGE_TAG = "tag:yaml.org,2002:merge"
_VALUE_TAG = "tag:yaml.org,2002:value"
# Limits on one workflow file. Merging aliases of aliases grows exponentially
# with the number of aliases, so both are bounded before anything is built.
MAX_BYTES = 1024 * 1024
MAX_ALIASES = 16
# PyYAML also breaks lines at U+0085, U+2028, U+2029 and a bare "\r". Another
# YAML reader may not, and would then see different keys in the same file, so a
# file holding any line terminator but "\n" (or "\r\n") is refused unread.
_ODD_BREAK = re.compile("\r(?!\n)|[\x0b\x0c\x1c\x1d\x1e\x85\u2028\u2029]")


class RefusedFile(OSError):
    """A workflow file that will not be read; the message names it."""


class DuplicateKey(yaml.YAMLError):
    """A mapping spells the same key twice."""


class NonScalarKey(yaml.YAMLError):
    """A list or mapping is used as a key."""


class TooManyAliases(yaml.YAMLError):
    """More than MAX_ALIASES references to anchors."""


class _UniqueKeyLoader(yaml.SafeLoader):
    """`SafeLoader` that refuses duplicate mapping keys.

    Only this subclass is changed; `yaml`'s own classes are left alone. The
    check runs as each mapping is *composed* (read into nodes), not as it is
    constructed, for two reasons:

    * a mapping written inline as a merge source (`<<: {a: 1, a: 2}`) is
      folded into its parent without ever being constructed by itself;
    * the keys are still exactly those written. A key that a `<<` merge
      supplies and the mapping then overrides is legal, not a duplicate.

    Keys are compared by the value they load as, so `on`, `true` and `yes` are
    one key (all the boolean true in YAML 1.1), while `"on"` in quotes is the
    string and is a different one.
    """

    aliases = 0

    def compose_node(self, parent, index):
        if self.check_event(yaml.AliasEvent):
            self.aliases += 1
            if self.aliases > MAX_ALIASES:
                raise TooManyAliases
        return super().compose_node(parent, index)

    def compose_mapping_node(self, anchor):
        node = super().compose_mapping_node(anchor)
        seen = set()
        for key_node, _ in node.value:
            if key_node.tag == _MERGE_TAG:
                # PyYAML merges on the tag alone, whatever the text or kind of
                # node, so every spelling is the one merge key.
                key = (_MERGE_TAG,)
            elif not isinstance(key_node, yaml.ScalarNode):
                # Not only unhashable lists: `!!str {=: push}` is a mapping
                # that loads as the string "push".
                raise NonScalarKey
            elif key_node.tag == _VALUE_TAG:
                key = key_node.value  # `=` is loaded as a plain string
            else:
                key = self.construct_object(key_node)
            if key in seen:
                raise DuplicateKey
            seen.add(key)
        return node


def _names(value: object) -> list[str] | None:
    """A non-empty name, or a non-empty list of names, as a list; else None.

    Nothing is converted with `str()`: a nested structure is refused, not
    rendered (YAML aliases can make a tiny file render enormously).
    """
    items = [value] if isinstance(value, str) else value
    if not isinstance(items, list) or not items:
        return None
    if not all(isinstance(item, str) and item for item in items):
        return None
    return items


def _push_problem(push: object) -> str | None:
    """Why this `push:` value can match a branch other than main, or None."""
    if push is None:
        return "push has no branch filter"
    if not isinstance(push, Mapping):
        return "push is not a mapping"
    if "branches-ignore" in push:
        return "push uses branches-ignore"
    tag_keys = [key for key in ("tags", "tags-ignore") if key in push]
    if any(_names(push[key]) is None for key in tag_keys):
        return "push has a tag filter that is not a non-empty string or list"
    if "branches" not in push:
        # With only a tag filter, GitHub does not run the workflow for branches.
        return None if tag_keys else "push has no branch filter"
    branches = _names(push["branches"])
    if branches is None:
        return "push branches is not a non-empty string or list of strings"
    # A "!pattern" entry only narrows the match, so it is harmless.
    others = [b for b in branches if b != ALLOWED_BRANCH and not b.startswith("!")]
    return f"push matches {', '.join(others)}" if others else None


def _triggers(document: object) -> Mapping | str:
    """The `on:` section as a name-to-settings mapping, or why it is unreadable."""
    if not isinstance(document, Mapping):
        return "not a workflow mapping"
    if "on" in document and True in document:
        return "has both an `on` and a `true` key"
    triggers = document.get("on", document.get(True))
    if isinstance(triggers, (str, list)):
        names = _names(triggers)
        triggers = None if names is None else dict.fromkeys(names)
    if not isinstance(triggers, Mapping) or not triggers:
        return "no readable `on:` section"
    if not all(isinstance(name, str) for name in triggers):
        return "a trigger name is not a string"
    return triggers


def problems(document: object) -> list[str]:
    """Every way one workflow, by itself, would run on a plain branch push.

    `workflow_run` depends on other files, so `chain_problems` judges it.
    """
    triggers = _triggers(document)
    if isinstance(triggers, str):
        return [triggers]
    found = [
        f"{event} {why}" for event, why in BRANCH_EVENTS.items() if event in triggers
    ]
    if "push" in triggers:
        reason = _push_problem(triggers["push"])
        if reason:
            found.append(reason)
    return found


def _main_only(settings: Mapping) -> bool:
    """Whether a `workflow_run` filter lets only runs from `main` through."""
    if "branches-ignore" in settings:
        return False
    branches = _names(settings.get("branches"))
    return branches is not None and all(
        b == ALLOWED_BRANCH or b.startswith("!") for b in branches
    )


def chain_problems(documents: Mapping[str, object], bad: set[str]) -> list[str]:
    """ "file: reason" for each `workflow_run` that a branch push can reach.

    `bad` holds the files already known to run on a branch push (or that could
    not be read). The set grows until nothing changes, so chains of any length
    are followed and cycles end.
    """

    def title(file: str) -> str:
        document = documents.get(file)
        name = document.get("name") if isinstance(document, Mapping) else None
        # GitHub names an unnamed workflow by its path.
        return name if isinstance(name, str) else f".github/workflows/{file}"

    known = {title(file) for file in documents}
    waiting: dict[str, list[str]] = {}
    found: dict[str, str] = {}
    for file, document in documents.items():
        triggers = _triggers(document)
        if isinstance(triggers, str) or "workflow_run" not in triggers:
            continue
        settings = triggers["workflow_run"]
        sources = (
            _names(settings.get("workflows")) if isinstance(settings, Mapping) else None
        )
        if sources is None:
            found[file] = "workflow_run names no workflows"
        elif not _main_only(settings):
            unknown = [s for s in sources if s not in known]
            if unknown:
                found[file] = f"workflow_run follows unknown {', '.join(unknown)}"
            else:
                waiting[file] = sources
    reached = bad | set(found)
    while True:
        titles = {title(file) for file in reached}
        grown = {
            file: [s for s in sources if s in titles]
            for file, sources in waiting.items()
            if file not in found and any(s in titles for s in sources)
        }
        if not grown:
            return [f"{file}: {reason}" for file, reason in sorted(found.items())]
        for file, sources in grown.items():
            found[file] = f"workflow_run follows {', '.join(sources)}"
        reached |= set(grown)


def check(
    workflows: Mapping[str, str],
    *,
    inspect: Callable[[object], list[str]] = problems,
) -> list[str]:
    """`workflows` maps a file name to its text; returns "name: reason" lines.

    Only loading is guarded: whatever a file holds, failing to load it is a
    finding. `inspect` runs outside the guard, so a bug in it is raised.
    """
    if not workflows:
        return ["no workflow files found"]
    found = []
    documents: dict[str, object] = {}
    bad: set[str] = set()
    for name, text in sorted(workflows.items()):
        if len(text.encode("utf-8")) > MAX_BYTES:
            found.append(f"{name}: larger than {MAX_BYTES} bytes")
            bad.add(name)
            continue
        if _ODD_BREAK.search(text):
            found.append(f"{name}: has a line terminator other than \\n")
            bad.add(name)
            continue
        try:
            # A SafeLoader subclass, so no more powerful than `safe_load`.
            document = yaml.load(text, Loader=_UniqueKeyLoader)
        except Exception as error:  # noqa: BLE001 - any failure refuses, named
            found.append(f"{name}: cannot parse: {type(error).__name__}")
            bad.add(name)
            continue
        documents[name] = document
        reasons = inspect(document)
        if reasons:
            bad.add(name)
        found += [f"{name}: {reason}" for reason in reasons]
    return found + chain_problems(documents, bad)


def _read_bounded(path: Path) -> str:
    """One regular file of at most MAX_BYTES, with its line ends untouched.

    A symlink could point anywhere and a FIFO or device could block or never
    end, so both are refused. Reading bytes (not text) matters: text mode would
    turn a bare "\\r" into "\\n" before `check` could see it.
    """
    if not stat.S_ISREG(path.lstat().st_mode):
        raise RefusedFile(f"{path.name} is not a regular file")
    with path.open("rb") as handle:
        data = handle.read(MAX_BYTES + 1)
    if len(data) > MAX_BYTES:
        raise RefusedFile(f"{path.name} is larger than {MAX_BYTES} bytes")
    return data.decode("utf-8")


def read_workflow_files(directory: Path) -> dict[str, str]:
    """Name to text for each `*.yml` / `*.yaml` directly in `directory`."""
    return {
        path.name: _read_bounded(path)
        for path in directory.iterdir()
        if path.suffix in (".yml", ".yaml")
    }


def main(
    *,
    read_workflows: Callable[[], Mapping[str, str]],
    out: Callable[[str], None],
) -> int:
    try:
        workflows = read_workflows()
    except RefusedFile as error:
        out(f"ci-push-triggers: cannot read workflows: {error}")
        return 1
    except (OSError, UnicodeError) as error:
        out(f"ci-push-triggers: cannot read workflows: {type(error).__name__}")
        return 1
    found = check(workflows)
    for line in found:
        out(f"ci-push-triggers: {line}")
    if found:
        out('A branch push must start no CI (CI-S19, "Why a PR-less branch is free").')
        return 1
    out(f"ci-push-triggers: {len(workflows)} workflows, none runs on a branch push")
    return 0


if __name__ == "__main__":
    directory = Path(__file__).resolve().parents[2] / ".github" / "workflows"
    sys.exit(main(read_workflows=lambda: read_workflow_files(directory), out=print))
