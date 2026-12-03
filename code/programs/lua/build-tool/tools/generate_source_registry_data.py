#!/usr/bin/env python3
"""Regenerate the Lua build tool's embedded language source-input registry.

The Lua build tool cannot parse JSON without a third-party library, so the
checked registry (``code/specs/fixtures/build-tool-v1/
language-source-input-registry.json``) is embedded as a Lua table in
``lib/build_tool/source_registry_data.lua``.  The file used to be edited by
hand; one hand edit pasted a new entry inside its neighbour, and only the Lua
full-registry test on the Windows CI build noticed.

The rendering lives in one place, ``render_lua_registry`` in
``code/scripts/build_tool_boundary_sync.py``, and ``sync-boundary`` rewrites
this file whenever the registry changes.  This script is a thin entry point
for regenerating only the Lua file:

    python3 code/programs/lua/build-tool/tools/generate_source_registry_data.py
    python3 code/programs/lua/build-tool/tools/generate_source_registry_data.py --check
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[5]
sys.path.insert(0, str(REPO_ROOT / "code/scripts"))

import build_tool_boundary_sync as sync
import build_tool_conformance as runner


def generate(repo_root: Path = REPO_ROOT) -> str:
    """Return the text ``source_registry_data.lua`` should have for ``repo_root``."""

    registry = runner.load_document(repo_root / sync.REGISTRY_PATH)
    return sync.render_lua_registry(
        registry, runner.source_input_registry_digest(registry)
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Regenerate source_registry_data.lua.")
    parser.add_argument(
        "--check", action="store_true", help="exit 1 if the committed file is stale"
    )
    options = parser.parse_args(argv)
    # Same guards as sync-boundary: no symlinks, nothing outside the repo.
    path = sync._checked_path(REPO_ROOT, sync.LUA_REGISTRY_PROJECTION)
    text = generate()
    current = path.read_text(encoding="utf-8")
    if options.check:
        if current == text:
            print("source_registry_data.lua: in sync with the registry")
            return 0
        print(
            "source_registry_data.lua: STALE; regenerate with\n  python3 "
            "code/programs/lua/build-tool/tools/generate_source_registry_data.py",
            file=sys.stderr,
        )
        return 1
    if current == text:
        print("source_registry_data.lua: already in sync")
        return 0
    sync._atomic_write(path, text)
    print("source_registry_data.lua: regenerated")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
