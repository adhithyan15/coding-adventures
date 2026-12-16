"""common.py -- shared plumbing for the ADJ105 phase-1 training-set builder.

Everything that decides whether a label is *true* lives here, in plain
deterministic Python with no model in the loop:

* ``canonicalize``  turns raw text into the canonical byte string every label
  points into;
* ``parse_markers`` / ``strip_markers``  recover exact byte ranges from marked
  prose, so labels are exact *by construction* for synthetic text;
* ``verify_quote``  is the quote checker of rule 1: a quote survives only if its
  bytes occur in the canonical text exactly;
* ``agree``  is the two-teacher agreement rule of rule 3.

A model proposes; this file disposes.

Byte ranges are half-open [start, end) offsets into the UTF-8 encoding of the
canonical text, which is the convention of ADJ103's records (``byte_start`` /
``byte_end``).
"""

from __future__ import annotations

import hashlib
import json
import re
import unicodedata
from dataclasses import dataclass
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCHEMA = json.loads((HERE / "schema.json").read_text())
PREDICATES = [p["id"] for p in SCHEMA["predicates"]]
LABELS = PREDICATES + ["unmapped"]
POLARITIES = SCHEMA["polarities"]

CANONICALIZER_ID = "adj105-train-canon-v1"


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: str | Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


# ---------------------------------------------------------------------------
# Canonical text
# ---------------------------------------------------------------------------
_SPACE_RUN = re.compile(r"[ \t    ]+")
_BLANKS = re.compile(r"\n{3,}")


def canonicalize(text: str) -> str:
    """Deterministic text normal form.

    * Unicode NFC (so "e" + combining acute and "e-acute" are one byte string);
    * CRLF / CR become LF;
    * runs of horizontal whitespace (including NBSP and thin spaces) become one
      space, and each line is stripped;
    * three or more newlines collapse to two; the whole text is stripped.

    NOTE: phase 0 owns the canonicalizer for the *test* pool.  This one is the
    training-side stand-in with the same intent; ``CANONICALIZER_ID`` is recorded
    in every record so a mismatch is detectable, and ``label_real.py`` accepts a
    ``--canonicalizer module:function`` override to plug phase 0's in unchanged.
    """
    t = unicodedata.normalize("NFC", text).replace("\r\n", "\n").replace("\r", "\n")
    t = "\n".join(_SPACE_RUN.sub(" ", ln).strip() for ln in t.split("\n"))
    return _BLANKS.sub("\n\n", t).strip()


# ---------------------------------------------------------------------------
# Marked prose:  "She reports [[3|pressure-like pain]] since noon."
# ---------------------------------------------------------------------------
MARK = re.compile(r"\[\[(?:(\d+)\|)?(.+?)\]\]", re.S)


@dataclass
class Span:
    key: int | None  # fact index, None for un-numbered template marks
    start: int  # byte offsets into the stripped text
    end: int
    text: str


def parse_markers(marked: str) -> tuple[str, list[Span]]:
    """Strip ``[[k|text]]`` / ``[[text]]`` markers; return plain text + byte spans.

    The offsets are computed on the *stripped* string, in UTF-8 bytes, so they
    stay exact however many markers precede a span.  Nested or unbalanced
    markers raise ``ValueError`` (the caller drops the example).
    """
    out: list[str] = []
    spans: list[Span] = []
    pos = 0
    nbytes = 0
    for m in MARK.finditer(marked):
        pre = marked[pos : m.start()]
        if "[[" in pre or "]]" in pre or "[[" in m.group(2):
            raise ValueError("nested or unbalanced marker")
        out.append(pre)
        nbytes += len(pre.encode())
        body = m.group(2)
        b = len(body.encode())
        spans.append(Span(int(m.group(1)) if m.group(1) else None, nbytes, nbytes + b, body))
        out.append(body)
        nbytes += b
        pos = m.end()
    tail = marked[pos:]
    if "[[" in tail or "]]" in tail:
        raise ValueError("unbalanced marker in tail")
    out.append(tail)
    return "".join(out), spans


# ---------------------------------------------------------------------------
# Quote verification (rule 1)
# ---------------------------------------------------------------------------
def find_quote(canon: bytes, quote: str, limit: int = 8) -> list[tuple[int, int]]:
    """All exact byte occurrences of ``quote`` in ``canon`` (at most ``limit``)."""
    q = quote.encode()
    if not q:
        return []
    hits, i = [], canon.find(q)
    while i != -1 and len(hits) < limit:
        hits.append((i, i + len(q)))
        i = canon.find(q, i + 1)
    return hits


def verify_span(canon: bytes, start: object, end: object, quote: object) -> bool:
    """Strict: True iff ``canon[start:end]`` is exactly ``quote``.

    Python slicing forgives bad input (negative offsets count from the end, an end
    past the text is clamped, reversed ranges give b"", ``True`` is 1), so a plain
    ``canon[s:e] == q`` accepts tampered records.  Here offsets must be real ``int``s
    (``type(x) is int``, so not ``bool``), ``0 <= start < end <= len(canon)``, the quote
    must be a non-empty ``str`` and the bytes must match exactly.
    """
    if type(start) is not int or type(end) is not int or type(quote) is not str or not quote:
        return False
    return 0 <= start < end <= len(canon) and canon[start:end] == quote.encode()


