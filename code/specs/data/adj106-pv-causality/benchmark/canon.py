#!/usr/bin/env python3
"""canon.py -- the one deterministic XML -> UTF-8 text canonicalization.

Adapted from ADJ105 phase 0 (code/specs/data/adj105-chest-pain-head-to-head/canon.py);
the rules are unchanged except that a DTD ``<!ENTITY`` declaration is rejected before
parsing (entity-expansion hardening).

Every byte range in MANIFEST.json indexes into the output of ``canonicalize``
encoded as UTF-8.  The rules are deliberately few so a reader can re-implement
them in ten minutes:

1.  Parse the JATS XML (Europe PMC ``fullTextXML``) with ``xml.etree``.
2.  Walk ``<front>`` article-title and abstract, then ``<body>`` in document order.
    ``<back>`` (references, acknowledgements), ``<table-wrap>``, ``<fig>``,
    ``<xref>`` text, ``<ref-list>`` and ``<supplementary-material>`` are skipped:
    references and figure legends are not "the case".
3.  Headings: ``## `` for top-level sections, ``### `` and deeper for nested ones
    (abstract sub-sections are nested, so "## Abstract" stays in force until
    the next top-level heading).  Block elements (``sec`` titles, ``p``, ``title``, ``list-item``, ``abstract``)
    each become their own paragraph; paragraphs are joined by ``"\\n"``.
    Section titles are emitted as a line ``"## <title>"`` so the structure
    (Case Presentation, Outcome...) stays visible to the curator.
4.  Inside a paragraph all tags are stripped, text and tails are concatenated,
    xref citation markers like "[1]" are dropped, and every run of Unicode
    whitespace becomes one ASCII space; leading/trailing space is stripped.
5.  Unicode is NFC-normalized.  Empty paragraphs are dropped.

Sections are labelled so that curation can say "article title / abstract are
NOT shown to the arms".  The first line is ``# <article title>``, the abstract
follows under ``## Abstract``.  The presentation text never includes either.
"""

from __future__ import annotations

import re
import unicodedata
import xml.etree.ElementTree as ET

SKIP_TAGS = {
    "table-wrap", "fig", "ref-list", "supplementary-material", "back", "xref",
    "label", "graphic", "inline-graphic", "media", "disp-formula", "alt-text",
}
BLOCK_TAGS = {"p", "list-item", "title", "caption"}
_WS = re.compile(r"\s+")


def _inline_text(el: ET.Element) -> str:
    """Concatenate all text under ``el`` (skipping SKIP_TAGS but keeping tails)."""
    parts: list[str] = []

    def walk(e: ET.Element) -> None:
        if e.tag not in SKIP_TAGS:
            if e.text:
                parts.append(e.text)
            for ch in e:
                walk(ch)
        if e.tail and e is not el:
            parts.append(e.tail)

    walk(el)
    return _WS.sub(" ", "".join(parts)).strip()


def _blocks(el: ET.Element, out: list[str], depth: int = 0) -> None:
    if el.tag in SKIP_TAGS:
        return
    if el.tag == "sec":
        t = el.find("title")
        if t is not None:
            txt = _inline_text(t)
            if txt:
                # top-level body sections are "## ", nested ones "### ", "#### ", ...
                out.append("#" * (2 + depth) + " " + txt)
        for ch in el:
            if ch.tag != "title":
                _blocks(ch, out, depth + 1)
        return
    if el.tag in ("p", "list-item"):
        # list-items contain <p>; avoid duplicating by only taking leaf-ish text
        if el.tag == "list-item" and el.find("p") is not None:
            for ch in el:
                _blocks(ch, out, depth)
            return
        txt = _inline_text(el)
        if txt:
            out.append(txt)
        return
    for ch in el:
        _blocks(ch, out, depth)


def reject_entities(xml_bytes: bytes) -> None:
    """Refuse any document that declares an entity (billion-laughs / XXE hardening)."""
    if b"<!ENTITY" in xml_bytes:
        raise ValueError("XML declares <!ENTITY; refusing to parse")


def canonicalize(xml_bytes: bytes) -> str:
    reject_entities(xml_bytes)
    root = ET.fromstring(xml_bytes)
    lines: list[str] = []
    title = root.find(".//front//article-title")
    if title is not None:
        lines.append("# " + _inline_text(title))
    for ab in root.findall(".//front//abstract"):
        lines.append("## Abstract")
        for ch in ab:
            _blocks(ch, lines, 1)  # sections inside the abstract are sub-headings
    body = root.find(".//body")
    if body is not None:
        _blocks(body, lines, 0)
    text = "\n".join(x for x in lines if x.strip())
    return unicodedata.normalize("NFC", text)


def join_ranges(raw: bytes, ranges: list[list[int]]) -> str:
    """Concatenate byte ranges of the canonical text, separated by one space."""
    return " ".join(raw[a:b].decode("utf-8") for a, b in ranges)


def license_of(xml_bytes: bytes) -> str | None:
    """Licence URL/text as declared in the XML, if any."""
    reject_entities(xml_bytes)
    root = ET.fromstring(xml_bytes)
    for lic in root.iter("license"):
        href = lic.get("{http://www.w3.org/1999/xlink}href")
        if href:
            return href
        t = _inline_text(lic)
        if t:
            return t
    return None


if __name__ == "__main__":
    import sys

    sys.stdout.write(canonicalize(open(sys.argv[1], "rb").read()))
