"""canon_tables.py -- ADJ105's canonicalization, extended to keep table rows.

``canon.py`` (copied byte-for-byte from ADJ105, sha256 recorded in DATASET.md) skips
``<table-wrap>`` because figure/table legends are not "the case" for a chest-pain
benchmark.  A Naranjo table *is* the evidence here, so this module reuses canon.py's
helpers and changes exactly one rule:

    a ``<table-wrap>`` becomes a line ``Table: <caption>`` followed by one line per
    ``<tr>``: its ``<th>``/``<td>`` cell texts (whitespace-collapsed) joined by `` | ``.

A second change: tables stored in ``<floats-group>`` (outside ``<body>``) are appended after
the body, since a large share of PMC articles keep their tables there.

Everything else (heading marks, paragraph joining, NFC, skipped back matter) is canon.py's.
Every byte range stored in a ``real_naranjo`` record indexes into the UTF-8 encoding of the
output of :func:`canonicalize`.  Table cell text is read with the same ``_inline_text``,
so superscripts and xrefs are handled exactly as in canon.py.
"""

from __future__ import annotations

import unicodedata
import xml.etree.ElementTree as ET

import canon

_SKIP = canon.SKIP_TAGS - {"table-wrap"}


def _table_lines(tw: ET.Element) -> list[str]:
    lines = []
    cap = tw.find("caption")
    if cap is not None:
        t = canon._inline_text(cap)
        if t:
            lines.append("Table: " + t)
    for tr in tw.iter("tr"):
        cells = [canon._inline_text(c) for c in tr if c.tag in ("td", "th")]
        if any(cells):
            lines.append(" | ".join(cells))
    return lines


def _blocks(el: ET.Element, out: list[str], depth: int = 0) -> None:
    if el.tag in _SKIP:
        return
    if el.tag == "table-wrap":
        out.extend(_table_lines(el))
        return
    if el.tag == "sec":
        t = el.find("title")
        if t is not None:
            txt = canon._inline_text(t)
            if txt:
                out.append("#" * (2 + depth) + " " + txt)
        for ch in el:
            if ch.tag != "title":
                _blocks(ch, out, depth + 1)
        return
    if el.tag in ("p", "list-item"):
        if el.tag == "list-item" and el.find("p") is not None:
            for ch in el:
                _blocks(ch, out, depth)
            return
        # a <p> may contain a <table-wrap>; emit the paragraph text, then the table rows
        txt = canon._inline_text(el)
        if txt:
            out.append(txt)
        for tw in el.iter("table-wrap"):
            out.extend(_table_lines(tw))
        return
    for ch in el:
        _blocks(ch, out, depth)


def canonicalize(xml_bytes: bytes) -> str:
    root = ET.fromstring(xml_bytes)
    lines: list[str] = []
    title = root.find(".//front//article-title")
    if title is not None:
        lines.append("# " + canon._inline_text(title))
    for ab in root.findall(".//front//abstract"):
        lines.append("## Abstract")
        for ch in ab:
            _blocks(ch, lines, 1)
    body = root.find(".//body")
    if body is not None:
        _blocks(body, lines, 0)
    # PMC XML often parks tables in <floats-group>, outside <body>; they follow the body.
    for fg in root.iter("floats-group"):
        for ch in fg:
            _blocks(ch, lines, 1)
    return unicodedata.normalize("NFC", "\n".join(x for x in lines if x.strip()))
