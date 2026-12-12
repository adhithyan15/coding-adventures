"""Compare Go HWEB27 lists with Python HWEB26 on a shared bounded corpus."""

from __future__ import annotations

import importlib
import itertools
import json
import os
import random
import subprocess
import sys
from pathlib import Path
from typing import Any

PACKAGE = Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[3]
CODE = REPO / "code"
FIXTURE = CODE / "specs/fixtures/historical-web-html2-lists-v1/vectors.json"
PYTHON_PACKAGE = CODE / "packages/python/historical-web/src"
sys.path.insert(0, str(PYTHON_PACKAGE))

historical_web = importlib.import_module("historical_web")
Element = historical_web.Element
parse_html2_lists_1995 = historical_web.parse_html2_lists_1995

PROFILE = "html2-lists-1995"
TOKENS = ("<UL>", "</UL>", "<OL>", "</OL>", "<LI>", "</LI>", "x", " ", "\t")


def _python_tree(nodes: list[object]) -> list[dict[str, Any]]:
    result: list[dict[str, Any]] = []
    for node in nodes:
        assert isinstance(node, Element)
        result.append(
            {
                "tag": node.tag,
                "attributes": node.attributes,
                "children": [
                    {
                        "tag": item.tag,
                        "attributes": item.attributes,
                        "children": list(item.children),
                    }
                    for item in node.children
                ],
            }
        )
    return result


def _python_result(source: str) -> dict[str, Any]:
    try:
        nodes = parse_html2_lists_1995(source)
    except ValueError:
        return {"accepted": False, "tree": None}
    return {"accepted": True, "tree": _python_tree(nodes)}


def _cases() -> list[dict[str, str]]:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    cases: list[dict[str, str]] = []
    for group in ("positive", "negative"):
        for vector in fixture[group]:
            cases.append(
                {
                    "id": f"fixture:{vector['id']}",
                    "profile": PROFILE,
                    "source": vector["source"],
                }
            )
    for group in ("hweb00_comparison", "hweb06_negative"):
        for vector in fixture[group]:
            cases.append(
                {
                    "id": f"comparison:{vector['id']}",
                    "profile": PROFILE,
                    "source": vector["source"],
                }
            )

    for length in range(6):
        for index, word in enumerate(itertools.product(TOKENS, repeat=length)):
            cases.append(
                {
                    "id": f"token:{length}:{index}",
                    "profile": PROFILE,
                    "source": "".join(word),
                }
            )

    rng = random.Random(0x485745423237)
    text_fragments = (
        "alpha",
        "café",
        "🛰️",
        "\x00",
        "\r\n",
        "\r",
        " \t\f",
        "&lt;",
        "&gt;",
        "&amp;lt;",
        "&unknown;",
        "<P>",
        "<LI class=x>",
        "<!--",
        "</OL>",
    )
    for index in range(2048):
        count = rng.randrange(1, 11)
        pieces = [rng.choice(text_fragments) for _ in range(count)]
        cases.append(
            {
                "id": f"crafted:{index}",
                "profile": PROFILE,
                "source": "".join(pieces),
            }
        )

    valid_fragments = (
        "alpha",
        "café",
        "🛰️",
        " ",
        "\t",
        "\r\n",
        "\r",
        "&lt;",
        "&amp;lt;",
        "&unknown;",
    )
    for index in range(512):
        root = rng.choice(("UL", "OL"))
        parts = [" \t<", root, ">\r\n"]
        item_count = rng.randrange(1, 9)
        for item in range(item_count):
            parts.append("<LI>")
            parts.extend(rng.choice(valid_fragments) for _ in range(rng.randrange(5)))
            if rng.randrange(2) == 0:
                parts.append("</LI> \t\r\n")
        parts.extend(("</", root, ">\f"))
        cases.append(
            {
                "id": f"valid-generated:{index}",
                "profile": PROFILE,
                "source": "".join(parts),
            }
        )
    return cases


def run() -> None:
    cases = _cases()
    go = os.environ.get("HWEB_GO", "go")
    process = subprocess.run(
        [go, "run", "./verification/parity_runner"],
        cwd=PACKAGE,
        input=json.dumps(cases, ensure_ascii=True),
        text=True,
        capture_output=True,
        check=True,
        timeout=180,
    )
    actual = json.loads(process.stdout)
    if len(actual) != len(cases):
        raise AssertionError(f"Go runner returned {len(actual)} rows for {len(cases)} inputs")

    accepted = rejected = 0
    for case, go_result in zip(cases, actual, strict=True):
        if go_result["id"] != case["id"]:
            raise AssertionError(f"runner order mismatch at {case['id']}")
        python_result = _python_result(case["source"])
        go_accepted = go_result["error"] is None
        if go_accepted != python_result["accepted"]:
            raise AssertionError(f"Go/Python acceptance mismatch {case['id']}")
        if go_accepted:
            accepted += 1
            if go_result["tree"] != python_result["tree"]:
                raise AssertionError(f"Go/Python full-tree mismatch {case['id']}")
        else:
            rejected += 1
    print(
        "HWEB27 Go/Python parity passed: "
        f"cases={len(cases)} accepted={accepted} rejected={rejected}; "
        "fixture=41 token=66,430 crafted=2,048 valid-generated=512"
    )


if __name__ == "__main__":
    run()
