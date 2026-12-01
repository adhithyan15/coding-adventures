"""Independent native assurance for the HWEB28 HTML document shell."""

from __future__ import annotations

import itertools
import json
from pathlib import Path

import pytest
from coding_adventures_test_bootstrap import (
    FuzzOptions,
    PbtOptions,
    check_property,
    fuzz_function,
    gen_choice,
    gen_list,
)

from historical_web import Element, parse_html2_document_shell_1995

FIXTURE = json.loads(
    (
        Path(__file__).resolve().parents[4]
        / "specs/fixtures/historical-web-html2-document-shell-v1/vectors.json"
    ).read_text(encoding="utf-8")
)
SEPARATORS = frozenset(" \t\n\r\f")
TAGS = (
    "<HTML>",
    "</HTML>",
    "<HEAD>",
    "</HEAD>",
    "<TITLE>",
    "</TITLE>",
    "<BODY>",
    "</BODY>",
)
WORDS = (*TAGS, "x", " ", "&lt;", "<B>")
TAG_INFO = {
    spelling: (
        spelling[2:-1] if spelling.startswith("</") else spelling[1:-1],
        spelling.startswith("</"),
    )
    for spelling in TAGS
}
TAG_INFO = {
    spelling: (tag.lower(), closing) for spelling, (tag, closing) in TAG_INFO.items()
}


def _element(tag: str, text: str) -> dict[str, object]:
    return {"tag": tag, "attributes": {}, "children": [text] if text else []}


def _expected_tree(title: str, body: str) -> list[object]:
    return [
        {
            "tag": "html",
            "attributes": {},
            "children": [
                {
                    "tag": "head",
                    "attributes": {},
                    "children": [_element("title", title)],
                },
                _element("body", body),
            ],
        }
    ]


def _tree(nodes: list[object]) -> list[object]:
    """Check shape, empty attributes, one text child, and unique ownership."""
    assert len(nodes) == 1
    root = nodes[0]
    assert isinstance(root, Element) and root.tag == "html" and root.attributes == {}
    assert len(root.children) == 2
    head, body = root.children
    assert isinstance(head, Element) and head.tag == "head" and head.attributes == {}
    assert isinstance(body, Element) and body.tag == "body" and body.attributes == {}
    assert len(head.children) == 1
    title = head.children[0]
    assert (
        isinstance(title, Element) and title.tag == "title" and title.attributes == {}
    )
    for element in (title, body):
        assert len(element.children) <= 1
        assert all(type(child) is str for child in element.children)
    assert len({id(root), id(head), id(title), id(body)}) == 4
    return _expected_tree(
        title.children[0] if title.children else "",
        body.children[0] if body.children else "",
    )


def _decode_once(text: str) -> str:
    """Decode the three archived entities without rescanning emitted text."""
    result: list[str] = []
    replacements = {"&lt;": "<", "&gt;": ">", "&amp;": "&"}
    cursor = 0
    while cursor < len(text):
        match = next(
            (key for key in replacements if text.startswith(key, cursor)), None
        )
        if match is None:
            result.append(text[cursor])
            cursor += 1
        else:
            result.append(replacements[match])
            cursor += len(match)
    return "".join(result)


