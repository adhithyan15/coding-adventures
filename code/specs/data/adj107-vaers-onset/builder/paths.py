"""paths.py -- keep per-report files out of the repository (README 2.4).

reports.jsonl holds narratives, row ids and per-report labels; an audit sheet holds narrative
excerpts; weights are learned from narratives. None may be committed, so the programs that
write them refuse any output path inside a git working tree (a directory with a ``.git``
entry at or above it). The security review found that "do not commit it" was only a
sentence in the README; this makes it a check.
"""

from __future__ import annotations

from pathlib import Path


def inside_git_tree(path: Path) -> bool:
    p = path.resolve()
    for d in (p, *p.parents):
        if (d / ".git").exists():
            return True
    return False


def refuse_inside_repo(path: Path, what: str) -> None:
    if inside_git_tree(path):
        raise SystemExit(f"{what} {path} is inside a git working tree; per-report files must stay outside it")
