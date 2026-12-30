"""Fail closed on shard deletion, except a main-approved legacy migration.

CI-S19 runs this copy from origin/main, not the candidate branch. The manifest
also comes from origin/main. A branch can supply migration evidence, but cannot
approve its own exception or change the validator that judges it.
"""

from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys

MANIFEST = "code/specs/data/ci-s19-legacy-shard-migrations.json"
VALIDATOR = "code/scripts/ci_s19_legacy_shard_migration.py"
PLANS = "code/packages/typescript/human-language-data/src/doc-shard-cli.ts"
RANKED = re.compile(r"^([0-9]{5})-([A-Z0-9]+(?:-[A-Z0-9]+)*)-([0-9a-f]{8})\.md$")
KEYS = {
    "legacy_path",
    "legacy_sha256",
    "wrapper",
    "replacement_path",
    "replacement_sha256",
    "monolith_path",
    "monolith_sha256",
    "newest_first",
}


class Rejected(Exception):
    """An unproved deletion or unavailable Git evidence."""


def git(*args: str) -> bytes:
    result = subprocess.run(["git", *args], capture_output=True, check=False)
    if result.returncode:
        raise Rejected(
            f"git {' '.join(args[:3])} failed: {result.stderr.decode(errors='replace').strip()}"
        )
    return result.stdout


def blob(ref: str, path: str) -> bytes | None:
    entry = git("ls-tree", "-z", ref, "--", path)
    if not entry:
        return None
    return git("show", f"{ref}:{path}")


