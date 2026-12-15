#!/usr/bin/env python3
"""Screen ADJ standard-library ``source`` spans for contiguity against pinned bytes.

What a "span" is
----------------
Every table, rule or relation in ``code/specs/data/adj-facts-stdlib/**/*.adj``
may carry ``source "<quoted text>"`` annotations: the words of a cited page
that justify a row.  The library's promise is that each quoted span is a
*verbatim, contiguous* run of the page it cites (its ``locator``).  This tool
tests that promise, offline, against bytes that are committed to the repo.

The judgement, in one picture::

    page text (extracted)   ... The three main types of high clouds are cirrus, cirrostratus ...
    span                                                              cirrus, cirrostratus
                                                                      ^^^^^^^^^^^^^^^^^^^^ found as one run  -> PASS
    span                                                              cirrus and cirrostratus
                                                                      ^^^^^^^^^^^^^^^^^^^^^^^ no such run   -> FAIL

Why this file exists (issues #14444, #14752)
--------------------------------------------
The same checks used to live in a session scratchpad; changelogs cited figures
nobody could reproduce, and each guard below was *earned by a real failure*:

* **Vacuous scan.**  A sweep launched from the wrong directory found no files,
  printed ``NOT CONTIGUOUS: 0`` and exited 0.  Guard: refuse to report if fewer
  than ``--min-libraries`` libraries carrying spans were scanned.
* **Escaped quotes.**  An extractor that took "everything up to the first ``"``"
  truncated 17 spans containing ``\\"``.  Guard: the span lexer is escape-aware
  and a control pair (terminated vs unterminated escaped quote) must differ.
* **Inline tags as breaks (#14752).**  Replacing *every* tag with a newline turns
  ``<span>cirrus</span>, `` into ``cirrus , `` -- a string the page never
  contains.  Guard: only *block* tags break lines; inline tags vanish; a control
  pair (inline split must pass, block split must fail) must differ.

The last point is the general rule from lessons.d: a filter proven only on a
quiet input has not been observed working.  Every run therefore executes
:func:`run_control_arms` first -- known-positive *and* known-negative inputs
through the same code path -- and refuses to print a verdict unless they differ.

Statuses (every span gets exactly one)
--------------------------------------
``contiguous_exact``       span is a byte-for-byte substring of the extracted text
``contiguous_whitespace``  found only after collapsing whitespace runs (NBSP included)
``contiguous_elided``      span has ``...``/``…`` gaps; every segment is found, in order
``non_contiguous``         screened and NOT found: a finding
``unscreened_no_locator``  no ``locator`` is in scope for the span
``unscreened_no_bytes``    locator has no pinned bytes in the repo
``unscreened_bad_bytes``   pinned bytes fail their hash, are undecodable or of an
                           unsupported media type

Only the first three count as passing.  ``unscreened_*`` is NEVER a pass
(CLAUDE.md rule 19: an unresolved analysis is not a clean pass).

What this does NOT check
------------------------
* that the span *supports* the row it annotates (that is judgement, not bytes);
* that the pinned bytes are what the live page currently says;
* semantic equivalence: no case folding, no Unicode normalisation, no
  stemming -- a span differing by a curly quote is non-contiguous;
* spans that cross table cells or list items (block tags break lines, so a
  span stitched from two cells is reported non-contiguous; whether a table row
  is a verbatim span is an open owner question in #13934);
* JavaScript-rendered content, PDFs or images (reported unsupported).

Inputs, output, exit codes
--------------------------
Inputs are read-only: ``.adj`` files under ``--root``, fetch receipts and raw
bodies in the provenance CAS (every body re-hashed), and optionally a
``--snapshot-map`` JSON ``{locator: path}`` for bytes kept outside the repo.
Output is a text summary or ``--format json`` on stdout.  Exit codes, checked in
this order (the first that applies wins):

* 7 = usage error (bad ``--snapshot-map``: unreadable, not a JSON object, or a
  non-string value);
* 2 = refused (guard tripped: too few libraries, no spans, or control arms agree);
* 3 = some ``.adj`` file could not be lexed (verdict would be incomplete);
* 5 = the CAS rejected a pin (missing body, hash mismatch, malformed digest,
  conflicting receipts): possible tampering, so no clean pass;
* 1 = a span is non-contiguous (a finding);
* 4 = nothing could be screened (no verdict -- all spans unscreened);
* 6 = screened, but below ``--min-screened`` (default 1) or more than
  ``--max-unscreened-fraction`` (default 0.5) of spans are unscreened;
* 0 = the thresholds are met and no span failed.
"""

