"""One explicit host boundary for running the caller-selected Rust interpreter."""

import json
import subprocess
from pathlib import Path


def replay(program: Path, cli: Path) -> dict:
    """Return the interpreter's native JSON, failing on any nonzero exit."""
    result = subprocess.run(
        [str(cli.resolve()), str(program.resolve())],
        check=True,
        capture_output=True,
        encoding="utf-8",
    )
    return json.loads(result.stdout)
