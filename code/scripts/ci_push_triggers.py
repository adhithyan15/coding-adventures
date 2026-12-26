#!/usr/bin/env python3
"""Keep "pushing a branch costs no CI" true (spec CI-S21).

The warehouse pattern backs work up by pushing branches without opening a pull
request. That is free only while no workflow runs on such a push. This check
reads every workflow and fails when one would.

    on: push                                  -> fails (every branch)
    on: {push: {paths: [a]}}                  -> fails (no branch filter)
    on: {push: {branches: [main, "dev/*"]}}   -> fails (matches dev/x)
    on: {push: {branches-ignore: [main]}}     -> fails (everything else)
    on: create                                -> fails (a new branch)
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

The decision is a pure function of the loaded documents. `main` receives the
workflow reader and the printer; only the block at the bottom touches the host
(it reads `.github/workflows/*.yml` and `*.yaml`, and writes stdout). PyYAML is
the one third-party need, as for check_release_workflow_actions.py.
"""

from __future__ import annotations

import sys
from collections.abc import Callable, Mapping
from pathlib import Path

import yaml

ALLOWED_BRANCH = "main"
_MERGE_TAG = "tag:yaml.org,2002:merge"
_VALUE_TAG = "tag:yaml.org,2002:value"
# Limits on one workflow file. Merging aliases of aliases grows exponentially
# with the number of aliases, so both are bounded before anything is built.
MAX_BYTES = 1024 * 1024
MAX_ALIASES = 16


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


def problems(document: object) -> list[str]:
    """Every way one loaded workflow would run on a plain branch push."""
    if not isinstance(document, Mapping):
        return ["not a workflow mapping"]
    if "on" in document and True in document:
        return ["has both an `on` and a `true` key"]
    triggers = document.get("on", document.get(True))
    if isinstance(triggers, (str, list)):
        names = _names(triggers)
        triggers = None if names is None else dict.fromkeys(names)
    if not isinstance(triggers, Mapping) or not triggers:
        return ["no readable `on:` section"]
    if not all(isinstance(name, str) for name in triggers):
        return ["a trigger name is not a string"]
    found = []
    if "create" in triggers:
        found.append("create runs when a branch is first pushed")
    if "push" in triggers:
        reason = _push_problem(triggers["push"])
        if reason:
            found.append(reason)
    return found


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
    for name, text in sorted(workflows.items()):
        if len(text.encode("utf-8")) > MAX_BYTES:
            found.append(f"{name}: larger than {MAX_BYTES} bytes")
            continue
        try:
            # A SafeLoader subclass, so no more powerful than `safe_load`.
            document = yaml.load(text, Loader=_UniqueKeyLoader)
        except Exception as error:  # noqa: BLE001 - any failure refuses, named
            found.append(f"{name}: cannot parse: {type(error).__name__}")
            continue
        found += [f"{name}: {reason}" for reason in inspect(document)]
    return found


def read_workflow_files(directory: Path) -> dict[str, str]:
    """Name to text for each `*.yml` / `*.yaml` directly in `directory`."""
    return {
        path.name: path.read_text(encoding="utf-8")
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
    except (OSError, UnicodeError) as error:
        out(f"ci-push-triggers: cannot read workflows: {type(error).__name__}")
        return 1
    found = check(workflows)
    for line in found:
        out(f"ci-push-triggers: {line}")
    if found:
        out("A branch push must start no CI (code/specs/CI-S21-warehouse-pattern.md).")
        return 1
    out(f"ci-push-triggers: {len(workflows)} workflows, none runs on a branch push")
    return 0


if __name__ == "__main__":
    directory = Path(__file__).resolve().parents[2] / ".github" / "workflows"
    sys.exit(main(read_workflows=lambda: read_workflow_files(directory), out=print))