from __future__ import annotations

import argparse
import codecs
import hashlib
import json
import re
import sys
from collections import Counter
from collections.abc import Iterable, Mapping
from dataclasses import dataclass, field
from html.parser import HTMLParser
from pathlib import Path
from typing import Any, Protocol

FACTS_DIR = Path("code/specs/data/adj-facts-stdlib")
CAS_DIR = Path("code/specs/data/adj-stdlib-provenance/cas")
DEFAULT_MIN_LIBRARIES = 200

PASS_STATUSES = ("contiguous_exact", "contiguous_whitespace", "contiguous_elided")
UNSCREENED_STATUSES = (
    "unscreened_no_locator",
    "unscreened_no_bytes",
    "unscreened_bad_bytes",
)
ALL_STATUSES = (*PASS_STATUSES, "non_contiguous", *UNSCREENED_STATUSES)

# ---------------------------------------------------------------------------
# Part 1: reading spans out of ``.adj`` text
# ---------------------------------------------------------------------------
#
# We lex rather than regex.  A regex such as ``source "([^"]*)"`` stops at the
# first quote, so a span like ``source "the \"abs\" muscle"`` is truncated.  The
# lexer below knows the four things that matter: ``%`` comments, ``"`` strings
# with backslash escapes, ``"""`` strings, and ``{`` / ``}`` nesting.


class AdjLexError(ValueError):
    """The file cannot be tokenised, so no honest verdict exists for it."""


@dataclass(frozen=True)
class Token:
    kind: str  # "ident", "string", "open", "close"
    value: str
    line: int


def unquote(raw: str) -> str:
    """Interpret escapes exactly as the ADJ adapter does for provenance strings.

    ``\\"``, ``\\\\``, ``\\n`` and ``\\t`` are decoded; any other escape is kept
    verbatim (backslash included) so a citation is never silently mutated.
    """
    out: list[str] = []
    chars = iter(raw)
    for ch in chars:
        if ch != "\\":
            out.append(ch)
            continue
        esc = next(chars, None)
        if esc is None:
            out.append("\\")
        elif esc in '"\\':
            out.append(esc)
        elif esc == "n":
            out.append("\n")
        elif esc == "t":
            out.append("\t")
        else:
            out.append("\\" + esc)
    return "".join(out)


def tokenize(text: str) -> list[Token]:
    """Tokenise ADJ text into identifiers, strings and braces (all else dropped)."""
    tokens: list[Token] = []
    i, n, line = 0, len(text), 1
    while i < n:
        ch = text[i]
        if ch == "\n":
            line += 1
            i += 1
        elif ch == "%":  # comment to end of line
            while i < n and text[i] != "\n":
                i += 1
        elif ch == '"':
            start, start_line = i, line
            if text.startswith('"""', i):
                end = text.find('"""', i + 3)
                if end < 0:
                    raise AdjLexError(
                        f"unterminated triple-quoted string at line {line}"
                    )
                value = text[i + 3 : end]
                i = end + 3
            else:
                j = i + 1
                while j < n and text[j] != '"':
                    j += 2 if text[j] == "\\" else 1
                if j >= n:
                    raise AdjLexError(f"unterminated string at line {line}")
                value = unquote(text[i + 1 : j])
                i = j + 1
            tokens.append(Token("string", value, start_line))
            line += text.count("\n", start, i)  # strings may span lines
        elif ch.isalpha() or ch == "_":
            j = i
            while j < n and (text[j].isalnum() or text[j] == "_"):
                j += 1
            tokens.append(Token("ident", text[i:j], line))
            i = j
        elif ch == "{":
            tokens.append(Token("open", ch, line))
            i += 1
        elif ch == "}":
            tokens.append(Token("close", ch, line))
            i += 1
        else:
            i += 1
    return tokens


