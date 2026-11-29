"""Remove previous root Bisect exports before a required coverage run."""

from pathlib import Path

for pattern in ("bisect-unit*.coverage", "bisect-fuzz*.coverage"):
    for path in Path.cwd().glob(pattern):
        path.unlink()
