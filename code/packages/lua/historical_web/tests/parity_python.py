#!/usr/bin/env python3
"""Optional 5,014-document tree parity check against Python's HWEB reference."""

from __future__ import annotations

import json
import os
import random
import shutil
import subprocess
import sys
from pathlib import Path

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
sys.path.insert(0, str(REPO / "code/packages/python/historical-web/src"))
from historical_web import Element, parse_html_tags_1992


def wire_node(node: Element | str) -> str:
    if isinstance(node, str):
        return "T" + node.encode("utf-8").hex() + ";"
    attrs = ",".join(
        f"{name.encode('utf-8').hex()}={'-' if value is None else value.encode('utf-8').hex()}"
        for name, value in sorted(node.attributes.items())
    )
    return f"E{node.tag.encode('utf-8').hex()}{{{attrs}}}[{''.join(wire_node(child) for child in node.children)}]"


def corpus() -> list[str]:
    fixture = json.loads(
        (REPO / "code/specs/fixtures/historical-web-v1/vectors.json").read_text(
            encoding="utf-8"
        )
    )
    sources = [vector["source"] for vector in fixture["html-tags-1992"]]
    sources.append(
        bytes.fromhex(fixture["exchanges"][0]["response_hex"]).decode("ascii")
    )

    rng = random.Random(340280642)
    tags = [
        "A",
        "ADDRESS",
        "P",
        "H1",
        "H2",
        "UL",
        "MENU",
        "LI",
        "DL",
        "DT",
        "DD",
        "XMP",
        "LISTING",
        "TITLE",
        "PLAINTEXT",
    ]
    texts = ["alpha", "A &amp; B", "<", "term", "line\nnext", "caf\u00e9"]
    for _ in range(5000):
        pieces: list[str] = []
        for _ in range(rng.randrange(1, 13)):
            choice = rng.randrange(100)
            tag = rng.choice(tags)
            if choice < 42:
                pieces.append(rng.choice(texts))
            elif choice < 70:
                attrs = rng.choice(
                    ["", " HREF=/x", ' HREF="/a&amp;b" NAME=n', " TYPE=up>down"]
                )
                pieces.append(f"<{tag}{attrs}>")
            elif choice < 88:
                pieces.append(f"</{tag}>")
            elif choice < 95:
                pieces.append("<!--" + rng.choice(texts) + "-->")
            else:
                pieces.append("<Unknown>ignored</Unknown>")
        sources.append("".join(pieces))
    assert len(sources) == 5014
    return sources


def main() -> int:
    lua = os.environ.get("LUA", "lua")
    if shutil.which(lua) is None:
        raise SystemExit(f"Lua interpreter not found: {lua}")
    documents = corpus()
    expected = [
        ";".join(wire_node(node) for node in parse_html_tags_1992(source))
        for source in documents
    ]
    environment = os.environ.copy()
    environment["HWEB_LUA_SRC"] = str(PACKAGE / "src")
    environment["LUA_PATH"] = (
        str(PACKAGE / "src/?.lua")
        + ";"
        + str(PACKAGE / "src/?/init.lua")
        + ";"
        + str(REPO / "code/packages/lua/test_bootstrap/src/?.lua")
        + ";"
        + str(REPO / "code/packages/lua/test_bootstrap/src/?/init.lua")
        + ";;"
    )
    encoded_inputs = "".join(
        source.encode("utf-8").hex() + "\n" for source in documents
    )
    driver = PACKAGE / "tests/lua_tree_dump.lua"
    actual = subprocess.run(
        [lua, str(driver)],
        input=encoded_inputs,
        text=True,
        capture_output=True,
        cwd=PACKAGE,
        env=environment,
        check=True,
    ).stdout.splitlines()
    if len(actual) != len(expected):
        raise AssertionError(
            f"Lua emitted {len(actual)} trees for {len(expected)} source documents"
        )
    for index, (lua_tree, python_tree) in enumerate(zip(actual, expected, strict=True)):
        if lua_tree != python_tree:
            raise AssertionError(
                f"tree mismatch at document {index}: {documents[index]!r}\nLua: {lua_tree}\nPython: {python_tree}"
            )
    print(
        "Python/Lua HTML tree parity: 5,014/5,014 documents (14 shared sources + 5,000 seeded)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