@dataclass
class Span:
    """One quoted ``source`` value and the locators in scope for it."""

    library: str
    line: int
    text: str
    locators: tuple[str, ...] = ()


@dataclass
class _Frame:
    locators: list[str] = field(default_factory=list)
    own: list[tuple[int, str]] = field(default_factory=list)
    inherited: list[tuple[int, str]] = field(default_factory=list)


def extract_spans(library: str, text: str) -> list[Span]:
    """Return every ``source "..."`` span with the ``locator`` that governs it.

    A span is governed by the ``locator`` of the nearest enclosing ``{ }`` block
    that has one: a row's own locator wins; otherwise its table's.  A block with
    several locators governs its spans with all of them (a span passes if it is
    found in any).  Spans with no locator in any enclosing block are returned
    with ``locators == ()``.
    """
    tokens = tokenize(text)
    spans: list[Span] = []
    stack: list[_Frame] = [_Frame()]  # frame 0 is file level

    def settle(frame: _Frame) -> list[tuple[int, str]]:
        pending = frame.own + frame.inherited
        if frame.locators:
            locs = tuple(frame.locators)
            spans.extend(Span(library, ln, t, locs) for ln, t in pending)
            return []
        return pending

    for idx, tok in enumerate(tokens):
        if tok.kind == "open":
            stack.append(_Frame())
        elif tok.kind == "close":
            if len(stack) == 1:
                raise AdjLexError(f"unbalanced '}}' at line {tok.line}")
            closed = stack.pop()
            stack[-1].inherited.extend(settle(closed))
        elif (
            tok.kind == "ident"
            and tok.value in ("source", "locator")
            and idx + 1 < len(tokens)
            and tokens[idx + 1].kind == "string"
        ):
            nxt = tokens[idx + 1]
            if tok.value == "source":
                stack[-1].own.append((nxt.line, nxt.value))
            else:
                stack[-1].locators.append(nxt.value)
    if len(stack) != 1:
        raise AdjLexError("unbalanced '{' at end of file")
    spans.extend(Span(library, ln, t, ()) for ln, t in settle(stack[0]))
    spans.sort(key=lambda s: s.line)
    return spans


# ---------------------------------------------------------------------------
# Part 2: turning pinned page bytes into the text a reader sees
# ---------------------------------------------------------------------------
#
# Block tags end a line; inline tags are invisible.  (#14752: treating every
# tag as a break manufactures "cirrus , " out of "<span>cirrus</span>, ".)

BLOCK_TAGS = frozenset(
    {
        *("address", "article", "aside", "blockquote", "body", "br", "caption"),
        *("dd", "details", "dialog", "div", "dl", "dt", "fieldset", "figcaption"),
        *("figure", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "header"),
        *("hr", "html", "li", "main", "nav", "ol", "p", "pre", "section", "summary"),
        *("table", "tbody", "td", "tfoot", "th", "thead", "title", "tr", "ul"),
    }
)
SKIP_TAGS = frozenset({"script", "style", "noscript", "template"})


class _TextExtractor(HTMLParser):
    def __init__(self) -> None:
        super().__init__(convert_charrefs=True)
        self.parts: list[str] = []
        self._skip = 0

    def handle_starttag(self, tag: str, attrs: Any) -> None:
        if tag in SKIP_TAGS:
            self._skip += 1
        elif tag in BLOCK_TAGS:
            self.parts.append("\n")

    def handle_startendtag(self, tag: str, attrs: Any) -> None:
        # ``<script/>`` has no end tag to close a skip region, so it must not
        # open one (it would silently drop the rest of the page).
        if tag in BLOCK_TAGS and tag not in SKIP_TAGS:
            self.parts.append("\n")

    def handle_endtag(self, tag: str) -> None:
        if tag in SKIP_TAGS:
            self._skip = max(0, self._skip - 1)
        elif tag in BLOCK_TAGS:
            self.parts.append("\n")

    def handle_data(self, data: str) -> None:
        if not self._skip:
            self.parts.append(data)


