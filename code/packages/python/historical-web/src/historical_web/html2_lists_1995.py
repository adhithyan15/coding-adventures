"""A strict text-only OL/UL list slice of HTML 2.0 (RFC 1866)."""

from __future__ import annotations

from .html_tags_1992 import Element, Node
from .html_tags_1992 import _decode as _decode_archived_text

_OUTSIDE_SPACE = frozenset(" \t\n\r\f")


def _simple_list_tag_at(source: str, start: int) -> tuple[str, bool, int] | None:
    """Recognize only the six list tags, with no attributes or tag whitespace."""
    for spelling, tag, closing in (
        ("<UL>", "ul", False),
        ("</UL>", "ul", True),
        ("<OL>", "ol", False),
        ("</OL>", "ol", True),
        ("<LI>", "li", False),
        ("</LI>", "li", True),
    ):
        end = start + len(spelling)
        if end <= len(source):
            candidate = source[start:end]
            if candidate.isascii() and candidate.lower() == spelling.lower():
                return tag, closing, end
    return None


def _separator_only(text: str) -> bool:
    """Return whether text is only the profile's ASCII separator whitespace."""
    return all(character in _OUTSIDE_SPACE for character in text)


def parse_html2_lists_1995(source: str) -> list[Node]:
    """Parse one strict HTML 2.0 OL or UL list with text-only LI contents.

    An LI end tag may be omitted: the next LI start or matching list end
    closes it. The list's own matching end tag is required. Unsupported
    elements are rejected rather than guessed at as general SGML or HTML.
    """
    if not issubclass(type(source), str):
        raise TypeError("source must be a str")

    source = str.replace(source, "\r\n", "\n")
    root: Element | None = None
    active_item: Element | None = None
    root_closed = False
    cursor = 0

    while cursor < len(source):
        opening = source.find("<", cursor)
        if opening < 0:
            opening = len(source)

        text = source[cursor:opening]
        if text:
            if active_item is None:
                if not _separator_only(text):
                    raise ValueError("text outside a list item is unsupported")
            else:
                decoded = _decode_archived_text(text)
                active_item.children.append(decoded)

        if opening == len(source):
            break

        parsed = _simple_list_tag_at(source, opening)
        if parsed is None:
            raise ValueError(f"unsupported markup at character {opening}")
        tag, closing, cursor = parsed

        if root is None:
            if closing or tag not in ("ul", "ol"):
                raise ValueError("one root UL or OL list is required")
            root = Element(tag)
            continue

        if root_closed:
            raise ValueError("only one root list is supported")

        if tag in ("ul", "ol"):
            if not closing:
                raise ValueError("nested or multiple lists are unsupported")
            if tag != root.tag:
                raise ValueError(
                    f"expected </{root.tag.upper()}>, got </{tag.upper()}>"
                )
            if not root.children:
                raise ValueError("a list must contain at least one LI")
            active_item = None  # The optional LI end is implied by list end.
            root_closed = True
            continue

        if closing:
            if active_item is None:
                raise ValueError("unmatched </LI>")
            active_item = None
            continue

        item = Element("li")
        root.children.append(item)
        active_item = item  # A new LI implicitly ends its predecessor.

    if root is None:
        raise ValueError("one root UL or OL list is required")
    if not root_closed:
        raise ValueError(f"<{root.tag.upper()}> requires an explicit closing tag")
    return [root]
