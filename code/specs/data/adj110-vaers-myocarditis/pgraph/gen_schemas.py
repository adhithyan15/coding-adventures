"""gen_schemas.py -- write the task schemas as JSON (ADJ-PROVENANCE-GRAPH 10.1, PG-3).

Each task schema is defined once in Python and generated into ``schemas/<name>.json``,
which the Rust ``pgraph`` executable reads (``--schema``). ``test_pg3.py`` checks that
each file equals its Python definition, both ways: the file is what ``to_json`` writes,
and ``from_json`` of the file is the same ``Schema``.

    python3 gen_schemas.py            # rewrite schemas/adj109.json and schemas/adj110.json
    python3 gen_schemas.py --check    # exit 1 if either file is stale
"""

from __future__ import annotations

import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.join(HERE, "..", "rulebook"))

import schema as adj110_schema  # noqa: E402  (rulebook/schema.py)

import adj109_view  # noqa: E402
import pg as P  # noqa: E402

SCHEMAS: dict[str, P.Schema] = {"adj109": adj109_view.SCHEMA, "adj110": adj110_schema.SCHEMA}


def path_of(name: str, schema_dir: str | None = None) -> str:
    return os.path.join(schema_dir or os.path.join(HERE, "schemas"), f"{name}.json")


def main(argv: list[str], schema_dir: str | None = None) -> int:
    stale = []
    for name, schema in SCHEMAS.items():
        text = schema.to_json()
        try:
            with open(path_of(name, schema_dir), encoding="utf-8") as fh:
                current = fh.read()
        except FileNotFoundError:
            current = None
        if current == text:
            continue
        stale.append(name)
        if "--check" not in argv:
            with open(path_of(name, schema_dir), "w", encoding="utf-8", newline="\n") as fh:
                fh.write(text)
    if stale and "--check" in argv:
        print(f"stale schema files: {', '.join(stale)}; run python3 gen_schemas.py")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