def html_to_text(markup: str) -> str:
    """Visible text of ``markup``: inline tags concatenate, block tags break."""
    parser = _TextExtractor()
    parser.feed(markup)
    parser.close()
    return "".join(parser.parts)


def collapse(text: str) -> str:
    """Collapse every whitespace run (NBSP, newlines, tabs) to one space."""
    return " ".join(text.split())


@dataclass(frozen=True)
class PinnedSource:
    """Bytes the repo pins for a locator, plus where they came from."""

    data: bytes
    media_type: str
    origin: str


class SourceStore(Protocol):
    """Anything that can name the pinned bytes for a locator (or say there are none)."""

    def lookup(self, locator: str) -> PinnedSource | None: ...


class UnusableSource(Exception):
    """Pinned bytes exist but cannot be turned into text."""


MAX_BODY_BYTES = 16 * 1024 * 1024


def source_text(pinned: PinnedSource, max_bytes: int = MAX_BODY_BYTES) -> str:
    if len(pinned.data) > max_bytes:
        raise UnusableSource(
            f"body is {len(pinned.data)} bytes, over the {max_bytes} cap"
        )
    media = pinned.media_type.lower()
    charset = "utf-8"
    match = re.search(r"charset\s*=\s*\"?([\w.:-]+)", media)
    if match:
        charset = match.group(1)
    is_html = "html" in media or "xml" in media
    if not (is_html or media.startswith("text/")):
        raise UnusableSource(f"unsupported media type {pinned.media_type!r}")
    try:
        codecs.lookup(charset)
        decoded = pinned.data.decode(charset)
    except (LookupError, UnicodeDecodeError) as exc:
        raise UnusableSource(f"cannot decode as {charset}: {exc}") from exc
    return html_to_text(decoded) if is_html else decoded


# ---------------------------------------------------------------------------
# Part 3: the judgement
# ---------------------------------------------------------------------------

_ELISION = re.compile(r"\s*(?:\.\.\.|…)\s*")


def judge_text(span: str, page: str, flat_page: str | None = None) -> str:
    """Classify ``span`` against extracted ``page`` text (a pass or non_contiguous)."""
    if span and span in page:
        return "contiguous_exact"
    if flat_page is None:
        flat_page = collapse(page)
    flat_span = collapse(span)
    if flat_span and flat_span in flat_page:
        return "contiguous_whitespace"
    segments = [collapse(s) for s in _ELISION.split(span)]
    segments = [s for s in segments if s]
    if len(segments) > 1:
        cursor = 0
        for segment in segments:
            found = flat_page.find(segment, cursor)
            if found < 0:
                return "non_contiguous"
            cursor = found + len(segment)
        return "contiguous_elided"
    return "non_contiguous"


@dataclass
class Verdict:
    library: str
    line: int
    status: str
    locators: tuple[str, ...]
    detail: str
    span: str

    def as_json(self) -> dict[str, Any]:
        return {
            "library": self.library,
            "line": self.line,
            "status": self.status,
            "locators": list(self.locators),
            "detail": self.detail,
            "span": self.span,
        }


PageCache = dict[str, "tuple[str, str] | UnusableSource"]


def judge_span(
    span: Span,
    store: SourceStore,
    cache: PageCache | None = None,
    max_body_bytes: int = MAX_BODY_BYTES,
) -> Verdict:
    """Screen one span against every locator in scope; any passing locator passes."""

    def verdict(status: str, detail: str = "") -> Verdict:
        return Verdict(
            span.library, span.line, status, span.locators, detail, span.text
        )

    if not span.locators:
        return verdict("unscreened_no_locator")
    seen_bytes = False
    problems: list[str] = []
    for locator in span.locators:
        pinned = store.lookup(locator)
        if pinned is None:
            continue
        seen_bytes = True
        # Extraction and collapsing are per page, not per span: memoize them.
        entry = cache.get(locator) if cache is not None else None
        if entry is None:
            try:
                page = source_text(pinned, max_body_bytes)
                entry = (page, collapse(page))
            except UnusableSource as exc:
                entry = exc
            if cache is not None:
                cache[locator] = entry
        if isinstance(entry, UnusableSource):
            problems.append(f"{locator}: {entry}")
            continue
        status = judge_text(span.text, entry[0], entry[1])
        if status != "non_contiguous":
            return verdict(status, pinned.origin)
        problems.append(f"{locator}: not found in {pinned.origin}")
    if not seen_bytes:
        return verdict("unscreened_no_bytes")
    if any("not found in" in p for p in problems):
        return verdict("non_contiguous", "; ".join(problems))
    return verdict("unscreened_bad_bytes", "; ".join(problems))


