"""Lexical confinement for the fixed synthetic experiment outputs."""

from __future__ import annotations

from pathlib import Path


def confined_relative(root: Path, target: Path) -> tuple[Path, Path]:
    """Reject paths outside root before passing relative components to safe I/O."""
    root = Path(root)
    target = Path(target)
    if not root.is_absolute():
        raise ValueError("synthetic experiment trusted root must be absolute")
    if not target.is_absolute():
        target = root / target
    raw = str(target)
    if "\\" in raw or ":" in raw:
        raise ValueError("synthetic experiment output has a platform-specific path")
    try:
        relative = target.relative_to(root)
    except ValueError as error:
        raise ValueError(
            "synthetic experiment output is outside its trusted root"
        ) from error
    if not relative.parts or any(part in ("", ".", "..") for part in relative.parts):
        raise ValueError("synthetic experiment output must be below its trusted root")
    return root, relative
