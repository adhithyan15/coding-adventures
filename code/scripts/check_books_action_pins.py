#!/usr/bin/env python3
"""Check the Books workflow's reviewed immutable action inventory offline.

This intentionally recognizes the conventional block-YAML form used by this
one workflow. It is not a general YAML parser. Unsupported forms fail closed;
shell/literal blocks are data, and are never counted as action invocations.
Online tag peeling/runtime review happens when deliberately updating the
provenance manifest, not on every CI run.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from collections import Counter
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ACTION = r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+(?:/[A-Za-z0-9_.-]+)*"
SHA = r"[0-9a-f]{40}"
KEY = re.compile(r"^(?:- +)?([A-Za-z_][A-Za-z0-9_-]*):(?:\s+(.*))?$")
USES = re.compile(r"(" + ACTION + r")@(" + SHA + r")\s+#\s*(v[0-9][A-Za-z0-9.-]*)\s*")
SCALAR_HEADER = re.compile(r"[|>](?:[+-][1-9]?|[1-9][+-]?)?\s*(?:#.*)?")


def reviewed_pins(document: dict) -> dict[str, dict]:
    if (
        not isinstance(document, dict)
        or type(document.get("version")) is not int
        or document["version"] != 1
        or not isinstance(document.get("actions"), list)
        or not document["actions"]
    ):
        raise ValueError("nonempty version-1 action inventory required")
    date.fromisoformat(document["verified_on"])
    pins = {}
    for pin in document["actions"]:
        action = pin["action"]
        sha = pin["sha"]
        ref = pin["ref"]
        if (
            not isinstance(action, str)
            or re.fullmatch(ACTION, action) is None
            or action in pins
        ):
            raise ValueError("invalid/duplicate reviewed action path")
        if (
            not isinstance(sha, str)
            or re.fullmatch(SHA, sha) is None
            or re.fullmatch(r"v[0-9][A-Za-z0-9.-]*", ref) is None
        ):
            raise ValueError("reviewed action needs a full commit SHA and version")
        count = pin["occurrences"]
        if type(count) is not int or count <= 0 or pin["runtime"] != "node24":
            raise ValueError("reviewed occurrence/runtime contract is invalid")
        repo = "/".join(action.split("/")[:2])
        subpath = "/".join(action.split("/")[2:])
        expected_action_url = f"https://github.com/{repo}/blob/{sha}/{subpath + '/' if subpath else ''}action.yml"
        if (
            pin["ref_url"] != f"https://api.github.com/repos/{repo}/git/ref/tags/{ref}"
            or pin["action_url"] != expected_action_url
        ):
            raise ValueError("reviewed action provenance does not match its identity")
        if (
            "annotated_tag_sha" in pin
            and re.fullmatch(SHA, pin["annotated_tag_sha"]) is None
        ):
            raise ValueError("invalid annotated tag object SHA")
        pins[action] = pin
    return pins


def check_workflow(text: str, document: dict) -> Counter:
    pins = reviewed_pins(document)
    found: Counter = Counter()
    block_indent: int | None = None
    for line_number, line in enumerate(text.splitlines(), 1):
        stripped = line.lstrip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(line) - len(stripped)
        if block_indent is not None:
            if indent > block_indent:
                continue
            block_indent = None
        label = f"Books workflow line {line_number}"
        if "\t" in line[:indent]:
            raise ValueError(f"{label}: tabs in YAML indentation are unsupported")
        # YAML keys and aliases have many spellings. They are not used by this
        # workflow; rejecting them is safer than silently missing an action.
        if re.match(
            r"""(?:-\s*)?(?:["'][^"']+["']\s*:|\?\s)""", stripped
        ) or stripped.startswith("<<:"):
            raise ValueError(f"{label}: quoted/complex/merge keys are unsupported")
        if re.search(r"(?:^|[\s:\[,])(?:&|\*)[A-Za-z0-9_-]", stripped):
            raise ValueError(f"{label}: YAML aliases/anchors are unsupported")
        if stripped.startswith("{") or re.match(r"-\s*\{", stripped):
            raise ValueError(f"{label}: flow mapping entries are unsupported")
        if re.match(r"(?:-\s*)?!", stripped):
            raise ValueError(f"{label}: tagged mapping keys are unsupported")
        entry = KEY.fullmatch(stripped)
        if entry is None:
            if re.search(r"\buses\s*:", stripped, re.IGNORECASE):
                raise ValueError(f"{label}: unsupported action syntax")
            continue
        key, value = entry[1], entry[2] or ""
        if value.startswith(("{", "!")) or (value.startswith("[") and "{" in value):
            raise ValueError(f"{label}: flow/tagged mappings are unsupported")
        if key.lower() in {"uses", "jobs", "steps"} and key != key.lower():
            raise ValueError(f"{label}: noncanonical action/container key case")
        if key == "uses":
            match = USES.fullmatch(value)
            if match is None:
                raise ValueError(
                    f"{label}: action needs a full SHA and reviewed version comment"
                )
            action, sha, ref = match.groups()
            if action not in pins or (sha, ref) != (
                pins[action]["sha"],
                pins[action]["ref"],
            ):
                raise ValueError(f"{label}: unreviewed action identity {action}")
            found[action] += 1
        elif key in {"jobs", "steps"} and value and not value.startswith("#"):
            raise ValueError(
                f"{label}: jobs/steps require conventional block mappings/lists"
            )
        elif value.startswith(("|", ">")):
            if SCALAR_HEADER.fullmatch(value) is None:
                raise ValueError(f"{label}: unsupported block scalar header")
            # In `- name: |`, the mapping key begins AFTER the dash and its
            # spaces. A sibling `uses` aligns with that key. Measuring from
            # the dash instead would hide the sibling as if it were content.
            # KEY's capture position also handles extra spaces and indentless
            # sequences without assuming the dash is always two columns wide.
            block_indent = indent + entry.start(1)
        elif re.search(r"\buses\s*:", value, re.IGNORECASE):
            raise ValueError(f"{label}: flow/dynamic action syntax is unsupported")
    expected = Counter({action: pin["occurrences"] for action, pin in pins.items()})
    if found != expected:
        raise ValueError(
            f"action inventory mismatch: missing={dict(expected - found)}, extra={dict(found - expected)}"
        )
    return found


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--workflow",
        type=Path,
        default=ROOT / ".github/workflows/human-languages-books.yml",
    )
    parser.add_argument(
        "--pins", type=Path, default=ROOT / "code/scripts/config/books-action-pins.json"
    )
    args = parser.parse_args()
    found = check_workflow(args.workflow.read_text(), json.loads(args.pins.read_text()))
    print(
        f"Books actions: {sum(found.values())} invocations, {len(found)} reviewed immutable identities"
    )


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"Books action identity check failed: {error}", file=sys.stderr)
        sys.exit(1)