# ---------------------------------------------------------------------------
# Part 4: stores (the only code that touches the filesystem)
# ---------------------------------------------------------------------------


_SHA256_RE = re.compile(r"[0-9a-f]{64}")


class CasStore:
    """Resolve locators through ``fetch_receipt`` objects in the provenance CAS.

    The CAS index is documented as a rebuildable cache, so it is not trusted:
    objects are walked directly, and every body is re-hashed against its
    receipt before use.  A body whose hash does not match is never returned.
    """

    def __init__(self, cas_dir: Path) -> None:
        self._by_locator: dict[str, PinnedSource] = {}
        self.rejected: dict[str, str] = {}
        objects = cas_dir / "objects"
        if not objects.is_dir():
            return
        objects_real = objects.resolve()
        digests: dict[str, str] = {}
        conflicted: set[str] = set()
        for path in sorted(objects.glob("??/*")):
            receipt = _load_receipt(path)
            if receipt is None or receipt.get("status") != 200:
                continue
            locator = str(receipt.get("locator", "")) or f"<receipt {path.name[:12]}>"
            digest = receipt.get("body_sha256")
            # The digest becomes a path: accept only 64 lowercase hex digits, so
            # "../x", absolute paths and short fanouts can never be built.
            if not isinstance(digest, str) or not _SHA256_RE.fullmatch(digest):
                self._reject(locator, "receipt body_sha256 is not 64 lowercase hex")
                continue
            if locator in conflicted:
                continue
            if locator in digests and digests[locator] != digest:
                # Sort order must not silently choose between two claims.
                conflicted.add(locator)
                self._by_locator.pop(locator, None)
                self._reject(locator, "conflicting receipts name different bodies")
                continue
            body_path = objects / digest[:2] / digest[2:]
            if not body_path.resolve().is_relative_to(objects_real):
                self._reject(locator, "body path escapes the CAS objects directory")
                continue
            if not body_path.is_file():
                self._reject(locator, f"body {digest[:12]} missing")
                continue
            data = body_path.read_bytes()
            if hashlib.sha256(data).hexdigest() != digest:
                self._reject(locator, f"body {digest[:12]} fails its hash")
                continue
            digests[locator] = digest
            self._by_locator[locator] = PinnedSource(
                data,
                str(receipt.get("media_type", "")),
                f"cas:{digest[:12]}",
            )

    def _reject(self, locator: str, why: str) -> None:
        previous = self.rejected.get(locator)
        self.rejected[locator] = why if previous is None else f"{previous}; {why}"

    def lookup(self, locator: str) -> PinnedSource | None:
        return self._by_locator.get(locator)

    def locators(self) -> set[str]:
        return set(self._by_locator)


def _load_receipt(path: Path) -> dict[str, Any] | None:
    if path.stat().st_size > 64 * 1024:  # receipts are tiny; skip raw bodies cheaply
        return None
    try:
        value = json.loads(path.read_bytes())
    except (ValueError, UnicodeDecodeError):
        return None
    if isinstance(value, dict) and value.get("kind") == "fetch_receipt":
        return value
    return None


class MapError(ValueError):
    """The ``--snapshot-map`` is not a JSON object of string to string."""


class MapStore:
    """Resolve locators from an explicit ``{locator: path}`` snapshot map.

    Paths are operator-supplied, so they may point anywhere; the map is trusted
    exactly as much as the command line that names it.
    """

    def __init__(self, mapping: Mapping[str, str], base: Path) -> None:
        if not isinstance(mapping, dict) or not all(
            isinstance(k, str) and isinstance(v, str) for k, v in mapping.items()
        ):
            raise MapError("snapshot map must be a JSON object of string -> string")
        self._mapping = mapping
        self._base = base

    def lookup(self, locator: str) -> PinnedSource | None:
        rel = self._mapping.get(locator)
        if rel is None:
            return None
        path = (self._base / rel).resolve()
        if not path.is_file():
            return None
        media = "text/html" if path.suffix in (".html", ".htm") else "text/plain"
        return PinnedSource(path.read_bytes(), media, f"snapshot:{path.name}")


