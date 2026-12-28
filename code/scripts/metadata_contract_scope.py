"""Select the full CI metadata job or check a prose-only diff."""

from __future__ import annotations

import argparse
import os
import re
import subprocess
from pathlib import Path

import benchmark_content_guard

ROOT = Path(__file__).resolve().parents[2]
SHA = re.compile(r"[0-9a-f]{40}")

# These are specifications whose contents are inputs to metadata validators
# (including their tests). Keep families together where checks read multiple
# documents or discover them by name, such as the Forme spec map.
METADATA_SPEC = re.compile(
    r"(?:CI-S|DOC[0-9]|FM[0-9]|KILN|LANG84|LANG106|NN[0-9]|OCAML|PF[0-9]|"
    r"PHY[0-9]|RS01|SAFEX|VER04r-|VER13-|VER31-|VER35|VOS|"
    r"build-plan-sharding\.md|ci-gate-registry\.md)|.*-BACKLOG\.md"
)
TOP_LEVEL_SPEC = re.compile(r"code/specs/([^/]+\.md)")


def prose_changes(base: str, root: Path = ROOT) -> list[Path] | None:
    """Return prose additions and edits, or require full validation for the diff."""
    if not SHA.fullmatch(base):
        return None
    git = ["git", "-C", str(root)]
    ancestry = subprocess.run(
        [*git, "merge-base", "--is-ancestor", base, "HEAD"], check=False
    )
    if ancestry.returncode:
        return None
    diff = subprocess.run(
        [
            *git, "diff", "--no-ext-diff", "--no-textconv", "--raw", "-z",
            "--no-renames", base, "HEAD", "--",
        ],
        capture_output=True,
        check=False,
    )
    if diff.returncode or not diff.stdout.endswith(b"\0"):
        return None
    fields = diff.stdout[:-1].split(b"\0")
    if len(fields) % 2:
        return None

    paths = []
    for header, name in zip(fields[::2], fields[1::2], strict=True):
        parts = header.split()
        if len(parts) != 5:
            return None
        mode_before, mode_after, _before, _after, status = parts
        match = TOP_LEVEL_SPEC.fullmatch(os.fsdecode(name))
        if (
            (status, mode_before) not in {(b"M", b":100644"), (b"A", b":000000")}
            or mode_after != b"100644"
            or match is None
            or METADATA_SPEC.match(match[1])
        ):
            return None
        paths.append(root / os.fsdecode(name))
    return paths


def select(event: str, daily: bool, forced: bool, base: str) -> bool:
    if event == "schedule":
        return daily
    if forced or event not in {"pull_request", "push"}:
        return True
    paths = prose_changes(base)
    if not paths or benchmark_content_guard.changed_repository_files(base) is None:
        return True

    # The content policy applies even to standalone prose. Reuse the same
    # validator on those changed paths before allowing the job to skip.
    allowed, errors = benchmark_content_guard.load_allowlist()
    problems = errors + benchmark_content_guard.scan_files(
        paths, None, benchmark_content_guard.load_banned(), allowed
    )
    if problems:
        raise SystemExit(
            "benchmark_content_guard: unpublishable benchmark content found:\n"
            + "\n".join(problems)
        )
    return False


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--event", required=True)
    parser.add_argument("--daily", choices=("true", "false"), required=True)
    parser.add_argument("--forced", choices=("true", "false"), required=True)
    parser.add_argument("--base", required=True)
    args = parser.parse_args()
    required = select(args.event, args.daily == "true", args.forced == "true", args.base)
    print("required=" + str(required).lower())


if __name__ == "__main__":
    main()
