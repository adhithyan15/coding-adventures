"""Read the optimisation level a build really compiled with.

    python3 -I opt_flags.py <compile_commands.json> <label>=<path-suffix>...

Prints "<label>:<-O flag>,..." for a footprint's opt_flags line. GCC obeys
the last -O on a command line, so that one is reported. A source that is not
in the database, or appears with no -O or with two different ones, is an
error: a flags row is never filled in from what a build was meant to do.
"""

from __future__ import annotations

import json
import shlex
import sys
from pathlib import Path


def level(database: list[dict], suffix: str) -> str:
    """The one optimisation flag the files ending in `suffix` were built with."""
    found = set()
    for entry in database:
        if not entry["file"].endswith(suffix):
            continue
        words = entry.get("arguments") or shlex.split(entry["command"])
        levels = [w for w in words if w.startswith("-O")]
        found.add(levels[-1] if levels else "none")
    if len(found) != 1 or "none" in found:
        raise ValueError(
            f"{suffix}: {'not compiled' if not found else sorted(found)}, "
            "so its optimisation level is not known"
        )
    return found.pop()


def main(argv: list[str]) -> int:
    if len(argv) < 3:
        print(__doc__, file=sys.stderr)
        return 2
    database = json.loads(Path(argv[1]).read_text())
    try:
        pairs = [a.split("=", 1) for a in argv[2:]]
        print(",".join(f"{label}:{level(database, s)}" for label, s in pairs))
    except ValueError as e:
        print(f"opt_flags.py: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
