"""paths.py -- keep per-report files out of the repository (README 2.4).

reports.jsonl holds narratives, row ids and per-report labels; an audit sheet holds narrative
excerpts; weights are learned from narratives. None may be committed, so the programs that
write them refuse any output path inside a git working tree (a directory with a ``.git``
entry at or above it). The security review found that "do not commit it" was only a
sentence in the README; this makes it a check.
"""

from __future__ import annotations

import os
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


def open_private(path: Path | str, what: str, mode: str = "w"):
    """Open a per-report output file for writing (``"w"``) or appending (``"a"``), safely.

    * The directory it lands in must not be inside a git working tree (checked on the
      resolved path, so a symlinked parent directory cannot smuggle it into the repository).
    * The file itself must not be a symlink: ``O_NOFOLLOW`` makes the open fail (ELOOP)
      rather than write through a link planted at the output path.
    * A new file is created mode 0600: it holds narrative text.

    The check and the open are two steps, so a directory swapped in between is not caught
    (a TOCTOU window; this guards against mistakes, not against a local attacker who can
    already rewrite the scratch directory).
    """
    p = Path(path)
    refuse_inside_repo(p.parent, what)
    if mode not in ("w", "a"):
        raise ValueError("mode must be 'w' or 'a'")
    flags = os.O_WRONLY | os.O_CREAT | getattr(os, "O_NOFOLLOW", 0) | (os.O_APPEND if mode == "a" else os.O_TRUNC)
    try:
        fd = os.open(p, flags, 0o600)
    except OSError as e:
        raise SystemExit(f"{what} {p}: refusing to open ({e.strerror})") from None
    return os.fdopen(fd, mode, encoding="utf-8")