# ---------------------------------------------------------------------------
# Two-teacher agreement (rule 3)
# ---------------------------------------------------------------------------
def overlap(a: tuple[int, int], b: tuple[int, int]) -> int:
    return max(0, min(a[1], b[1]) - max(a[0], b[0]))


# Overlap alone is too weak: a teacher quoting a whole clause and one quoting a
# three-word fragment of it "overlap", and the shorter span may then not carry the
# fact (observed: "pleuritic chest pain and shortness of breath" vs "shortness of
# breath" agreeing on `pleuritic`).  Require the spans to cover mostly the same bytes.
MIN_IOU = 0.5


def agree(facts_a: list[dict], facts_b: list[dict]) -> tuple[list[dict], list[dict]]:
    """Keep a fact iff both teachers gave the same predicate AND polarity with
    overlapping verified spans.  Matching is one-to-one (greedy by overlap size),
    so a single teacher-B fact cannot corroborate two teacher-A facts.

    Each input fact carries ``spans``: the list of verified (start, end) byte
    ranges of its quote (a quote may occur more than once).  Returns
    ``(kept, disagreements)``; a kept fact takes the *shorter* of the two
    overlapping spans (the more minimal citation) and records both.
    """
    cands = []
    for i, fa in enumerate(facts_a):
        for j, fb in enumerate(facts_b):
            if fa["p"] != fb["p"] or fa["n"] != fb["n"]:
                continue
            for sa in fa["spans"]:
                for sb in fb["spans"]:
                    o = overlap(sa, sb)
                    union = max(sa[1], sb[1]) - min(sa[0], sb[0])
                    if o and o / union >= MIN_IOU:
                        cands.append((o, i, j, sa, sb))
    cands.sort(key=lambda c: (-c[0], c[1], c[2]))
    used_a: set[int] = set()
    used_b: set[int] = set()
    kept: list[dict] = []
    for o, i, j, sa, sb in cands:
        if i in used_a or j in used_b:
            continue
        used_a.add(i)
        used_b.add(j)
        best = sa if (sa[1] - sa[0]) <= (sb[1] - sb[0]) else sb
        kept.append(
            {
                "p": facts_a[i]["p"],
                "n": facts_a[i]["n"],
                "start": best[0],
                "end": best[1],
                "span_a": list(sa),
                "span_b": list(sb),
            }
        )
    kept.sort(key=lambda k: (k["start"], k["end"], k["p"]))
    dis = [
        {"teacher": "A", **{k: v for k, v in f.items() if k != "spans"}}
        for i, f in enumerate(facts_a)
        if i not in used_a
    ] + [
        {"teacher": "B", **{k: v for k, v in f.items() if k != "spans"}}
        for j, f in enumerate(facts_b)
        if j not in used_b
    ]
    return kept, dis


def clean_facts(raw_facts: list[dict], canon: bytes) -> tuple[list[dict], list[dict]]:
    """Split a teacher's raw facts into verified ones (with byte spans) and
    quote-verification failures.  Also enforces the closed vocabulary: an
    out-of-vocabulary predicate is rewritten to ``unmapped`` (ADJ-CPU-FIRST
    5.2-R1), and ``pending`` is only legal for ``unmapped``."""
    ok, bad = [], []
    for f in raw_facts:
        p, n, q = f.get("p"), f.get("n"), f.get("q")
        if not isinstance(q, str) or not isinstance(p, str):
            bad.append({**f, "why": "malformed"})
            continue
        if p not in LABELS:
            p = "unmapped"
        if n not in POLARITIES:
            bad.append({**f, "why": "bad_polarity"})
            continue
        if n == "pending" and p != "unmapped":
            bad.append({**f, "why": "pending_on_predicate"})
            continue
        spans = find_quote(canon, q)
        if not spans:
            bad.append({**f, "why": "quote_not_in_text"})
            continue
        ok.append({"p": p, "n": n, "q": q, "spans": spans})
    return ok, bad


# ---------------------------------------------------------------------------
# Deterministic sanity rules for agreed facts
# ---------------------------------------------------------------------------
_AGE = re.compile(r"(\d{1,3})(?:\s*|-)(?:years?|yrs?|y\.?o\.?|yo|y)\b", re.I)


def sanity_reject(pred: str, polarity: str, quote: str) -> str | None:
    """Two teachers can agree on the same wrong answer (observed: both labelled
    "46-year-old" as age_under_40).  Where a predicate is a *threshold on a number*
    the rulebook defines, check the number in plain code.  Returns a reason string
    when the agreed fact must be dropped, else None."""
    if pred in ("demographic(age_over_55)", "demographic(age_under_40)"):
        if polarity != "present":
            return "age_predicate_negated"
        m = _AGE.search(quote)
        if not m:
            return "age_without_number"
        age = int(m.group(1))
        if pred.endswith("over_55)") and not age > 55:
            return f"age_{age}_not_over_55"
        if pred.endswith("under_40)") and not age < 40:
            return f"age_{age}_not_under_40"
    return None
