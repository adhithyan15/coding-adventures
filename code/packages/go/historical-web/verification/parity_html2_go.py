"""Compare the public Go HWEB06 parser with Python and a small independent oracle."""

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
FIXTURE = CODE / "specs/fixtures/historical-web-html2-paragraphs-v1/vectors.json"
PYTHON_PACKAGE = CODE / "packages/python/historical-web/src"
sys.path.insert(0, str(PYTHON_PACKAGE))

historical_web = importlib.import_module("historical_web")
Element = historical_web.Element
parse_html2_paragraphs_1995 = historical_web.parse_html2_paragraphs_1995


TAGS = (
    ("<P>", "p", False),
    ("</P>", "p", True),
    ("<H1>", "h1", False),
    ("</H1>", "h1", True),
)
OUTSIDE_SPACE = frozenset(" \t\n\r\f")
ENTITY_PAIRS = (("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&"))


def _decode_text(text: str) -> str:
    # Consume references left-to-right so decoded ampersands are not rescanned.
    output: list[str] = []
    cursor = 0
    while cursor < len(text):
        match = next(
            (
                (source, target)
                for source, target in ENTITY_PAIRS
                if text.startswith(source, cursor)
            ),
            None,
        )
        if match is None:
            output.append(text[cursor])
            cursor += 1
        else:
            source, target = match
            output.append(target)
            cursor += len(source)
    return "".join(output)


def _oracle(source: str) -> dict[str, Any]:
    """Independent scanner/state model returning HWEB22 tree or byte error."""
    roots: list[dict[str, Any]] = []
    active: dict[str, Any] | None = None
    cursor = 0

    def byte_offset(character_offset: int) -> int:
        return len(source[:character_offset].encode("utf-8"))

    while cursor < len(source):
        opening = source.find("<", cursor)
        if opening < 0:
            opening = len(source)
        text = source[cursor:opening]
        if active is None:
            for index, character in enumerate(text):
                if character not in OUTSIDE_SPACE:
                    return {
                        "tree": None,
                        "error": {
                            "kind": "text outside P or H1",
                            "offset": byte_offset(cursor + index),
                        },
                    }
        elif text:
            active["children"].append(_decode_text(text.replace("\r\n", "\n")))
        if opening == len(source):
            break

        found = None
        for spelling, tag, closing in TAGS:
            end = opening + len(spelling)
            candidate = source[opening:end]
            if candidate.isascii() and candidate.lower() == spelling.lower():
                found = (tag, closing, end)
                break
        if found is None:
            return {
                "tree": None,
                "error": {"kind": "unsupported markup", "offset": byte_offset(opening)},
            }
        tag, closing, cursor = found
        if closing:
            if active is None or active["tag"] != tag:
                return {
                    "tree": None,
                    "error": {
                        "kind": "unmatched end tag",
                        "offset": byte_offset(opening),
                    },
                }
            active = None
            continue
        if tag == "p" and active is not None and active["tag"] == "h1":
            return {
                "tree": None,
                "error": {
                    "kind": "P cannot start inside H1",
                    "offset": byte_offset(opening),
                },
            }
        if tag == "h1" and active is not None and active["tag"] == "h1":
            return {
                "tree": None,
                "error": {
                    "kind": "H1 elements cannot nest",
                    "offset": byte_offset(opening),
                },
            }
        active = {"tag": tag, "attributes": {}, "children": []}
        roots.append(active)

    if active is not None and active["tag"] == "h1":
        return {
            "tree": None,
            "error": {
                "kind": "H1 requires an explicit closing tag",
                "offset": len(source.encode("utf-8")),
            },
        }
    return {"tree": roots, "error": None}


def _python_result(source: str) -> dict[str, Any]:
    try:
        nodes = parse_html2_paragraphs_1995(source)
    except ValueError:
        return {"accepted": False, "tree": None}
    tree: list[dict[str, Any]] = []
    for node in nodes:
        assert isinstance(node, Element)
        tree.append(
            {
                "tag": node.tag,
                "attributes": node.attributes,
                "children": list(node.children),
            }
        )
    return {"accepted": True, "tree": tree}


