"""A text-only HTML 2.0 document shell with SGML-era tag omission."""

from __future__ import annotations

from .html_tags_1992 import Element, Node
from .html_tags_1992 import _decode as _decode_archived_text

_SPACE = frozenset(" \t\n\r\f")
_TAGS = (
    ("<HTML>", "html", False),
    ("</HTML>", "html", True),
    ("<HEAD>", "head", False),
    ("</HEAD>", "head", True),
    ("<TITLE>", "title", False),
    ("</TITLE>", "title", True),
    ("<BODY>", "body", False),
    ("</BODY>", "body", True),
)


def _shell_tag_at(source: str, start: int) -> tuple[str, bool, int] | None:
    """Recognize one exact shell tag with ASCII case-insensitive spelling."""
    for spelling, tag, closing in _TAGS:
        end = start + len(spelling)
        if end <= len(source):
            candidate = source[start:end]
            if candidate.isascii() and candidate.lower() == spelling.lower():
                return tag, closing, end
    return None


def _only_boundary_space(text: str) -> bool:
    return all(character in _SPACE for character in text)


def parse_html2_document_shell_1995(source: str) -> list[Node]:
    """Parse one HTML/HEAD/TITLE/BODY shell using HWEB28's narrow profile.

    HTML, HEAD, and BODY tags may be inferred. TITLE's start and end tags are
    required. Text is limited to TITLE and BODY, with archived entities
    decoded once and decoded angle brackets left as text.
    """
    if not issubclass(type(source), str):
        raise TypeError("source must be a str")

    source = str.replace(source, "\r\n", "\n")
    state = "before-title"
    html_start_allowed = True
    head_started = False
    head_ended = False
    title_text = ""
    body_text = ""
    cursor = 0

    while cursor < len(source):
        opening = source.find("<", cursor)
        if opening < 0:
            opening = len(source)

        text = source[cursor:opening]
        if text:
            if state == "in-title":
                title_text = _decode_archived_text(text)
            elif state == "in-body":
                body_text = _decode_archived_text(text)
            elif state == "after-title":
                first_body_character = next(
                    (i for i, character in enumerate(text) if character not in _SPACE),
                    None,
                )
                if first_body_character is not None:
                    state = "in-body"
                    body_text = _decode_archived_text(text[first_body_character:])
            elif not _only_boundary_space(text):
                raise ValueError("text is only allowed inside TITLE or BODY")

        if opening == len(source):
            break

        parsed = _shell_tag_at(source, opening)
        if parsed is None:
            raise ValueError(f"unsupported markup at character {opening}")
        tag, closing, cursor = parsed

        if tag in ("html", "body") and closing:
            allowed_states = ("after-title", "in-body", "after-body")
            if tag == "body":
                allowed_states = ("after-title", "in-body")
            if state not in allowed_states:
                raise ValueError(f"unmatched {tag.upper()} end")
            state = "closed" if tag == "html" else "after-body"
        elif tag == "html":
            if state != "before-title" or not html_start_allowed:
                raise ValueError("HTML start must be the first shell tag")
            html_start_allowed = False
        elif tag == "head":
            if closing:
                if state != "after-title" or head_ended:
                    raise ValueError("HEAD cannot end in this position")
                head_ended = True
            else:
                if state != "before-title" or head_started:
                    raise ValueError("HEAD start must precede the required TITLE")
                head_started = True
                html_start_allowed = False
        elif tag == "title":
            if closing:
                if state != "in-title":
                    raise ValueError("unmatched TITLE end")
                state = "after-title"
            else:
                if state != "before-title":
                    raise ValueError("TITLE must occur once before BODY")
                state = "in-title"
        else:
            if state != "after-title":
                raise ValueError("BODY must follow the required TITLE")
            state = "in-body"

    if state == "in-title" or state == "before-title":
        raise ValueError("one complete TITLE element is required")

    title = Element("title", children=[title_text] if title_text else [])
    head = Element("head", children=[title])
    body = Element("body", children=[body_text] if body_text else [])
    html = Element("html", children=[head, body])
    return [html]