class ChainStore:
    """Try each store in order."""

    def __init__(self, stores: Iterable[SourceStore]) -> None:
        self._stores = list(stores)

    @property
    def rejected(self) -> dict[str, str]:
        """Pins any member store refused (the report must see these)."""
        merged: dict[str, str] = {}
        for store in self._stores:
            merged.update(getattr(store, "rejected", {}))
        return merged

    def lookup(self, locator: str) -> PinnedSource | None:
        for store in self._stores:
            found = store.lookup(locator)
            if found is not None:
                return found
        return None


class DictStore:
    """In-memory store used by the control arms and tests."""

    def __init__(self, pages: Mapping[str, PinnedSource]) -> None:
        self._pages = pages

    def lookup(self, locator: str) -> PinnedSource | None:
        return self._pages.get(locator)


# ---------------------------------------------------------------------------
# Part 5: guards, run on every invocation
# ---------------------------------------------------------------------------


class GuardTripped(RuntimeError):
    """The screen refuses to print a verdict."""


def run_control_arms() -> list[str]:
    """Run known-positive / known-negative pairs; raise if any pair agrees.

    Each pair feeds *different* inputs through the production code path and
    requires *different* outcomes.  A screen that answers the same to both is
    measuring something other than contiguity.
    """
    html_page = PinnedSource(
        b"<p>The three main types of <em>high clouds</em> are "
        b'<font color="#00f"><span>cirrus</span></font><span>, </span>'
        b"cirrostratus, and cirrocumulus.</p><p>Next paragraph.</p>",
        "text/html",
        "control",
    )
    store = DictStore({"L": html_page})

    def run(text: str) -> str:
        return judge_span(Span("control", 1, text, ("L",)), store).status

    pairs: list[tuple[str, str, str, str]] = [
        (
            "contiguous vs reordered",
            run("cirrus, cirrostratus, and cirrocumulus."),
            run("cirrocumulus, cirrostratus, and cirrus."),
            "contiguous_exact/non_contiguous",
        ),
        (
            "inline tag split (#14752) vs tag-as-break artifact",
            run("high clouds are cirrus, cirrostratus"),
            run("high clouds are cirrus , cirrostratus"),
            "contiguous_exact/non_contiguous",
        ),
        (
            "block break is whitespace, not exact",
            run("cirrocumulus. Next paragraph."),
            run("cirrocumulus.Next paragraph."),
            "contiguous_whitespace/non_contiguous",
        ),
        (
            "gap vs no gap",
            run("The three main types of high clouds are cirrus"),
            run("The three main types of cirrus"),
            "contiguous_exact/non_contiguous",
        ),
        (
            "unpinned locator vs pinned",
            run("Next paragraph."),
            judge_span(
                Span("control", 1, "Next paragraph.", ("missing",)), store
            ).status,
            "contiguous_exact/unscreened_no_bytes",
        ),
    ]
    expected = {
        "contiguous vs reordered": ("contiguous_exact", "non_contiguous"),
        "inline tag split (#14752) vs tag-as-break artifact": (
            "contiguous_exact",
            "non_contiguous",
        ),
        "block break is whitespace, not exact": (
            "contiguous_whitespace",
            "non_contiguous",
        ),
        "gap vs no gap": ("contiguous_exact", "non_contiguous"),
        "unpinned locator vs pinned": ("contiguous_exact", "unscreened_no_bytes"),
    }
    failures = [
        f"control '{name}' gave {pos}/{neg}, wanted {expected[name]}"
        for name, pos, neg, _ in pairs
        if (pos, neg) != expected[name] or pos == neg
    ]
    # Whitespace tier must be distinguishable from the exact tier (NBSP).
    nbsp = PinnedSource("two words".encode(), "text/plain", "control")
    tier = judge_span(Span("c", 1, "two words", ("N",)), DictStore({"N": nbsp})).status
    if tier != "contiguous_whitespace":
        failures.append(f"control 'nbsp tier' gave {tier}")
    # Escape-aware span extraction: terminated escaped quote vs unterminated.
    good = extract_spans("c", 'table t {\n source "a \\"b\\" c"\n locator "L"\n}')
    if [s.text for s in good] != ['a "b" c']:
        failures.append(f"control 'escaped quote' extracted {[s.text for s in good]}")
    try:
        extract_spans("c", 'table t {\n source "a \\" b\n locator "L"\n}')
        failures.append("control 'unterminated escaped quote' did not raise")
    except AdjLexError:
        pass
    # Locator scoping: a row locator overrides, a table locator is inherited.
    scoped = extract_spans(
        "c",
        'table t {\n row (a) {\n source "r1"\n locator "ROW"\n }\n'
        ' row (b) { source "r2" }\n locator "TABLE"\n}',
    )
    got = {s.text: s.locators for s in scoped}
    if got != {"r1": ("ROW",), "r2": ("TABLE",)}:
        failures.append(f"control 'locator scoping' gave {got}")
    if failures:
        raise GuardTripped("control arms failed: " + "; ".join(failures))
    return [name for name, *_ in pairs] + [
        "nbsp tier",
        "escaped quote",
        "locator scoping",
    ]