def _cases() -> list[dict[str, str]]:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    cases: list[dict[str, str]] = []
    for group in ("positive", "negative"):
        for vector in fixture[group]:
            cases.append({"id": f"fixture:{vector['id']}", "source": vector["source"]})
    for example in fixture["historical_comparison"]:
        cases.append({"id": f"history:{example['id']}", "source": example["source"]})

    tokens = ("<P>", "</P>", "<H1>", "</H1>", "x")
    for length in range(7):
        for index, word in enumerate(itertools.product(tokens, repeat=length)):
            cases.append({"id": f"marker:{length}:{index}", "source": "".join(word)})

    crafted = (
        "<p>café 🛰️\x00 &amp;lt; &lt; &gt; &unknown;</p>",
        " \t\r\n<P>first\r\nsecond &amp;amp;</P>\f",
        "<P>e\u0301 中文</P><H1>Σ</H1>",
        "\u00a0<P>x</P>",
        "<H1><P>x</P></H1>",
        "<P>x</p>",
        "<P>x</P><H1>open",
        "<P attr='x'>text</P>",
        "<!--x-->",
        "<P>&amp;lt; &lt; &gt; &#65;</P>",
        "<P>x\rY</P>",
        "<P>nul\x00inside</P>",
        "<P>\u2028</P>",
        "\x00\t<P>x</P>",
    )
    cases.extend(
        {"id": f"crafted:{index}", "source": source}
        for index, source in enumerate(crafted)
    )

    rng = random.Random(0x485745423036)
    fragments = (
        "<P>",
        "</P>",
        "<H1>",
        "</H1>",
        "<p ",
        "</H1 x>",
        "<DIV>",
        "<!--",
        "<",
        ">",
        "&amp;lt;",
        "&lt;",
        "&gt;",
        "&unknown;",
        "alpha",
        "café",
        "🛰️",
        "\x00",
        "\r\n",
        "\r",
        " \t\f",
        "\u00a0",
    )
    for index in range(2048):
        pieces = [rng.choice(fragments) for _ in range(rng.randrange(1, 13))]
        cases.append({"id": f"generated:{index}", "source": "".join(pieces)})
    return cases


def run() -> None:
    cases = _cases()
    go = os.environ.get("HWEB_GO", "/workspace/.coding-adventures-tools/go/bin/go")
    command = [go, "run", "./verification/parity_runner"]
    process = subprocess.run(
        command,
        cwd=PACKAGE,
        input=json.dumps(cases, ensure_ascii=True),
        text=True,
        capture_output=True,
        check=True,
        timeout=180,
    )
    actual = json.loads(process.stdout)
    if len(actual) != len(cases):
        raise AssertionError(
            f"Go runner returned {len(actual)} rows for {len(cases)} inputs"
        )

    for case, go_result in zip(cases, actual, strict=True):
        if go_result["id"] != case["id"]:
            raise AssertionError(f"runner order mismatch at {case['id']}")
        expected = _oracle(case["source"])
        go_canonical = {"tree": go_result["tree"], "error": go_result["error"]}
        if go_canonical != expected:
            raise AssertionError(
                f"Go/oracle mismatch {case['id']}: {go_canonical!r} != {expected!r}"
            )
        python_result = _python_result(case["source"])
        if (go_result["error"] is None) != python_result["accepted"]:
            raise AssertionError(f"Go/Python acceptance mismatch {case['id']}")
        if python_result["accepted"] and go_result["tree"] != python_result["tree"]:
            raise AssertionError(f"Go/Python full-tree mismatch {case['id']}")

    print(f"HWEB06 Go/Python parity: {len(cases)} valid-UTF-8 cases passed")
    print(
        "Coverage: shared positive/negative vectors, HWEB00 comparison, exhaustive marker histories through length 6, seeded mixed markup/Unicode/NUL/CRLF/entity cases"
    )
    print(
        "The independent scanner oracle checks exact tree, error kind, and original UTF-8 byte offset."
    )


if __name__ == "__main__":
    run()
