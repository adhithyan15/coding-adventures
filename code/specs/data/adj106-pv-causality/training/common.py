"""common.py -- shared vocabulary, strict span check and hashing for ADJ106 training data.

Nothing here touches the network or the clock.  The vocabulary mirrors README section 4;
``verify_record`` is the single function that decides whether a record is admissible, and
``verify_dataset.py`` is a thin CLI over it.
"""

from __future__ import annotations

import hashlib
import json
import re
from typing import Any

# ---------------------------------------------------------------------------
# Closed vocabulary (README section 4).  predicate -> allowed values (None = no value).
# ---------------------------------------------------------------------------
PREDICATES: dict[str, set[str] | None] = {
    "drug_mention": {"suspect", "concomitant", "therapeutic"},
    "ae_mention": None,
    "drug_ae_link": None,
    "time_to_onset": None,
    "temporal_sequence": {"compatible", "incompatible"},
    "dechallenge": {"positive", "negative", "not_done"},
    "rechallenge": {"positive", "negative", "not_done"},
    "alternative_causes": {"present", "absent"},
    "placebo_given": {"reaction_recurred", "no_reaction"},
    "drug_level_toxic": {"toxic", "not_toxic"},
    "dose_response": {"yes", "no"},
    "previous_similar_reaction": {"yes", "no"},
    "objective_evidence": {"yes", "no"},
    "prior_literature_reports": {"yes", "no"},
    "subject_age": None,
    "subject_sex": None,
    "subject_disorder": None,
    "dose": None,
    "route": None,
    "duration": None,
}
#: predicates that answer a Naranjo question (polarity is always ``present`` on these)
ITEM_PREDICATES = {
    "prior_literature_reports", "temporal_sequence", "dechallenge", "rechallenge", "alternative_causes",
    "placebo_given", "drug_level_toxic", "dose_response", "previous_similar_reaction", "objective_evidence",
}
#: stored polarities; ``not_reported`` is the *absence* of a fact and is never stored
POLARITIES = {"present", "negated"}
#: predicates allowed an ``attrs`` dict, and the closed attr values
ATTRS: dict[str, dict[str, set[str]]] = {
    "subject_disorder": {"role": {"subject", "indication"}},
    "dose": {"aspect": {"amount", "frequency"}},
}
TIERS = {"phee", "template", "real_naranjo", "llm_synth", "real_silver"}
SPLITS = {"train", "validation", "test"}


class DataError(ValueError):
    """A dataset invariant was violated (raised instead of ``assert``, which ``python -O`` removes)."""


PMCID_RE = re.compile(r"PMC[0-9]{1,10}")
_ENTITY_RE = re.compile(rb"<!ENTITY", re.I)
_BOMS = (b"\xff\xfe", b"\xfe\xff", b"\x00\x00\xfe\xff", b"\xff\xfe\x00\x00")


def xml_reject_reason(xml: bytes) -> str | None:
    """Why an XML byte string must not be parsed, or None.

    ``<!ENTITY`` is looked for as ASCII bytes, so a UTF-16/UTF-32 document (every character
    two or four bytes wide) would slip past the search and still be parsed by ElementTree.
    Reject, before the entity search: UTF-16/32 byte-order marks, any NUL byte (wide encodings
    without a BOM), and any document that does not start (after an optional UTF-8 BOM and
    whitespace) with ``<``.
    """
    if xml.startswith(_BOMS):
        return "wide_encoding_bom"
    if b"\x00" in xml:
        return "nul_byte"
    head = xml[3:] if xml.startswith(b"\xef\xbb\xbf") else xml
    if not head.lstrip(b" \t\r\n").startswith(b"<"):
        return "not_ascii_compatible_start"
    if _ENTITY_RE.search(xml):
        return "entity_declaration"
    return None