# ---------------------------------------------------------------------------
# Part 6: the sweep
# ---------------------------------------------------------------------------


@dataclass
class Report:
    libraries_scanned: int
    libraries_with_spans: int
    unparsed: dict[str, str]
    verdicts: list[Verdict]
    controls: list[str]
    cas_rejected: dict[str, str]

    @property
    def counts(self) -> Counter[str]:
        return Counter(v.status for v in self.verdicts)

    @property
    def unscreened(self) -> int:
        counts = self.counts
        return sum(counts[s] for s in UNSCREENED_STATUSES)

    @property
    def screened(self) -> int:
        counts = self.counts
        return sum(counts[s] for s in PASS_STATUSES) + counts["non_contiguous"]

    def as_json(self) -> dict[str, Any]:
        counts = self.counts
        return {
            "libraries_scanned": self.libraries_scanned,
            "libraries_with_spans": self.libraries_with_spans,
            "spans": len(self.verdicts),
            "passing": sum(counts[s] for s in PASS_STATUSES),
            "failing": counts["non_contiguous"],
            "unscreened": sum(counts[s] for s in UNSCREENED_STATUSES),
            "by_status": {s: counts[s] for s in ALL_STATUSES},
            "unparsed_files": self.unparsed,
            "cas_rejected": self.cas_rejected,
            "controls_passed": self.controls,
            "findings": [
                v.as_json() for v in self.verdicts if v.status == "non_contiguous"
            ],
            "unscreened_locators": sorted(
                {
                    loc
                    for v in self.verdicts
                    if v.status == "unscreened_no_bytes"
                    for loc in v.locators
                }
            ),
        }


def screen_library_texts(
    libraries: Mapping[str, str],
    store: SourceStore,
    *,
    min_libraries: int = DEFAULT_MIN_LIBRARIES,
    max_body_bytes: int = MAX_BODY_BYTES,
) -> Report:
    """Screen ``{library name: adj text}``; raises :class:`GuardTripped` on refusal."""
    controls = run_control_arms()
    cache: PageCache = {}
    verdicts: list[Verdict] = []
    unparsed: dict[str, str] = {}
    with_spans = 0
    for name in sorted(libraries):
        try:
            spans = extract_spans(name, libraries[name])
        except AdjLexError as exc:
            unparsed[name] = str(exc)
            continue
        if spans:
            with_spans += 1
        verdicts.extend(judge_span(s, store, cache, max_body_bytes) for s in spans)
    if with_spans < min_libraries:
        raise GuardTripped(
            f"refusing to report: only {with_spans} libraries carrying spans were "
            f"scanned (minimum {min_libraries}); a wrong --root looks exactly like this"
        )
    if not verdicts:
        raise GuardTripped("refusing to report: no source spans were found")
    return Report(
        len(libraries),
        with_spans,
        unparsed,
        verdicts,
        controls,
        getattr(store, "rejected", {}),
    )


