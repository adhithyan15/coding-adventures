"""Compare the Go HTML 2.0 document shell with Python and a byte oracle."""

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
FIXTURE = CODE / "specs/fixtures/historical-web-html2-document-shell-v1/vectors.json"
PYTHON_PACKAGE = CODE / "packages/python/historical-web/src"
sys.path.insert(0, str(PYTHON_PACKAGE))

historical_web = importlib.import_module("historical_web")
Element = historical_web.Element
parse_html2_document_shell_1995 = historical_web.parse_html2_document_shell_1995

TAGS = (
    (b"<HTML>", "html", False),
    (b"</HTML>", "html", True),
    (b"<HEAD>", "head", False),
    (b"</HEAD>", "head", True),
    (b"<TITLE>", "title", False),
    (b"</TITLE>", "title", True),
    (b"<BODY>", "body", False),
    (b"</BODY>", "body", True),
)
SEPARATORS = frozenset(b" \t\n\r\f")
PROFILE = "html2-document-shell-1995"


def _tag_at(source: bytes, opening: int) -> tuple[str, bool, int] | None:
    for spelling, name, closing in TAGS:
        end = opening + len(spelling)
        if end <= len(source) and source[opening:end].lower() == spelling.lower():
            return name, closing, end
    return None


def _text_bytes(text: bytes) -> bytes:
    """Normalize CRLF and decode archived references once, by byte."""
    output = bytearray()
    cursor = 0
    while cursor < len(text):
        if text.startswith(b"\r\n", cursor):
            output.append(0x0A)
            cursor += 2
        elif text.startswith(b"&lt;", cursor):
            output.append(0x3C)
            cursor += 4
        elif text.startswith(b"&gt;", cursor):
            output.append(0x3E)
            cursor += 4
        elif text.startswith(b"&amp;", cursor):
            output.append(0x26)
            cursor += 5
        else:
            output.append(text[cursor])
            cursor += 1
    return bytes(output)


def _element(tag: str, children: list[Any]) -> dict[str, Any]:
    return {"tag": tag, "attributes": {}, "children": children}


def _oracle(source_text: str) -> dict[str, Any]:
    """Independent bounded shell state machine with original byte offsets."""
    source = source_text.encode("utf-8")
    before_title, in_title, after_title, in_body, after_body, after_html = range(6)
    state = before_title
    html_started = html_closed = False
    head_started = head_ended = False
    title_started = title_closed = False
    body_started = shell_tag_seen = False
    title = bytearray()
    body = bytearray()

    def failure(kind: str, offset: int) -> dict[str, Any]:
        return {"tree": None, "error": {"kind": kind, "offset": offset}}

    cursor = 0
    while cursor < len(source):
        opening = source.find(b"<", cursor)
        if opening < 0:
            opening = len(source)
        text = source[cursor:opening]

        if state == before_title:
            outside = next((index for index, byte in enumerate(text) if byte not in SEPARATORS), None)
            if outside is not None:
                return failure("text outside TITLE or BODY", cursor + outside)
        elif state == in_title:
            title.extend(_text_bytes(text))
        elif state == after_title:
            first_body = next((index for index, byte in enumerate(text) if byte not in SEPARATORS), None)
            if first_body is not None:
                body_started = True
                state = in_body
                body.extend(_text_bytes(text[first_body:]))
        elif state == in_body:
            body.extend(_text_bytes(text))
        else:
            outside = next((index for index, byte in enumerate(text) if byte not in SEPARATORS), None)
            if outside is not None:
                return failure("text outside TITLE or BODY", cursor + outside)

        if opening == len(source):
            cursor = len(source)
            break
        parsed = _tag_at(source, opening)
        if parsed is None:
            return failure("unsupported markup", opening)
        tag, closing, end = parsed

        if tag == "html":
            if closing:
                if html_closed or not title_closed or state not in (after_title, in_body, after_body):
                    return failure("invalid shell transition", opening)
                html_closed = True
                state = after_html
            else:
                if state != before_title or shell_tag_seen or html_started or html_closed:
                    return failure("invalid shell transition", opening)
                html_started = True
                shell_tag_seen = True
        elif tag == "head":
            if closing:
                if state != after_title or head_ended or body_started:
                    return failure("invalid shell transition", opening)
                head_ended = True
                shell_tag_seen = True
            else:
                if state != before_title or head_started or head_ended:
                    return failure("invalid shell transition", opening)
                head_started = True
                shell_tag_seen = True
        elif tag == "title":
            if closing:
                if state != in_title:
                    return failure("invalid shell transition", opening)
                state = after_title
                title_closed = True
            else:
                if state != before_title or title_started:
                    return failure("invalid shell transition", opening)
                state = in_title
                title_started = True
                shell_tag_seen = True
        elif tag == "body":
            if closing:
                if state == after_title and not body_started:
                    body_started = True
                    state = after_body
                elif state == in_body and body_started:
                    state = after_body
                else:
                    return failure("invalid shell transition", opening)
            else:
                if state != after_title or body_started:
                    return failure("invalid shell transition", opening)
                body_started = True
                state = in_body
        cursor = end

    if not title_started or not title_closed or state == in_title:
        return failure("TITLE is required and must close explicitly", len(source))

    title_text = title.decode("utf-8")
    body_text = body.decode("utf-8")
    title_children = [title_text] if title_text else []
    body_children = [body_text] if body_text else []
    return {
        "tree": [
            _element(
                "html",
                [
                    _element("head", [_element("title", title_children)]),
                    _element("body", body_children),
                ],
            )
        ],
        "error": None,
    }


