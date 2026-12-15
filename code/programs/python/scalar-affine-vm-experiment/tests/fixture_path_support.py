"""Path helpers used only with roots created by the current test fixture."""

from pathlib import Path


def trusted_temporary_root(path: str | Path) -> Path:
    """Return a test-owned temporary root; never use this for CLI arguments."""
    resolved = Path(path).resolve(strict=True)
    if not resolved.is_dir():
        raise NotADirectoryError(f"test temporary root is not a directory: {path}")
    return resolved
