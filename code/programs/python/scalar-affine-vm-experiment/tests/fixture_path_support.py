"""Path helpers used only with roots created by the current test fixture."""

from pathlib import Path


def trusted_temporary_root(path: str | Path) -> Path:
    """Return a test-owned temporary root; never use this for CLI arguments."""
    return Path(path)
