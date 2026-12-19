#!/usr/bin/env python3
"""Ratchet: manifests may only stop declaring legacy JavaScript test tooling.

Why this exists
---------------
The npm allowlist (``third_party_dependency_policy.py``) is keyed by
dependency *name*.  While any package still uses ``vitest`` the name has to
stay allowlisted, so a brand-new package can adopt it without any gate
noticing.  This script counts *users* instead of names: every manifest that is
still allowed to declare legacy test tooling has its own small file in
``code/specs/data/vitest-legacy/``.

    manifest declares a legacy name, no shard      -> fail (do not add one)
    shard exists, manifest no longer declares it   -> fail (delete the shard)
    shard content differs from the manifest        -> fail (rewrite or delete)
    shard absent from --base-ref but present now   -> fail (the set only shrinks)

One file per manifest means concurrent migration PRs delete disjoint files
and never conflict on a shared list.  To migrate a package: move it to
``@coding-adventures/test-bootstrap`` (spec TF01a), remove the legacy names
from its package.json, and ``git rm`` its shard.  See spec B06b.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from collections.abc import Iterable
from pathlib import Path, PurePosixPath

sys.path.insert(0, str(Path(__file__).resolve().parent))

import third_party_dependency_policy as policy

SHARD_DIRECTORY = PurePosixPath("code/specs/data/vitest-legacy")
README_NAME = "README.md"
LEGACY_EXACT = frozenset(
    {"vitest", "jsdom", "happy-dom", "jest", "ts-jest", "@types/jest"}
)
LEGACY_PREFIXES = ("@vitest/", "@testing-library/")
MANIFEST_NAME = "package.json"


class LegacyPolicyError(policy.PolicyError):
    """Raised when the legacy inventory itself is malformed."""


def is_legacy_name(name: str) -> bool:
    """True for a dependency name belonging to the retired test tooling."""

    return name in LEGACY_EXACT or name.startswith(LEGACY_PREFIXES)


def shard_name(manifest: str) -> str:
    """Derive a shard file name from a manifest path.

    ``code/packages/typescript/cache/package.json`` becomes
    ``code__packages__typescript__cache.json``.
    """

    path = PurePosixPath(manifest)
    if path.name != MANIFEST_NAME or path.is_absolute() or ".." in path.parts:
        raise LegacyPolicyError(f"{manifest!r} is not a repository package.json path")
    return "__".join(path.parent.parts) + ".json"


def render_shard(manifest: str, names: Iterable[str]) -> str:
    """Canonical shard text; the gate compares it byte for byte."""

    document = {"manifest": manifest, "legacy_names": sorted(set(names))}
    return json.dumps(document, indent=2) + "\n"


def legacy_inventory(root: Path) -> dict[str, list[str]]:
    """Map each manifest path to the legacy names it declares.

    Reuses the allowlist gate's npm inventory, so aliases (``npm:vitest@1``)
    resolve to their real name and verified local ``file:`` edges are ignored
    exactly as that gate treats them.
    """

    by_name = policy.build_npm_inventory(root, policy.git_npm_manifests(root))
    result: dict[str, list[str]] = {}
    for name, manifests in by_name.items():
        if is_legacy_name(name):
            for manifest in manifests:
                result.setdefault(manifest, []).append(name)
    return {manifest: sorted(names) for manifest, names in sorted(result.items())}


def git_shards(root: Path) -> list[Path]:
    """Every tracked path under the shard directory."""

    result = subprocess.run(
        ["git", "ls-files", "-z", "--", SHARD_DIRECTORY.as_posix()],
        cwd=root,
        check=True,
        capture_output=True,
    )
    return sorted(
        root / raw.decode("utf-8", errors="surrogateescape")
        for raw in result.stdout.split(b"\0")
        if raw
    )


def untracked_entries(root: Path) -> list[str]:
    """Files on disk under the shard directory that git does not track."""

    directory = root / SHARD_DIRECTORY
    if not directory.is_dir():
        return []
    tracked = {path.relative_to(root).as_posix() for path in git_shards(root)}
    found = []
    for current, _, files in os.walk(directory):
        for file_name in files:
            relative = (Path(current) / file_name).relative_to(root).as_posix()
            if relative not in tracked:
                found.append(relative)
    return sorted(found)


def load_shards(root: Path) -> tuple[dict[str, tuple[list[str], str]], list[str]]:
    """Validate shard files; return {manifest: (names, text)} and problems."""

    problems: list[str] = []
    shards: dict[str, tuple[list[str], str]] = {}
    paths = git_shards(root)
    readable: list[Path] = []
    for path in paths:
        relative = path.relative_to(root).as_posix()
        if path.parent != root / SHARD_DIRECTORY:
            problems.append(
                f"{relative}: shards must sit directly in {SHARD_DIRECTORY}"
            )
        elif path.name == README_NAME:
            continue
        elif path.suffix != ".json":
            problems.append(f"{relative}: only *.json shards and {README_NAME} allowed")
        elif not policy.is_regular_repository_path(path, root):
            problems.append(f"{relative}: must be a regular file inside the repository")
        else:
            readable.append(path)
    texts = policy.tracked_text_documents(readable, root)
    for path in readable:
        relative = path.relative_to(root).as_posix()
        text = texts[path]
        try:
            document = policy.parse_json_manifest_text(text, path)
        except policy.PolicyError as error:
            problems.append(f"{relative}: {error}")
            continue
        manifest = document.get("manifest")
        names = document.get("legacy_names")
        if (
            set(document) != {"manifest", "legacy_names"}
            or not isinstance(manifest, str)
            or not isinstance(names, list)
            or not names
            or not all(isinstance(name, str) and is_legacy_name(name) for name in names)
            or names != sorted(set(names))
        ):
            problems.append(
                f"{relative}: must hold exactly a manifest string and a sorted, "
                "unique, non-empty list of legacy dependency names"
            )
            continue
        try:
            expected_name = shard_name(manifest)
        except LegacyPolicyError as error:
            problems.append(f"{relative}: {error}")
            continue
        if path.name != expected_name:
            problems.append(f"{relative}: file name must be {expected_name}")
            continue
        if manifest in shards:
            problems.append(f"{relative}: duplicates another shard for {manifest}")
            continue
        shards[manifest] = (names, text)
    return shards, problems


def base_shard_names(root: Path, ref: str) -> dict[str, set[str]] | None:
    """Legacy names per manifest at a trusted ref; None if it predates the gate."""

    if subprocess.run(
        ["git", "rev-parse", "--verify", ref],
        cwd=root,
        check=False,
        capture_output=True,
    ).returncode:
        raise policy.PolicyError(f"cannot resolve legacy-policy base ref {ref!r}")
    listing = subprocess.run(
        ["git", "ls-tree", "-r", "--name-only", ref, "--", SHARD_DIRECTORY.as_posix()],
        cwd=root,
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split()
    json_files = [name for name in listing if name.endswith(".json")]
    if not json_files:
        return None
    result: dict[str, set[str]] = {}
    for name in json_files:
        text = subprocess.run(
            ["git", "show", f"{ref}:{name}"],
            cwd=root,
            check=True,
            capture_output=True,
            text=True,
        ).stdout
        document = policy.parse_json_manifest_text(text, Path(name))
        result[str(document.get("manifest"))] = set(document.get("legacy_names", []))
    return result


FIX_HINT = (
    "To fix: migrate the package to @coding-adventures/test-bootstrap (spec "
    "TF01a, example commit be5e369bdb7bd), drop the legacy names from its "
    "package.json, and `git rm` its shard under "
    f"{SHARD_DIRECTORY}/. Never add a shard for a manifest the base branch "
    "does not already have one for. See code/specs/B06b-vitest-exit-and-host-ports.md."
)


def check(
    root: Path,
    base_ref: str | None = None,
    inventory: dict[str, list[str]] | dict[str, set[str]] | None = None,
) -> list[str]:
    """Return every violation; an empty list means the ratchet holds.

    ``inventory`` is the legacy-name inventory to check against; tests
    inject a fake here instead of patching ``legacy_inventory`` (CI-S16
    R2). The CLI never passes it, so command-line behavior is unchanged.
    """

    if inventory is None:
        inventory = legacy_inventory(root)
    shards, problems = load_shards(root)
    for relative in untracked_entries(root):
        problems.append(f"{relative}: untracked file in the legacy inventory")
    for manifest, names in inventory.items():
        if manifest not in shards:
            problems.append(
                f"{manifest}: declares {', '.join(names)} but has no shard "
                f"({SHARD_DIRECTORY}/{shard_name(manifest)}); migrate it to "
                "test-bootstrap instead of adding one"
            )
    for manifest, (names, text) in shards.items():
        if manifest not in inventory:
            problems.append(
                f"{SHARD_DIRECTORY}/{shard_name(manifest)}: stale, {manifest} no "
                "longer declares any legacy name; git rm this file"
            )
        elif text != render_shard(manifest, inventory[manifest]):
            problems.append(
                f"{SHARD_DIRECTORY}/{shard_name(manifest)}: content differs; "
                f"{manifest} now declares {', '.join(inventory[manifest])}"
            )
    if base_ref:
        base = base_shard_names(root, base_ref)
        if base is not None:
            for manifest, (names, _) in shards.items():
                if manifest not in base:
                    problems.append(
                        f"{manifest}: shard is new relative to {base_ref}; the "
                        "legacy inventory may only shrink"
                    )
                elif not set(names) <= base[manifest]:
                    added = sorted(set(names) - base[manifest])
                    problems.append(
                        f"{manifest}: declares {', '.join(added)} not present at "
                        f"{base_ref}; the legacy inventory may only shrink"
                    )
    return problems


def seed(root: Path) -> int:
    """Write one shard per current manifest. Only for the initial seeding."""

    if any(path.suffix == ".json" for path in git_shards(root)) or (
        (root / SHARD_DIRECTORY).is_dir()
        and any((root / SHARD_DIRECTORY).glob("*.json"))
    ):
        raise policy.PolicyError("refusing to seed: shards already exist")
    inventory = legacy_inventory(root)
    directory = root / SHARD_DIRECTORY
    directory.mkdir(parents=True, exist_ok=True)
    for manifest, names in inventory.items():
        (directory / shard_name(manifest)).write_text(
            render_shard(manifest, names), encoding="utf-8"
        )
    return len(inventory)


def parse_args(argv: list[str] | None = None) -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("command", choices=("check", "inventory", "seed"))
    parser.add_argument(
        "--root", type=Path, default=Path(__file__).resolve().parents[2]
    )
    parser.add_argument(
        "--base-ref",
        default=os.environ.get("THIRD_PARTY_DEPENDENCY_BASE_REF"),
        help="trusted Git ref whose shards are the monotone upper bound",
    )
    return parser.parse_args(argv)


def main(argv: list[str] | None = None) -> int:
    args = parse_args(argv)
    root = args.root.resolve()
    try:
        if args.command == "inventory":
            print(json.dumps(legacy_inventory(root), indent=2))
            return 0
        if args.command == "seed":
            print(f"wrote {seed(root)} shards")
            return 0
        problems = check(root, args.base_ref)
    except (policy.PolicyError, subprocess.CalledProcessError) as error:
        print(error, file=sys.stderr)
        return 1
    if problems:
        print("legacy test-tooling ratchet failed:", file=sys.stderr)
        for problem in problems:
            print(f"  {problem}", file=sys.stderr)
        print(FIX_HINT, file=sys.stderr)
        return 1
    count = len(legacy_inventory(root))
    print(f"legacy test-tooling inventory matches {count} manifests.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