def _model(source: str) -> tuple[str, str] | None:
    """Standalone grammar oracle over literal tags and text spans.

    The state machine does not call parser helpers. ``phase`` distinguishes
    the required title, inferred body, explicit body, closed body, and shell.
    """
    source = source.replace("\r\n", "\n")
    phase = "before-title"
    html_seen = html_closed = False
    head_seen = head_closed = False
    body_seen = False
    title = body = ""
    cursor = 0

    def whitespace(value: str) -> bool:
        return all(char in SEPARATORS for char in value)

    while cursor < len(source):
        opening = source.find("<", cursor)
        if opening < 0:
            opening = len(source)
        text = source[cursor:opening]
        if text:
            if phase == "before-title":
                if not whitespace(text):
                    return None
            elif phase == "title":
                title += _decode_once(text)
            elif phase == "after-title":
                if whitespace(text):
                    pass
                else:
                    body_seen = True
                    phase = "body-inferred"
                    body += _decode_once(
                        text[text.index(next(c for c in text if c not in SEPARATORS)) :]
                    )
            elif phase == "body-explicit":
                body += _decode_once(text)
            elif phase in {"body-inferred", "body-closed", "html-closed"}:
                if not whitespace(text):
                    return None
                if phase == "body-inferred":
                    body += _decode_once(text)
            cursor = opening
            if opening == len(source):
                break
        end = source.find(">", opening + 1)
        if end < 0:
            return None
        candidate = source[opening : end + 1]
        if candidate not in TAG_INFO:
            return None
        tag, closing = TAG_INFO[candidate]

        if phase == "html-closed":
            return None
        if tag == "html":
            if closing:
                if phase in {"before-title", "title"} or html_closed:
                    return None
                html_closed = True
                phase = "html-closed"
            else:
                if html_seen or phase != "before-title" or head_seen:
                    return None
                html_seen = True
        elif tag == "head":
            if closing:
                if phase != "after-title" or head_closed or body_seen:
                    return None
                head_closed = True
            else:
                if phase != "before-title" or head_seen:
                    return None
                head_seen = True
        elif tag == "title":
            if closing:
                if phase != "title":
                    return None
                phase = "after-title"
            else:
                if phase != "before-title":
                    return None
                phase = "title"
        elif tag == "body":
            if closing:
                if phase == "after-title":
                    body_seen = True  # empty inferred body
                elif phase not in {"body-explicit", "body-inferred"}:
                    return None
                phase = "body-closed"
                body_seen = True
            else:
                if phase != "after-title" or body_seen:
                    return None
                phase = "body-explicit"
                body_seen = True
        cursor = end + 1

    if phase == "title" or phase == "before-title":
        return None
    if phase == "after-title":
        return title, ""
    if phase == "body-inferred":
        return title, body
    if phase in {"body-explicit", "body-closed", "html-closed"}:
        return title, body
    return None


def _agrees(source: str) -> bool:
    expected = _model(source)
    try:
        observed = parse_html2_document_shell_1995(source)
    except ValueError:
        return expected is None
    return expected is not None and _tree(observed) == _expected_tree(*expected)


def test_shared_fixture_positive_and_negative_vectors() -> None:
    assert FIXTURE["format"] == "historical-web-html2-document-shell-v1"
    assert FIXTURE["profile"] == "html2-document-shell-1995"
    assert len(FIXTURE["positive"]) == 20
    assert len(FIXTURE["negative"]) == 35
    for vector in FIXTURE["positive"]:
        expected = _expected_tree(vector["title"], vector["body"])
        observed = parse_html2_document_shell_1995(vector["source"])
        assert _tree(observed) == expected, vector["id"]
        assert _model(vector["source"]) == (vector["title"], vector["body"]), vector[
            "id"
        ]
    for vector in FIXTURE["negative"]:
        assert _model(vector["source"]) is None, vector["id"]
        with pytest.raises(ValueError):
            parse_html2_document_shell_1995(vector["source"])
    for value in FIXTURE["type_errors"]:
        with pytest.raises(TypeError):
            parse_html2_document_shell_1995(value)  # type: ignore[arg-type]


def test_all_64_optional_shell_start_and_end_combinations_are_constructive() -> None:
    optional = (
        "html_start",
        "html_end",
        "head_start",
        "head_end",
        "body_start",
        "body_end",
    )
    for included in itertools.product((False, True), repeat=len(optional)):
        html_start, html_end, head_start, head_end, body_start, body_end = included
        source = "<HTML>" if html_start else ""
        source += "<HEAD>" if head_start else ""
        source += "<TITLE>T</TITLE>"
        source += "</HEAD>" if head_end else ""
        source += "<BODY>" if body_start else ""
        source += "B"
        source += "</BODY>" if body_end else ""
        source += "</HTML>" if html_end else ""
        assert _agrees(source), (dict(zip(optional, included, strict=True)), source)


def test_exhaustive_short_shell_token_sequences_match_independent_model() -> None:
    cases = 0
    for length in range(6):
        for word in itertools.product(WORDS, repeat=length):
            source = "".join(word)
            assert _agrees(source), f"word={word!r}"
            cases += 1
    assert cases == sum(len(WORDS) ** length for length in range(6))


