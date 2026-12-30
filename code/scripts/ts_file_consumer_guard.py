#!/usr/bin/env python3
"""Ratchet TypeScript file-dependency install order and source entry metadata.

The comparison base comes from the CI metadata selector, not a candidate
allowlist.  Every input is read from an exact Git tree, so ignored ``dist/``
output in a runner cannot make the check pass.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import posixpath
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PREFIXES = ("code/packages/typescript/", "code/programs/typescript/")
ANCHOR = "code/packages/typescript/directed-graph"
NAMES = {"package.json", "BUILD", "BUILD_windows", "tsconfig.json"}
SHA = re.compile(r"[0-9a-f]{40}")
CD = re.compile(r"^cd(?:\s+/d)?\s+([^\s;&()]+)\s*&&\s*(.+)$", re.I)
NPM = re.compile(r"^(?:call\s+)?npm(?:\.cmd)?\s+(ci|run\s+build)\b(.*)$", re.I)
PREFIX = re.compile(r"(?:^|\s)--prefix(?:=|\s+)([^\s]+)")
LOAD = re.compile(r"^(?:call\s+)?(?:node|npx|tsx|tsc|vitest|npm\s+run)\b", re.I)
SAFE_SETUP = re.compile(
    r"^(?:set\s+-[A-Za-z]+|(?:export\s+)?[A-Za-z_][A-Za-z0-9_]*=[^$`;&|()]*)$"
)


class GuardError(Exception):
    """Invalid or unavailable metadata cannot establish the ratchet."""


@dataclass(frozen=True)
class Blob:
    oid: str
    data: bytes


@dataclass(frozen=True)
class Event:
    kind: str
    target: str
    line: int


def git(root: Path, *args: str, input_data: bytes | None = None) -> bytes:
    p = subprocess.run(
        ["git", *args], cwd=root, input=input_data, capture_output=True, check=False
    )
    if p.returncode:
        raise GuardError(
            f"git {' '.join(args[:2])} failed: {p.stderr.decode(errors='replace').strip()}"
        )
    return p.stdout


def tracked_blobs(root: Path, rev: str) -> dict[str, Blob]:
    """Read only metadata blobs from a committed tree using one batch call."""
    rows = git(root, "ls-tree", "-r", "-z", rev, "--", *[p[:-1] for p in PREFIXES])
    paths: dict[str, str] = {}
    for row in rows.split(b"\0"):
        if not row:
            continue
        header, raw_path = row.split(b"\t", 1)
        mode, kind, raw_oid = header.decode("ascii").split()
        path = raw_path.decode("utf-8")
        if posixpath.basename(path) not in NAMES:
            continue
        if mode not in ("100644", "100755") or kind != "blob":
            raise GuardError(f"non-regular metadata input: {path}")
        paths[path] = raw_oid
    oids = list(dict.fromkeys(paths.values()))
    if not oids:
        raise GuardError("no TypeScript package metadata found")
    raw = git(root, "cat-file", "--batch", input_data=("\n".join(oids) + "\n").encode())
    offset = 0
    by_oid: dict[str, bytes] = {}
    for oid in oids:
        end = raw.find(b"\n", offset)
        if end < 0:
            raise GuardError("truncated git cat-file header")
        found, kind, size_text = raw[offset:end].decode("ascii").split()
        if found != oid or kind != "blob":
            raise GuardError("unexpected git cat-file object")
        size = int(size_text)
        start = end + 1
        by_oid[oid] = raw[start : start + size]
        offset = start + size + 1
        if raw[offset - 1 : offset] != b"\n":
            raise GuardError("truncated git cat-file blob")
    return {path: Blob(oid, by_oid[oid]) for path, oid in paths.items()}


def decode_json(blob: Blob, path: str) -> dict:
    try:
        value = json.loads(blob.data)
    except (ValueError, UnicodeDecodeError) as error:
        raise GuardError(f"invalid JSON: {path}: {error}") from error
    if not isinstance(value, dict):
        raise GuardError(f"JSON root must be an object: {path}")
    return value


def resolve(directory: str, target: str) -> str:
    target = target.strip("\"'").replace("\\", "/")
    if target.startswith(("/", "~")) or ":" in target:
        raise GuardError(f"non-relative local path: {target}")
    result = posixpath.normpath(posixpath.join(directory, target))
    if result == ".." or result.startswith("../"):
        raise GuardError(f"local path escapes repository: {target}")
    return result


def packages(blobs: dict[str, Blob]) -> tuple[dict[str, dict], dict[str, set[str]]]:
    data: dict[str, dict] = {}
    for path, blob in blobs.items():
        if path.endswith("/package.json"):
            data[posixpath.dirname(path)] = decode_json(blob, path)
    edges: dict[str, set[str]] = {directory: set() for directory in data}
    for directory, package in data.items():
        for section in ("dependencies", "devDependencies"):
            deps = package.get(section, {}) or {}
            if not isinstance(deps, dict):
                raise GuardError(
                    f"{directory}/package.json: {section} must be an object"
                )
            for spec in deps.values():
                if isinstance(spec, str) and spec.startswith("file:"):
                    target = resolve(directory, spec[5:])
                    if target not in data:
                        raise GuardError(
                            f"{directory}: file: target lacks tracked package.json: {target}"
                        )
                    edges[directory].add(target)
    return data, edges


def closure(directory: str, edges: dict[str, set[str]]) -> set[str]:
    found: set[str] = set()
    visiting: set[str] = set()

    def visit(node: str) -> None:
        if node in visiting:
            raise GuardError(f"file: dependency cycle through {node}")
        visiting.add(node)
        for child in sorted(edges[node]):
            if child not in found:
                visit(child)
                found.add(child)
        visiting.remove(node)

    visit(directory)
    return found


def shell_events(path: str, blob: Blob) -> tuple[list[Event], list[str]]:
    """Recognize simple repository BUILD commands; unknown relevant lines ratchet."""
    directory = posixpath.dirname(path)
    events: list[Event] = []
    unsupported: list[str] = []
    try:
        lines = blob.data.decode("utf-8").splitlines()
    except UnicodeDecodeError as error:
        raise GuardError(f"invalid UTF-8 BUILD: {path}") from error
    for line_number, raw in enumerate(lines, 1):
        line = raw.strip()
        if not line or line.startswith("#") or line.startswith("echo "):
            continue
        command = line
        cwd = directory
        if command.startswith("(") and command.endswith(")"):
            command = command[1:-1].strip()
        cd = CD.fullmatch(command)
        if cd:
            cwd = resolve(directory, cd[1])
            command = cd[2].strip()
        match = NPM.fullmatch(command)
        if match:
            args = match[2]
            # A second command or shell expansion can change the event order.
            if any(token in args for token in ("&&", "||", ";", "$", "`", "|")):
                unsupported.append(raw)
                continue
            prefix = PREFIX.search(args)
            target = resolve(cwd, prefix[1]) if prefix else cwd
            events.append(
                Event(
                    "install" if match[1].lower() == "ci" else "build",
                    target,
                    line_number,
                )
            )
        elif (
            "npm ci" in command or "npm.cmd ci" in command or "npm run build" in command
        ):
            unsupported.append(raw)
        elif LOAD.match(command):
            events.append(Event("load", cwd, line_number))
        elif not SAFE_SETUP.fullmatch(command):
            unsupported.append(raw)
    return events, unsupported


def esm_entry(package: dict) -> str | None:
    exports = package.get("exports")
    if exports is None:
        return package.get("main") if isinstance(package.get("main"), str) else None
    root = exports.get(".") if isinstance(exports, dict) and "." in exports else exports
    if isinstance(root, str):
        return root

    def select(value: object) -> str | None:
        if isinstance(value, str):
            return value
        if isinstance(value, dict):
            # Node considers applicable conditions in object insertion order.
            for condition, target in value.items():
                if condition in ("node", "import", "default"):
                    selected = select(target)
                    if selected is not None:
                        return selected
        return None

    if isinstance(root, dict):
        return select(root)
    return None


def output_entry(
    directory: str, package: dict, blobs: dict[str, Blob]
) -> tuple[bool, bool]:
    """Return (build-output entry, unmodeled inherited output config)."""
    entry = esm_entry(package)
    if entry is None:
        return False, False
    value = posixpath.normpath(entry.removeprefix("./"))
    if value == "dist" or value.startswith("dist/"):
        return True, False
    config_path = directory + "/tsconfig.json"
    config_blob = blobs.get(config_path)
    if config_blob is None:
        return False, False
    try:
        config = decode_json(config_blob, config_path)
    except GuardError:
        return False, True
    options = config.get("compilerOptions") or {}
    if not isinstance(options, dict):
        return False, True
    out_dir = options.get("outDir")
    if isinstance(out_dir, str):
        output = posixpath.normpath(out_dir.removeprefix("./"))
        return value == output or value.startswith(output + "/"), False
    # An inherited outDir alone is not evidence that this source entry is
    # generated output.  Stage 1 covers dist/ and literal local outDir only.
    return False, False


def violations(blobs: dict[str, Blob]) -> set[str]:
    data, edges = packages(blobs)
    if ANCHOR not in data:
        raise GuardError(f"missing anchor package: {ANCHOR}")
    result: set[str] = set()
    for directory in sorted(data):
        reached = closure(directory, edges)
        if directory != ANCHOR and ANCHOR not in reached:
            continue
        for front, name in (("linux", "BUILD"), ("windows", "BUILD_windows")):
            path = directory + "/" + name
            if path not in blobs and front == "windows":
                path = directory + "/BUILD"
            if path not in blobs:
                result.add(f"{front}|{directory}|missing-front")
                continue
            build_blob = blobs[path]
            events, unknown = shell_events(path, build_blob)
            first: dict[tuple[str, str], int] = {}
            for index, event in enumerate(events):
                first.setdefault((event.kind, event.target), index)
            boundary = first.get(("install", directory), len(events))
            for index, event in enumerate(events):
                if (
                    event.kind == "load"
                    or (event.kind == "build" and event.target == directory)
                ) and index < boundary:
                    boundary = index
            for dep in sorted(reached):
                install = first.get(("install", dep))
                relevant = f"{front}|{directory}|{dep}"
                if install is None:
                    result.add(relevant + "|missing-install")
                elif install >= boundary:
                    result.add(relevant + "|late-install")
            for parent in sorted(reached | {directory}):
                for dep in sorted(edges[parent]):
                    child_at = first.get(("install", dep))
                    parent_at = first.get(("install", parent), boundary)
                    if (
                        child_at is not None
                        and parent_at is not None
                        and child_at >= parent_at
                    ):
                        result.add(f"{front}|{directory}|{dep}|{parent}|wrong-order")
            # Stage 1 guards the source-entry incident's provider.  Other
            # provider entries remain issue #24083's wider generalization.
            for provider in (ANCHOR,) if ANCHOR in reached else ():
                output, unknown_output = output_entry(provider, data[provider], blobs)
                provider_blob = blobs[provider + "/package.json"]
                if unknown_output:
                    result.add(
                        f"{front}|{directory}|{provider}|{provider_blob.oid}|unmodeled-output"
                    )
                if output:
                    built = first.get(("build", provider))
                    if built is None or built >= boundary:
                        entry = esm_entry(data[provider]) or "<none>"
                        result.add(
                            f"{front}|{directory}|{provider}|{entry}|dist-unbuilt"
                        )
                    for parent in sorted(reached | {directory}):
                        if provider not in edges[parent]:
                            continue
                        parent_install = first.get(("install", parent), boundary)
                        if built is None or built >= parent_install:
                            entry = esm_entry(data[provider]) or "<none>"
                            result.add(
                                f"{front}|{directory}|{provider}|{parent}|{entry}|dist-unbuilt-before-dependent"
                            )
            for line in unknown:
                digest = hashlib.sha256(line.encode()).hexdigest()
                result.add(f"{front}|{directory}|unsupported|{digest}")
    return result


def check(
    root: Path, base: str, head: str = "HEAD"
) -> tuple[set[str], set[str], set[str]]:
    base_sha = git(root, "rev-parse", "--verify", base + "^{commit}").decode().strip()
    head_sha = git(root, "rev-parse", "--verify", head + "^{commit}").decode().strip()
    if not SHA.fullmatch(base_sha) or not SHA.fullmatch(head_sha):
        raise GuardError("base/head must resolve to full commit SHAs")
    git(root, "merge-base", "--is-ancestor", base_sha, head_sha)
    before = violations(tracked_blobs(root, base_sha))
    after = violations(tracked_blobs(root, head_sha))
    return before, after, after - before


def hosted_base(
    root: Path, head: str, explicit: str | None, environ: dict[str, str]
) -> str:
    if explicit:
        if environ.get("GITHUB_ACTIONS") == "true":
            raise GuardError("hosted check cannot choose an explicit base")
        return explicit
    event_name = environ.get("GITHUB_EVENT_NAME")
    event_path = environ.get("GITHUB_EVENT_PATH")
    if not event_name or not event_path:
        raise GuardError(
            "missing trusted GitHub event base; use --base for a local check"
        )
    try:
        event = json.loads(Path(event_path).read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise GuardError(f"unreadable GitHub event: {error}") from error
    if not isinstance(event, dict):
        raise GuardError("GitHub event must be an object")
    if event_name == "pull_request":
        base = (event.get("pull_request") or {}).get("base", {}).get("sha")
        parent = git(root, "rev-parse", "--verify", head + "^1").decode().strip()
        if base != parent:
            raise GuardError("PR base is not the checkout merge commit's first parent")
    elif event_name == "push":
        if environ.get("GITHUB_REF") != "refs/heads/main":
            raise GuardError("push ratchet runs only on main")
        base = event.get("before")
    elif event_name in ("schedule", "workflow_dispatch"):
        if environ.get("GITHUB_REF") != "refs/heads/main":
            raise GuardError("scheduled/manual ratchet runs only on main")
        base = git(root, "rev-parse", "--verify", head + "^1").decode().strip()
    else:
        raise GuardError(f"unsupported GitHub event: {event_name}")
    if not isinstance(base, str) or not SHA.fullmatch(base) or base == "0" * 40:
        raise GuardError("GitHub event base is not a full nonzero SHA")
    return base


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--root", type=Path, default=ROOT)
    parser.add_argument("--base")
    parser.add_argument("--head", default="HEAD")
    args = parser.parse_args(argv)
    try:
        base = hosted_base(args.root, args.head, args.base, dict(os.environ))
        before, after, new = check(args.root, base, args.head)
    except GuardError as error:
        print(f"TypeScript consumer guard: {error}", file=sys.stderr)
        return 1
    if new:
        print(
            f"TypeScript consumer guard: {len(new)} new violation(s)", file=sys.stderr
        )
        for item in sorted(new):
            print("  " + item, file=sys.stderr)
        return 1
    print(
        f"TypeScript consumer guard passed (baseline {len(before)}, candidate {len(after)}, new 0)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