def sha256_hex(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def verify_span(raw: bytes, start: object, end: object, quote: object) -> bool:
    """Strict: True iff ``raw[start:end]`` is exactly ``quote``.

    Python slicing forgives bad input (negative offsets count from the end, an end past
    the text is clamped, reversed ranges give b"", ``True`` is 1).  Here offsets must be
    real ``int``s (``type(x) is int``, so not ``bool``), ``0 <= start < end <= len(raw)``,
    the quote must be a non-empty ``str`` and the bytes must match exactly.
    """
    if type(start) is not int or type(end) is not int or type(quote) is not str or not quote:
        return False
    return 0 <= start < end <= len(raw) and raw[start:end] == quote.encode()


def char_to_byte_offsets(text: str, spans: list[tuple[int, int]]) -> list[tuple[int, int]]:
    """Convert half-open *character* offsets to half-open UTF-8 *byte* offsets.

    One pass builds a char-index -> byte-index table so the cost is linear in the text
    plus the number of spans.  Offsets outside ``0..len(text)`` raise ``ValueError``.
    """
    table = [0] * (len(text) + 1)
    pos = 0
    for i, ch in enumerate(text):
        table[i] = pos
        pos += len(ch.encode("utf-8"))
    table[len(text)] = pos
    out = []
    for s, e in spans:
        if not (0 <= s <= e <= len(text)):
            raise ValueError(f"char span out of range: {(s, e)} for text of {len(text)} chars")
        out.append((table[s], table[e]))
    return out


def dumps(rec: Any) -> str:
    """Canonical one-line JSON (sorted keys, no ASCII escaping of text, stable bytes)."""
    return json.dumps(rec, sort_keys=True, ensure_ascii=False, separators=(",", ":"))


def verify_record(r: dict) -> list[str]:
    """Return the problems with one record (empty list = every label re-verified)."""
    problems: list[str] = []
    if r.get("tier") not in TIERS:
        problems.append("tier")
    if r.get("split") not in SPLITS:
        problems.append("split")
    text = r.get("text")
    if type(text) is not str or not text:
        return problems + ["text"]
    raw = text.encode("utf-8")
    if sha256_hex(raw) != r.get("text_sha256"):
        problems.append("text_sha256")
    facts = r.get("facts")
    if not isinstance(facts, list):
        return problems + ["facts"]
    ids: set[str] = set()
    for f in facts:
        if not isinstance(f, dict):
            problems.append("fact_not_object")
            continue
        p = f.get("predicate")
        fid = f.get("id")
        if type(fid) is not str or fid in ids:
            problems.append(f"fact_id:{fid}")
        ids.add(fid)
        if p not in PREDICATES:
            problems.append(f"vocab:{p}")
            continue
        if f.get("polarity") not in POLARITIES:
            problems.append(f"polarity:{p}")
        elif p in ITEM_PREDICATES and f["polarity"] != "present":
            problems.append(f"item_polarity:{p}")
        allowed = PREDICATES[p]
        v = f.get("value")
        if allowed is None:
            if v is not None:
                problems.append(f"value_not_allowed:{p}")
        elif v not in allowed:
            problems.append(f"value:{p}={v!r}")
        attrs = f.get("attrs")
        if attrs is not None:
            spec = ATTRS.get(p, {})
            if not isinstance(attrs, dict) or set(attrs) - set(spec) or any(attrs[k] not in spec[k] for k in attrs):
                problems.append(f"attrs:{p}")
        elif p in ATTRS:
            problems.append(f"attrs_missing:{p}")
        if not verify_span(raw, f.get("byte_start"), f.get("byte_end"), f.get("quote")):
            problems.append(f"quote_bytes:{p}")
    by_id = {f["id"]: f for f in facts if isinstance(f, dict) and type(f.get("id")) is str}
    kinds = {"drugs": "drug_mention", "events": "ae_mention"}
    for f in facts:
        if isinstance(f, dict) and f.get("predicate") == "drug_ae_link":
            a = f.get("args")
            ok = isinstance(a, dict) and set(a) == set(kinds) and all(
                isinstance(a[k], list) and a[k] and all(by_id.get(x, {}).get("predicate") == kinds[k] for x in a[k])
                for k in kinds)
            if not ok:
                problems.append("link_args")
    return problems