def _python_tree(nodes: list[Any]) -> list[Any]:
    result: list[Any] = []
    for node in nodes:
        if isinstance(node, str):
            result.append(node)
        else:
            assert isinstance(node, Element)
            result.append(
                {
                    "tag": node.tag,
                    "attributes": node.attributes,
                    "children": _python_tree(node.children),
                }
            )
    return result


def _cases() -> list[dict[str, str]]:
    fixture = json.loads(FIXTURE.read_text(encoding="utf-8"))
    cases: list[dict[str, str]] = []

    def add(case_id: str, source: str) -> None:
        cases.append({"id": case_id, "source": source, "profile": PROFILE})

    for group in ("positive", "negative"):
        for vector in fixture[group]:
            add(f"fixture:{vector['id']}", vector["source"])

    for mask in range(1 << 6):
        html_start, html_end, head_start, head_end, body_start, body_end = (
            bool(mask & (1 << bit)) for bit in range(6)
        )
        source = "<HTML>" if html_start else ""
        source += "<HEAD>" if head_start else ""
        source += "<TITLE>T</TITLE>"
        source += "</HEAD>" if head_end else ""
        source += "<BODY>" if body_start else ""
        source += "B"
        source += "</BODY>" if body_end else ""
        source += "</HTML>" if html_end else ""
        add(f"presence:{mask}", source)

    tokens = tuple(tag.decode("ascii") for tag, _, _ in TAGS) + ("x", " ", "<Q>")
    for length in range(5):
        for index, word in enumerate(itertools.product(tokens, repeat=length)):
            add(f"token:{length}:{index}", "".join(word))

    crafted = (
        "<TITLE>café 🛰️</TITLE><BODY>déjà vu</BODY>",
        "\r\n\t<HTML><HEAD><TITLE>é\r\n&amp;lt;</TITLE></HEAD><BODY>🛰️\r\n</BODY></HTML>",
        "<TITLE>&amp;lt; &lt; &gt; &unknown;</TITLE>",
        "<TITLE>T</TITLE> \tbody \r",
        "<TITLE>T</TITLE><BODY> \t leading\r\n trailing \t</BODY>",
        "<TITLE>T</TITLE><BODY>x</BODY>tail",
        "<TITLE>unclosed",
        "</HTML><TITLE>T</TITLE>",
    )
    for index, source in enumerate(crafted):
        add(f"crafted:{index}", source)

    rng = random.Random(0x485745423332)
    fragments = ("alpha", "café", "🛰️", "&lt;", "&amp;lt;", "&unknown;", "\r\n", "\r", " \t")
    for index in range(512):
        title = "".join(rng.choice(fragments) for _ in range(rng.randrange(1, 5)))
        body = "".join(rng.choice(fragments) for _ in range(rng.randrange(0, 5)))
        explicit = bool(rng.randrange(2))
        source = "<TITLE>" + title + "</TITLE>"
        source += "<BODY>" + body + "</BODY>" if explicit else body
        add(f"generated:{index}", source)

    return cases


def run() -> None:
    cases = _cases()
    go = os.environ.get("HWEB_GO", "go")
    command = [go, "run", "./verification/parity_runner"]
    payload = json.dumps(cases, ensure_ascii=True)
    process = subprocess.run(
        command,
        cwd=PACKAGE,
        input=payload,
        text=True,
        capture_output=True,
        check=True,
        timeout=180,
        env={**os.environ, "GOTOOLCHAIN": "local"},
    )
    observed = json.loads(process.stdout)
    if len(observed) != len(cases):
        raise AssertionError(f"runner returned {len(observed)} cases, expected {len(cases)}")

    for case, actual in zip(cases, observed, strict=True):
        expected = _oracle(case["source"])
        if actual.get("id") != case["id"]:
            raise AssertionError(f"case order mismatch: {case['id']} vs {actual.get('id')}")
        python_result = None
        try:
            python_result = _python_tree(parse_html2_document_shell_1995(case["source"]))
        except ValueError:
            pass

        if expected["error"] is None:
            if actual.get("error") is not None or actual.get("tree") != expected["tree"]:
                raise AssertionError(f"Go mismatch for {case['id']}: {actual!r}, expected {expected!r}")
            if python_result != expected["tree"]:
                raise AssertionError(f"Python mismatch for {case['id']}: {python_result!r}, expected {expected!r}")
        else:
            if actual.get("tree") is not None or actual.get("error") != expected["error"]:
                raise AssertionError(f"Go error mismatch for {case['id']}: {actual!r}, expected {expected!r}")
            if python_result is not None:
                raise AssertionError(f"Python accepted invalid {case['id']}: {python_result!r}")

    print(f"HWEB32 parity passed: {len(cases)} UTF-8 cases, Go/Python/byte oracle agree")


if __name__ == "__main__":
    run()