def render_text(report: Report, max_findings: int) -> str:
    j = report.as_json()
    lines = [
        f"libraries scanned: {j['libraries_scanned']} ({j['libraries_with_spans']} with spans)",
        f"spans: {j['spans']}",
        f"  passing:    {j['passing']}",
        f"  failing:    {j['failing']}",
        f"  unscreened: {j['unscreened']}  (never counted as passing)",
    ]
    lines += [f"    {s}: {n}" for s, n in j["by_status"].items() if n]
    lines.append(f"control arms passed: {len(j['controls_passed'])}")
    if report.unparsed:
        lines.append(f"UNPARSED FILES: {len(report.unparsed)} -- verdict incomplete")
    if report.screened == 0:
        lines.append(
            "SCREENED 0 SPANS: no verdict. Pin source bytes to enable screening."
        )
    if j["unscreened"]:
        lines.append(
            f"WARNING: {j['unscreened']} of {j['spans']} spans UNSCREENED "
            "-- they are not passing"
        )
    if report.cas_rejected:
        lines.append(
            f"WARNING: {len(report.cas_rejected)} CAS pin(s) REJECTED "
            "(possible tampering): "
            + "; ".join(f"{k}: {v}" for k, v in report.cas_rejected.items())
        )
    for v in [v for v in report.verdicts if v.status == "non_contiguous"][
        :max_findings
    ]:
        lines.append(f"NOT CONTIGUOUS {v.library}:{v.line} {v.span!r} ({v.detail})")
    return "\n".join(lines) + "\n"


def exit_code(
    report: Report,
    min_screened: int = 1,
    max_unscreened_fraction: float = 0.5,
) -> int:
    """Fail closed: a clean 0 needs enough screened spans and no rejected pins."""
    if report.unparsed:
        return 3
    if report.cas_rejected:
        return 5
    if report.counts["non_contiguous"]:
        return 1
    if report.screened == 0:
        return 4
    spans = len(report.verdicts)
    if report.screened < min_screened or (
        spans and report.unscreened / spans > max_unscreened_fraction
    ):
        return 6
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument(
        "--root", type=Path, default=Path(__file__).resolve().parents[2]
    )
    parser.add_argument("--format", choices=("text", "json"), default="text")
    parser.add_argument("--min-libraries", type=int, default=DEFAULT_MIN_LIBRARIES)
    parser.add_argument("--max-findings", type=int, default=20)
    parser.add_argument(
        "--snapshot-map",
        type=Path,
        help="JSON {locator: path} of extra pinned page bytes (paths relative to the map)",
    )
    parser.add_argument("--min-screened", type=int, default=1)
    parser.add_argument("--max-unscreened-fraction", type=float, default=0.5)
    args = parser.parse_args(argv)

    root = args.root.resolve()
    facts = root / FACTS_DIR
    libraries = {
        str(p.relative_to(facts)): p.read_text(encoding="utf-8")
        for p in sorted(facts.rglob("*.adj"))
    }
    stores: list[SourceStore] = [CasStore(root / CAS_DIR)]
    if args.snapshot_map:
        try:
            mapping = json.loads(args.snapshot_map.read_text(encoding="utf-8"))
            stores.append(MapStore(mapping, args.snapshot_map.resolve().parent))
        except (OSError, ValueError) as exc:  # MapError is a ValueError
            print(f"USAGE ERROR: --snapshot-map: {exc}", file=sys.stderr)
            return 7
    try:
        report = screen_library_texts(
            libraries, ChainStore(stores), min_libraries=args.min_libraries
        )
    except GuardTripped as exc:
        print(f"REFUSED: {exc}", file=sys.stderr)
        return 2
    if args.format == "json":
        print(json.dumps(report.as_json(), indent=2, sort_keys=True))
    else:
        print(render_text(report, args.max_findings), end="")
    return exit_code(report, args.min_screened, args.max_unscreened_fraction)


if __name__ == "__main__":
    raise SystemExit(main())