def test_ver05_constructive_title_and_body_text_properties() -> None:
    atoms = [
        "a",
        "0",
        " ",
        "\t",
        "\n",
        "\r",
        "\r\n",
        "é",
        "&lt;",
        "&amp;lt;",
        "&unknown;",
    ]
    fragments = gen_list(gen_choice(atoms), 0, 8).map("".join)
    texts = gen_list(fragments, 0, 2)

    def preserves(parts: list[str]) -> bool:
        title = parts[0] if parts else ""
        body = parts[1] if len(parts) > 1 else ""
        source = f"<TITLE>{title}</TITLE><BODY>{body}</BODY>"
        expected = (
            _decode_once(title.replace("\r\n", "\n")),
            _decode_once(body.replace("\r\n", "\n")),
        )
        try:
            return _tree(parse_html2_document_shell_1995(source)) == _expected_tree(
                *expected
            )
        except ValueError:
            return False

    verdict = check_property(
        0x1995_2801, texts, preserves, PbtOptions(num_tests=768, ci=False)
    )
    assert verdict.passed, verdict.message
    assert verdict.cases_run == 768


def _fuzz_tokens(data: bytes) -> None:
    source = "".join(WORDS[byte % len(WORDS)] for byte in data)
    expected = _model(source)
    try:
        actual = parse_html2_document_shell_1995(source)
    except ValueError:
        assert expected is None
    else:
        assert expected is not None and _tree(actual) == _expected_tree(*expected)


def test_ver06_grammar_guided_bounded_fuzz_command() -> None:
    report = fuzz_function(
        _fuzz_tokens,
        [b"\x04", b"\x04x\x05x", b"\x00\x04x\x05\x01", b"\x04\x05\x06x\x07"],
        FuzzOptions(max_iterations=2_048, seed=0x1995_2802, max_input_len=48),
    )
    assert report.iterations == 2_048 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier in {"sys.monitoring", "sys.settrace"}
    assert report.total_edges > 0


def _fuzz_raw_bytes(data: bytes) -> None:
    source = data.decode("utf-8", errors="surrogateescape")
    expected = _model(source)
    try:
        nodes = parse_html2_document_shell_1995(source)
    except ValueError:
        assert expected is None
    else:
        assert expected is not None and _tree(nodes) == _expected_tree(*expected)


def test_ver06_raw_source_bounded_fuzz_command() -> None:
    report = fuzz_function(
        _fuzz_raw_bytes,
        [
            b"<TITLE>x</TITLE>",
            b"<HTML><HEAD><TITLE>T</TITLE></HEAD><BODY>B</BODY></HTML>",
            b"<TITLE>\xff</TITLE>",
            b"<!-- <TITLE>x</TITLE> -->",
        ],
        FuzzOptions(max_iterations=2_048, seed=0x1995_2803, max_input_len=96),
    )
    assert report.iterations == 2_048 and report.is_clean
    assert not report.crashes and not report.timeouts and not report.ooms
    assert report.coverage_tier in {"sys.monitoring", "sys.settrace"}
    assert report.total_edges > 0


def test_hostile_input_types_and_str_subclass_normalization() -> None:
    class Spoofed:
        @property
        def __class__(self) -> type[object]:
            raise AssertionError("must inspect actual type only")

    class HostileString(str):
        def replace(self, *_args: object, **_kwargs: object) -> str:
            raise AssertionError("must bypass overridden replace")

    with pytest.raises(TypeError):
        parse_html2_document_shell_1995(Spoofed())  # type: ignore[arg-type]
    assert _tree(
        parse_html2_document_shell_1995(HostileString("<TITLE>a\r\nb</TITLE>"))
    ) == _expected_tree("a\nb", "")


def test_long_flat_text_is_accepted_with_required_title_and_bounded_shape() -> None:
    title = "t" * 100_000
    body = "b" * 100_000
    nodes = parse_html2_document_shell_1995(
        f"<TITLE>{title}</TITLE><BODY>{body}</BODY>"
    )
    expected = _expected_tree(title, body)
    assert _tree(nodes) == expected