def sha(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def utf8(data: bytes) -> str:
    try:
        return data.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise Rejected("invalid UTF-8 in shard evidence") from exc


def shard_kind(path: str) -> str | None:
    directories = path.split("/")[:-1]
    if any(part.endswith("BACKLOG.d") for part in directories):
        return "backlog"
    if any(part.endswith("CHANGELOG.d") for part in directories):
        return "changelog"
    return None


def tree_paths(ref: str, directory: str) -> list[str]:
    data = git("ls-tree", "-r", "-z", "--name-only", ref, "--", directory + "/")
    return [utf8(part) for part in data.split(b"\0") if part]


def regular(ref: str, path: str) -> bool:
    entry = git("ls-tree", "-z", ref, "--", path).split(b"\0")[0]
    return entry.startswith(b"100644 blob ") and entry.endswith(b"\t" + path.encode())


def strict_name(name: str, content: bytes) -> bool:
    match = RANKED.fullmatch(name)
    if match is None or int(match[1]) == 0:
        return False
    heading = content.split(b"\n", 1)[0]
    slug = re.sub(r"[^A-Za-z0-9]+", "-", utf8(heading))
    slug = slug.strip("-").upper()[:60].rstrip("-") or "SECTION"
    return match[2] == slug and match[3] == sha(heading)[:8]


def registered_plan(head: str, item: dict[str, object]) -> bool:
    source = blob(head, PLANS)
    if source is None or not regular(head, PLANS):
        return False
    path = re.escape(str(item["monolith_path"]))
    pattern = rf'path: "{path}",(?:(?!\}}).)*newestFirst: {str(item["newest_first"]).lower()},(?:(?!\}}).)*entryShape: "bullet"'
    return re.search(pattern, utf8(source), re.DOTALL) is not None


def migration_tree(
    base: str, head: str, item: dict[str, object], original: bytes, legacy_bytes: bytes
) -> bool:
    monolith = str(item["monolith_path"])
    legacy = str(item["legacy_path"])
    replacement = str(item["replacement_path"])
    directory = legacy.rsplit("/", 1)[0]
    commits = utf8(
        git("rev-list", "--reverse", "--first-parent", f"{base}..{head}")
    ).splitlines()
    for commit in commits:
        # The changelog migration is its own commit, before normalization.
        if (
            blob(commit + "^", monolith) != original
            or not regular(commit + "^", monolith)
            or blob(commit, monolith) is not None
        ):
            continue
        if (
            blob(commit + "^", legacy) != legacy_bytes
            or not regular(commit + "^", legacy)
            or blob(commit, legacy) is not None
        ):
            continue
        if blob(commit, replacement) is not None or not registered_plan(commit, item):
            continue
        paths = tree_paths(commit, directory)
        meta = directory + "/_meta.md"
        if meta not in paths or len(paths) < 2 or not regular(commit, meta):
            continue
        sections: list[tuple[str, bytes]] = []
        for path in paths:
            if path == meta:
                continue
            content = blob(commit, path)
            if (
                content is None
                or not regular(commit, path)
                or not strict_name(path.rsplit("/", 1)[-1], content)
            ):
                break
            sections.append((path, content))
        else:
            sections.sort(key=lambda part: part[0], reverse=bool(item["newest_first"]))
            preamble = blob(commit, meta)
            if (
                preamble is not None
                and preamble + b"".join(text for _, text in sections) == original
                and all(
                    regular(head, path) and blob(head, path) == blob(commit, path)
                    for path in paths
                )
            ):
                return True
    return False


def check(base: str, head: str) -> None:
    git("merge-base", "--is-ancestor", base, head)
    # Compare the actual policy bytes: an edited candidate validator is denied
    # even though the shell launches a trusted copy from the base.
    trusted = blob(base, VALIDATOR)
    if (
        trusted is None
        or not regular(base, VALIDATOR)
        or not regular(head, VALIDATOR)
        or blob(head, VALIDATOR) != trusted
    ):
        raise Rejected("validator missing from base or edited on candidate")
    raw = blob(base, MANIFEST)
    if raw is None or not regular(base, MANIFEST):
        raise Rejected("approved migration manifest missing from base")
    if not regular(head, MANIFEST) or blob(head, MANIFEST) != raw:
        raise Rejected("approved migration manifest edited on candidate")
    try:
        document = json.loads(raw)
    except (ValueError, UnicodeDecodeError) as exc:
        raise Rejected("invalid approved migration manifest") from exc
    if not isinstance(document, dict) or document.get("version") != 1:
        raise Rejected("unsupported approved migration manifest")
    entries = document.get("migrations")
    if not isinstance(entries, list):
        raise Rejected("approved migrations are not a list")
    approved: dict[str, dict[str, object]] = {}
    for entry in entries:
        if not isinstance(entry, dict) or set(entry) != KEYS:
            raise Rejected("malformed approved migration entry")
        path = entry["legacy_path"]
        if (
            not isinstance(path, str)
            or path in approved
            or not isinstance(entry["newest_first"], bool)
        ):
            raise Rejected("duplicate or malformed approved migration path")
        if not all(isinstance(entry[key], str) for key in KEYS - {"newest_first"}):
            raise Rejected("malformed approved migration field type")
        if not all(
            re.fullmatch(r"[0-9a-f]{64}", entry[key])
            for key in ("legacy_sha256", "replacement_sha256", "monolith_sha256")
        ):
            raise Rejected("malformed approved migration digest")
        if (
            any(
                not entry[key].startswith("code/")
                or ".." in entry[key].split("/")
                or "//" in entry[key]
                for key in ("legacy_path", "replacement_path", "monolith_path")
            )
            or not entry["wrapper"]
        ):
            raise Rejected("malformed approved migration path or wrapper")
        if shard_kind(path) != "changelog" or RANKED.fullmatch(path.rsplit("/", 1)[-1]):
            raise Rejected("approved legacy path is not unranked changelog history")
        approved[path] = entry

    changed = git(
        "diff",
        "--no-renames",
        "--diff-filter=D",
        "--name-only",
        "-z",
        f"{base}...{head}",
    )
    deleted = [utf8(part) for part in changed.split(b"\0") if part]
    targets = [path for path in deleted if shard_kind(path) is not None]
    if not targets:
        return
    for path in targets:
        if (
            shard_kind(path) == "backlog"
            or RANKED.fullmatch(path.rsplit("/", 1)[-1])
            or path.endswith("/_meta.md")
        ):
            raise Rejected(f"append-only shard deleted: {path}")
        item = approved.get(path)
        if item is None:
            raise Rejected(f"unapproved legacy shard deleted: {path}")
        legacy = blob(base, path)
        wrapper = str(item["wrapper"]).encode()
        if (
            legacy is None
            or not regular(base, path)
            or sha(legacy) != item["legacy_sha256"]
            or not legacy.startswith(wrapper)
        ):
            raise Rejected(f"legacy bytes do not match approval: {path}")
        body = legacy[len(wrapper) :]
        replacement = str(item["replacement_path"])
        directory = path.rsplit("/", 1)[0]
        if (
            not body
            or sha(body) != item["replacement_sha256"]
            or replacement.rsplit("/", 1)[0] != directory
        ):
            raise Rejected(f"wrapper-only transfer does not match approval: {path}")
        if (
            not regular(head, replacement)
            or blob(head, replacement) != body
            or not strict_name(replacement.rsplit("/", 1)[-1], body)
        ):
            raise Rejected(f"ranked replacement does not match approval: {path}")
        same = sum(
            (blob(head, other) or b"").count(body)
            for other in tree_paths(head, directory)
        )
        if same != 1 or not registered_plan(head, item):
            raise Rejected(f"replacement duplicated or plan unregistered: {path}")
        original = blob(base, str(item["monolith_path"]))
        if (
            original is None
            or not regular(base, str(item["monolith_path"]))
            or sha(original) != item["monolith_sha256"]
        ):
            raise Rejected(f"original monolith does not match approval: {path}")
        if not migration_tree(base, head, item, original, legacy):
            raise Rejected(f"no byte-exact intermediate migration tree: {path}")


def main() -> int:
    if len(sys.argv) != 3:
        print(
            "usage: ci_s19_legacy_shard_migration.py <base> <reviewed-head>",
            file=sys.stderr,
        )
        return 2
    try:
        check(sys.argv[1], sys.argv[2])
    except Rejected as exc:
        print(f"STOP: {exc}", file=sys.stderr)
        return 1
    print("legacy shard migration or append-only check passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
