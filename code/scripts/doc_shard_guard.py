"""Check document shard policy and tracked paths in immutable Git trees.

Run this verifier from the trusted workflow revision, using a fresh Git
repository with trusted metadata and the required objects already present. A
pull-request run supplies the trusted base and exact proposed merge commit. A
main run checks the inventory at the checked commit.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
from pathlib import Path, PurePosixPath

POLICY_PATH = "code/packages/typescript/doc-shard/guard-inventory.json"
OBJECT_ID = re.compile(r"[0-9a-f]{40}")
MARKDOWN_PATH = re.compile(
    r"[A-Za-z0-9_][A-Za-z0-9._-]*(?:/[A-Za-z0-9_][A-Za-z0-9._-]*)*\.md"
)
MAX_POLICY_BYTES = 1024 * 1024


def git(repo: Path, *args: str) -> bytes:
    # Inherited Git options can change pathspec matching, object lookup, or
    # access to a network. The trusted checkout provides local configuration
    # and all objects the verifier needs.
    environment = {
        key: value for key, value in os.environ.items() if not key.startswith("GIT_")
    }
    environment.update(
        GIT_CONFIG_NOSYSTEM="1",
        GIT_CONFIG_GLOBAL=os.devnull,
        GIT_NO_REPLACE_OBJECTS="1",
        GIT_NO_LAZY_FETCH="1",
        GIT_TERMINAL_PROMPT="0",
    )
    return subprocess.run(
        ["git", *args],
        cwd=repo,
        env=environment,
        check=True,
        capture_output=True,
    ).stdout


def unique_object(fields: list[tuple[str, object]]) -> dict[str, object]:
    parsed = {}
    for key, value in fields:
        if key in parsed:
            raise ValueError("duplicate document policy field")
        parsed[key] = value
    return parsed


def read_inventory(repo: Path, commit: str) -> dict[str, bool]:
    if (
        not OBJECT_ID.fullmatch(commit)
        or git(repo, "cat-file", "-t", commit) != b"commit\n"
    ):
        raise ValueError("expected an immutable Git commit ID")

    # Reading the tree entry first distinguishes a regular data file from a
    # link or submodule. Check the size before requesting the blob contents.
    entry = git(repo, "ls-tree", "-z", "--full-tree", commit, "--", POLICY_PATH)
    metadata, _, path = entry.partition(b"\t")
    fields = metadata.split()
    if (
        path != POLICY_PATH.encode() + b"\0"
        or len(fields) != 3
        or fields[:2] != [b"100644", b"blob"]
    ):
        raise ValueError("document policy inventory must be a committed regular file")
    object_id = fields[2].decode("ascii")
    if int(git(repo, "cat-file", "-s", object_id)) > MAX_POLICY_BYTES:
        raise ValueError("document policy inventory exceeds the size limit")
    payload = git(repo, "cat-file", "blob", object_id)
    raw = json.loads(payload.decode("utf-8"), object_pairs_hook=unique_object)
    if not isinstance(raw, dict) or set(raw) != {"version", "documents"}:
        raise ValueError("invalid document policy fields")
    if type(raw["version"]) is not int or raw["version"] != 1:
        raise ValueError("unsupported document policy version")
    if not isinstance(raw["documents"], list) or not raw["documents"]:
        raise ValueError("document policy inventory must be a nonempty array")

    documents = {}
    for entry in raw["documents"]:
        if not isinstance(entry, dict) or set(entry) != {"path", "appendOnly"}:
            raise ValueError("invalid document policy entry")
        path = entry["path"]
        strict = entry["appendOnly"]
        if not isinstance(path, str) or not MARKDOWN_PATH.fullmatch(path):
            raise ValueError(
                "document policy needs a literal repository-relative Markdown path"
            )
        if type(strict) is not bool:
            raise ValueError("append-only policy must be Boolean")
        if path in documents:
            raise ValueError(f"duplicate document policy entry for {path}")
        documents[path] = strict
    return documents


def decode_paths(paths: bytes) -> list[str]:
    return [
        path.decode("utf-8", "surrogateescape") for path in paths.split(b"\0") if path
    ]


def verify(repo: Path, candidate: str, base: str | None) -> dict[str, list[str]]:
    current = read_inventory(repo, candidate)
    lost = b""
    if base is not None:
        previous = read_inventory(repo, base)
        git(repo, "merge-base", "--is-ancestor", base, candidate)
        # The protected policy must survive the change itself. Taking a union
        # only for this run would allow a later run to lose the old protection.
        for path, append_only in previous.items():
            if path not in current:
                raise ValueError(f"existing document policy is missing for {path}")
            if append_only and not current[path]:
                raise ValueError(
                    f"existing append-only policy must be retained for {path}"
                )

        globs = [
            f"{PurePosixPath(path).with_suffix('.d')}/*.md"
            for path in sorted(current)
            if current[path]
        ]
        if globs:
            # Renaming a shard or changing its Git object type also removes
            # the original history. Ordinary edits to regular files pass.
            lost = git(
                repo,
                "diff",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "--diff-filter=DT",
                "--name-only",
                "-z",
                base,
                candidate,
                "--",
                *globs,
            )

    tracked = git(
        repo,
        "ls-tree",
        "-z",
        "-r",
        "--name-only",
        "--full-tree",
        candidate,
        "--",
        *sorted(current),
    )
    return {
        "lostShards": decode_paths(lost),
        "trackedAggregates": decode_paths(tracked),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", required=True, type=Path)
    parser.add_argument("--candidate", required=True)
    parser.add_argument("--base")
    args = parser.parse_args()
    try:
        findings = verify(args.repo, args.candidate, args.base)
    except ValueError as error:
        print(json.dumps({"policyError": str(error)}))
        return 2
    except subprocess.CalledProcessError as error:
        print(
            json.dumps(
                {
                    "policyError": f"Git could not verify the document policy ({error.cmd[1]})"
                }
            )
        )
        return 2
    print(json.dumps(findings))
    return int(any(findings.values()))


if __name__ == "__main__":
    raise SystemExit(main())
