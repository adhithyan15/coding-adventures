"""render.py -- turn mined bank entries into text, facts and a byte-exact provenance trail.

A record is a list of **sections**; a section is an optional heading plus a list of **units**; a
unit is one mined sentence (or heading) cut into **pieces**:

    "He denied nausea and diaphoresis."      facts: unmapped? no --
                                             nausea_vomiting/negated  = "denied nausea"
                                             diaphoresis/negated      = "denied nausea and diaphoresis"
    pieces: ["He "] ["denied nausea" {k1,k2}] [" and diaphoresis" {k2}] ["." punct]

A piece knows which facts it belongs to (``marks``).  Fact spans are *derived from the pieces*: a
fact's span is the range of the pieces that carry its key, so a typo, a dropped comma or a
reordered sentence is an edit of pieces and every span is recomputed, never patched.

Every byte of a unit is copied from its bank entry (``Unit.bank_id``); the only other bytes in a
record are the glue strings of ``templates.GLUE``.  Text edits made by ``noise.py`` are logged on
the unit (``flags["edits"]``: offset, before, after), so the scanner in ``test_phrasebank.py`` can
re-derive the exact unit text from the bank entry.
"""

from __future__ import annotations

import copy
import itertools
from dataclasses import dataclass, field

from phrasebank.textutil import char_to_byte_offsets
from templates import GLUE


class RenderError(ValueError):
    pass


@dataclass
class Piece:
    text: str
    marks: tuple[int, ...] = ()
    kind: str = "bank"  # bank | punct | glue
    editable: bool = True
    #: [start, end) ranges of ``text`` written by an earlier noise edit.  Noise never edits them again: a
    #: chain of one-letter typos on one word ("without" -> "withut" -> ... -> "with") could invert a fact.
    edited: list[tuple[int, int]] = field(default_factory=list)


@dataclass
class FactSpec:
    key: int
    predicate: str
    polarity: str
    bank_fact: int  # index of the fact in the bank entry
    source_section: str | None = None
    contradiction_group: int | None = None
    clean_quote: str | None = None  # span text before any text-level noise


@dataclass
class Unit:
    kind: str  # fact | trap | distractor | header
    bank_id: str
    pieces: list[Piece]
    facts: list[FactSpec] = field(default_factory=list)
    flags: dict = field(default_factory=dict)

    @property
    def text(self) -> str:
        return "".join(p.text for p in self.pieces)


class KeyGen:
    def __init__(self) -> None:
        self._c = itertools.count()

    def __call__(self) -> int:
        return next(self._c)


def make_unit(entry: dict, keys: KeyGen) -> Unit:
    """Cut a bank sentence into pieces at every fact boundary.  Facts may nest or overlap (a negated
    list labels "no clubbing", "no clubbing, cyanosis", ...); a piece carries every fact covering it."""
    s = entry["text"]
    facts = [FactSpec(keys(), f["predicate"], f["polarity"], i) for i, f in enumerate(entry["facts"])]
    bounds = {0, len(s)}
    for f in entry["facts"]:
        if not (type(f["start"]) is int and type(f["end"]) is int and 0 <= f["start"] < f["end"] <= len(s)):
            raise RenderError(f"{entry['id']}: bad fact span")
        bounds |= {f["start"], f["end"]}
    full_stop = s.endswith(".") and all(f["end"] < len(s) for f in entry["facts"])
    if full_stop:
        bounds.add(len(s) - 1)
    cuts = sorted(bounds)
    pieces = []
    for a, b in zip(cuts, cuts[1:], strict=False):
        marks = tuple(fs.key for fs, f in zip(facts, entry["facts"], strict=True) if f["start"] <= a and b <= f["end"])
        kind = "punct" if full_stop and a == len(s) - 1 else "bank"
        pieces.append(Piece(s[a:b], marks, kind, editable=kind == "bank"))
    return Unit(entry["kind"], entry["id"], pieces, facts, {})


def header_unit(entry: dict) -> Unit:
    return Unit("header", entry["id"], [Piece(entry["text"], (), "bank", editable=False)], [], {})


def snapshot_quotes(sections: list[Section]) -> None:
    """Record, on each fact, the span text as it is *now* (call before text-level noise)."""
    for sec in sections:
        for u in sec.units:
            for f in u.facts:
                f.clean_quote = "".join(p.text for p in u.pieces if f.key in p.marks)


def clone_unit(u: Unit, keys: KeyGen) -> Unit:
    """A labelled copy of ``u`` with fresh fact keys."""
    v = copy.deepcopy(u)
    remap = {f.key: keys() for f in v.facts}
    for f in v.facts:
        f.key = remap[f.key]
        f.source_section = f.contradiction_group = None
    for p in v.pieces:
        p.marks = tuple(remap[m] for m in p.marks)
    v.flags["duplicate_of_unit"] = True
    return v


