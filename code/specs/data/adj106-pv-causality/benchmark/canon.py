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

import pyexpat
import re
import unicodedata
import xml.etree.ElementTree as ET


def _expat_version() -> tuple[int, ...]:
    m = re.search(r"(\d+)\.(\d+)\.(\d+)", pyexpat.EXPAT_VERSION)
    return tuple(int(x) for x in m.groups()) if m else (0, 0, 0)


# Expat 2.4.1 added the billion-laughs amplification limits and fixed several memory
# bugs; older parsers are not safe on hostile input even after our own checks.
if _expat_version() < (2, 4, 1):
    raise ImportError(
        f"canon.py needs pyexpat/Expat >= 2.4.1 (found {pyexpat.EXPAT_VERSION!r}); "
        "upgrade Python or libexpat before parsing downloaded XML")

PMCID_RE = re.compile(r"PMC[0-9]{1,10}")


class UnparseableDocument(ValueError):
    """A document we refuse or cannot parse (hostile, malformed, or absurdly nested)."""


def checked_pmcid(pmcid: object) -> str:
    """Return *pmcid* unchanged if it is exactly ``PMC`` + 1-10 digits, else raise.

    A PMCID ends up in URLs and file names, so nothing like ``../x`` may pass.
    """
    if not isinstance(pmcid, str) or not PMCID_RE.fullmatch(pmcid):
        raise ValueError(f"malformed PMCID: {pmcid!r}")
    return pmcid


def checked_ranges(ranges: object, raw: bytes, what: str = "ranges") -> list[list[int]]:
    """Strictly validate byte ranges into *raw* (the canonical text as UTF-8).

    A non-empty list of ``[a, b]`` lists whose entries are real ``int`` objects (not bool,
    not float), with ``0 <= a < b <= len(raw)`` and both ends on UTF-8 character
    boundaries.  An empty list is rejected on purpose: sha256 of the empty string would
    otherwise let a manifest "verify" without citing anything.
    """
    n = len(raw)
    if not isinstance(ranges, list) or not ranges:
        raise ValueError(f"{what}: must be a non-empty list")
    for r in ranges:
        if not isinstance(r, list) or len(r) != 2:
            raise ValueError(f"{what}: range must be a 2-item list: {r!r}")
        a, b = r
        if type(a) is not int or type(b) is not int:
            raise ValueError(f"{what}: offsets must be int: {r!r}")
        if not 0 <= a < b <= n:
            raise ValueError(f"{what}: range out of bounds: {r!r}")
        if (a < n and raw[a] & 0xC0 == 0x80) or (b < n and raw[b] & 0xC0 == 0x80):
            raise ValueError(f"{what}: range splits a UTF-8 character: {r!r}")
    return ranges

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
    """Refuse hostile-looking documents before any parser sees them.

    Rejected: UTF-16/UTF-32 byte-order marks (the ASCII ``<!ENTITY`` test below would be
    blind to a wide-character encoding), any NUL byte, a document that does not start with
    ``<`` (after an optional UTF-8 BOM and leading ASCII whitespace), and any ``<!ENTITY`` declaration in any letter case.
    """
    if xml_bytes.startswith((b"\xff\xfe", b"\xfe\xff", b"\x00\x00\xfe\xff")):
        raise UnparseableDocument("UTF-16/UTF-32 byte-order mark; refusing to parse")
    if b"\x00" in xml_bytes:
        raise UnparseableDocument("NUL byte in document; refusing to parse")
    head = xml_bytes[3:] if xml_bytes.startswith(b"\xef\xbb\xbf") else xml_bytes
    # Europe PMC serves "\n<!DOCTYPE ..." for about half of all articles, so leading ASCII
    # whitespace (legal before the XML declaration's root in practice) is allowed.
    if not head.lstrip(b" \t\r\n").startswith(b"<"):
        raise UnparseableDocument("document does not start with '<'; refusing to parse")
    if b"<!entity" in xml_bytes.lower():
        raise UnparseableDocument("XML declares <!ENTITY; refusing to parse")


def _parse(xml_bytes: bytes) -> ET.Element:
    reject_entities(xml_bytes)
    try:
        return ET.fromstring(xml_bytes)
    except ET.ParseError as e:
        raise UnparseableDocument(f"XML parse error: {e}") from e


def canonicalize(xml_bytes: bytes) -> str:
    """Canonical text of a JATS document; raises UnparseableDocument if it cannot be read."""
    try:
        return _canonicalize(xml_bytes)
    except RecursionError as e:  # absurdly deep nesting: a per-document failure, not a crash
        raise UnparseableDocument("document nested too deeply") from e


def _canonicalize(xml_bytes: bytes) -> str:
    root = _parse(xml_bytes)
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
    root = _parse(xml_bytes)
    try:
        for lic in root.iter("license"):
            href = lic.get("{http://www.w3.org/1999/xlink}href")
            if href:
                return href
            t = _inline_text(lic)
            if t:
                return t
    except RecursionError as e:
        raise UnparseableDocument("document nested too deeply") from e
    return None


if __name__ == "__main__":
    import sys

    sys.stdout.write(canonicalize(open(sys.argv[1], "rb").read()))