def edit_piece(u: Unit, piece: Piece, start: int, end: int, after: str, op: str) -> None:
    """Replace ``piece.text[start:end]`` by ``after`` and log the edit at its offset in the unit text."""
    off = 0
    for p in u.pieces:
        if p is piece:
            break
        off += len(p.text)
    else:
        raise RenderError("piece not in unit")
    before = piece.text[start:end]
    if any(start < e and s < end for s, e in piece.edited):
        raise RenderError("edit overlaps an earlier edit")
    piece.text = piece.text[:start] + after + piece.text[end:]
    d = len(after) - len(before)
    piece.edited = [(s + d, e + d) if s >= end else (s, e) for s, e in piece.edited] + [(start, start + len(after))]
    u.flags.setdefault("edits", []).append({"op": op, "at": off + start, "before": before, "after": after})


def replay_edits(text: str, edits: list[dict]) -> str:
    """Apply logged edits to a bank sentence, checking each one finds its ``before`` text."""
    for e in edits:
        at, before, after = e["at"], e["before"], e["after"]
        if type(at) is not int or not (0 <= at <= len(text)) or text[at:at + len(before)] != before:
            raise RenderError(f"edit does not apply: {e!r}")
        text = text[:at] + after + text[at + len(before):]
    return text


# ---------------------------------------------------------------------------
@dataclass
class Section:
    header: Unit | None
    units: list[Unit]


def assemble(sections: list[Section], sentence_sep: str) -> tuple[str, list[dict], list[dict], list[list], dict]:
    """(text, facts, unit provenance, glue list, fact key -> FactSpec).  Facts are derived from the pieces."""
    if sentence_sep not in (GLUE["sentence_separator"], GLUE["line_separator"]):
        raise RenderError("sentence separator is not listed glue")
    parts: list[tuple[Piece, int]] = []  # (piece, unit index | -1 for glue)
    units: list[Unit] = []
    for si, sec in enumerate(sections):
        if si:
            parts.append((Piece(GLUE["section_separator"], (), "glue", False), -1))
        if sec.header is not None:
            units.append(sec.header)
            parts += [(p, len(units) - 1) for p in sec.header.pieces]
            parts.append((Piece(GLUE["heading_separator"], (), "glue", False), -1))
        for ui, u in enumerate(sec.units):
            if ui:
                parts.append((Piece(sentence_sep, (), "glue", False), -1))
            units.append(u)
            parts += [(p, len(units) - 1) for p in u.pieces]
    text = ""
    spans: list[tuple[int, int]] = []
    for p, _ in parts:
        spans.append((len(text), len(text) + len(p.text)))
        text += p.text
    if not text:
        raise RenderError("empty record")
    key_range: dict[int, list[int]] = {}
    for (p, _), (a, b) in zip(parts, spans, strict=True):
        for k in p.marks:
            r = key_range.setdefault(k, [a, b])
            r[0], r[1] = min(r[0], a), max(r[1], b)
    specs = {f.key: f for u in units for f in u.facts}
    if set(specs) != set(key_range):
        raise RenderError("a fact lost all its pieces")
    # contiguity: every non-empty piece inside a fact's range must carry the fact
    for (p, _), (a, b) in zip(parts, spans, strict=True):
        if a == b:
            continue
        for k, (lo, hi) in key_range.items():
            if lo <= a and b <= hi and k not in p.marks:
                raise RenderError(f"fact {k} has a gap at {a}")
    order = sorted(specs, key=lambda k: (key_range[k][0], -key_range[k][1], specs[k].predicate, k))
    bspans = char_to_byte_offsets(text, [tuple(key_range[k]) for k in order])
    facts = []
    for k, (bs, be) in zip(order, bspans, strict=True):
        fs = specs[k]
        a, b = key_range[k]
        f = {"predicate": fs.predicate, "polarity": fs.polarity, "quote": text[a:b], "byte_start": bs, "byte_end": be}
        if fs.source_section:
            f["source_section"] = fs.source_section
        if fs.contradiction_group:
            f["contradiction_group"] = fs.contradiction_group
        facts.append(f)
    index_of = {k: i for i, k in enumerate(order)}
    ranges: dict[int, list[int]] = {}
    for (p, ui), (a, b) in zip(parts, spans, strict=True):
        if ui >= 0:
            r = ranges.setdefault(ui, [a, b])
            r[1] = b
    ubytes = char_to_byte_offsets(text, [tuple(ranges[i]) for i in sorted(ranges)])
    uprov = []
    for i, (bs, be) in zip(sorted(ranges), ubytes, strict=True):
        u = units[i]
        uprov.append({"kind": u.kind, "bank_id": u.bank_id, "byte_start": bs, "byte_end": be, "flags": u.flags,
                      "facts": [[index_of[f.key], f.bank_fact] for f in u.facts]})
    gl = [(a, b, p.text) for (p, ui), (a, b) in zip(parts, spans, strict=True) if ui < 0]
    gb = char_to_byte_offsets(text, [(a, b) for a, b, _ in gl])
    glue = [[bs, be, t] for (_, _, t), (bs, be) in zip(gl, gb, strict=True)]
    return text, facts, uprov, glue, {index_of[k]: specs[k] for k in order}
