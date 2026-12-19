"""render.py -- turn mined bank entries into text, facts and a byte-exact provenance trail.

A record is a list of **units**; a unit is one mined sentence (or heading) cut into **pieces**:

    "{AE} was observed after {ONSET} of {DRUG}."   ->   [AE-fill][" was observed after "][ONSET-fill]...["."]

Each piece knows which facts it belongs to (``marks``), and whether it is a mined word (``bank``),
a slot fill (``slot``), the retained link trigger (``link``), the final full stop (``punct``) or
glue (``glue``).  Facts are *derived from the pieces*: a fact's span is the range of the pieces that
carry its key.  So any edit to the text -- a typo, a dropped comma, a reordered section -- is an edit
of pieces, and the spans are recomputed rather than patched; a span cannot drift.

Claude-written code selects, slot-fills, orders and perturbs.  Every word in a ``bank`` piece is
copied from a mined bank entry (its id is in ``Unit.bank_id``); every slot fill is a mined value
(its id is in ``Unit.fills``); the only other bytes are the glue characters listed in ``templates.GLUE``.

The provenance written per unit (``assemble``) is enough to *replay* the unit from the bank alone:
``fills`` (slot, value id, text, in pattern order), ``edits`` (every text edit noise made, as
``{op, at, before, after}`` with ``at`` a character offset into the unit text at that moment) and
``facts`` (the ids of the facts the unit carries, in ``make_unit`` order).  ``layout`` is the single
deterministic step from (pattern, fill texts) to pieces; ``make_unit`` and ``verify_dataset.py`` both
call it, so the verifier re-renders exactly what the generator can render.
"""

from __future__ import annotations

import copy
import itertools
import random
import re
from dataclasses import dataclass, field

from common import ITEM_PREDICATES, DataError, char_to_byte_offsets
from phrasebank.bank import Bank
from templates import GLUE, SLOT_FACT

TOKEN = re.compile(r"\{([A-Z]+)\}|\[\[link\|(.*?)\]\]")
#: the sampled age of a case is an integer in [AGE_MIN, AGE_MAX]; an AGE fill is a mined age value with its first
#: number replaced by it (``Case.fill``), which ``verify_dataset.py`` checks
AGE_MIN, AGE_MAX = 2, 89
NOUN_SEX = {"man": "m", "woman": "f", "boy": "m", "girl": "f", "gentleman": "m", "lady": "f"}
ADJ_SEX = {"male": "m", "female": "f"}
YEAR_SHAPE = re.compile(r"^#[- ]?(?:years?|yrs?|y)(?:[- ]old)?$|^#$|^#[- ]year[- ]old$")


@dataclass
class Piece:
    text: str
    marks: tuple[int, ...] = ()
    kind: str = "bank"  # bank | slot | link | punct | glue
    editable: bool = False


@dataclass
class FactSpec:
    key: int
    predicate: str
    polarity: str = "present"
    value: str | None = None
    attrs: dict | None = None
    args: dict | None = None  # {"drugs": [key], "events": [key]} (keys, resolved to ids at assembly)
    clean_quote: str | None = None  # item sentences: the span text before any text-level noise


@dataclass
class Unit:
    kind: str  # header | structural | item | trap | distractor
    bank_id: str
    pieces: list[Piece]
    facts: list[FactSpec] = field(default_factory=list)
    fills: list[dict] = field(default_factory=list)
    flags: dict = field(default_factory=dict)
    edits: list[dict] = field(default_factory=list)  # {op, at, before, after}, in the order noise made them

    @property
    def text(self) -> str:
        return "".join(p.text for p in self.pieces)


class KeyGen:
    def __init__(self) -> None:
        self._c = itertools.count()

    def __call__(self) -> int:
        return next(self._c)


@dataclass
class Case:
    """The sampled facts of one record that mined sentences are filled from."""
    bank: Bank
    rng: random.Random
    drug: str
    ae: str
    cdrug: str
    age: int
    sex: str  # "m" | "f"
    pair_id: str
    cdrug_id: str = ""  # the mined pair the concomitant drug name was taken from
    cache: dict = field(default_factory=dict)

    # -- slot filling ----------------------------------------------------------------------
    def usable(self, entry: dict) -> bool:
        """Can this bank entry be filled for this case?"""
        g = entry.get("gender")
        if g is not None and g != self.sex:
            return False
        slots = entry.get("slots") or []
        names = {s["slot"] for s in slots}
        if "LINK" in entry["pattern"] or "[[link|" in entry["pattern"]:
            if not ({"DRUG", "AE"} <= names):
                return False
        for s in slots:
            if s["slot"] == "AGE" and not YEAR_SHAPE.match(s["shape"]):
                return False
            if s["slot"] == "SEX" and s["orig"].lower() not in NOUN_SEX and s["orig"].lower() not in ADJ_SEX:
                return False
            if s["slot"] in ("DOSE", "FREQ", "ROUTE", "DUR", "ONSET") and not self.bank.values_by_shape.get((s["slot"], s["shape"])):
                return False
            if s["slot"] in ("DIS", "IND") and not self.bank.values.get(s["slot"]):
                return False
        return True

    def fill(self, slot: str, orig: dict | None) -> tuple[str, str]:
        """(text, value_id) for one slot occurrence.  Entities come from the case; every other
        slot is a mined value of the same shape as the real value it replaces."""
        if slot == "DRUG":
            return self.drug, self.pair_id
        if slot == "AE":
            return self.ae, self.pair_id
        if slot == "CDRUG":
            return self.cdrug, self.cdrug_id
        assert orig is not None  # noqa: S101  (structural slots always carry their original)
        shape = orig["shape"]
        if slot == "SEX":
            key = ("SEX", orig["orig"].lower() in NOUN_SEX)
            if key not in self.cache:
                noun = orig["orig"].lower() in NOUN_SEX
                if noun:
                    word = ("boy" if self.sex == "m" else "girl") if self.age < 16 else ("man" if self.sex == "m" else "woman")
                else:
                    word = "male" if self.sex == "m" else "female"
                self.cache[key] = word
            row = next((r for r in self.bank.values.get("SEX", []) if r["value"] == self.cache[key]), None)
            if row is None:  # the word must be a mined SEX value; never emit an unbanked word
                raise DataError(f"no mined SEX value {self.cache[key]!r}")
            return row["value"], row["id"]
        if slot == "AGE":
            rows = self.bank.values_by_shape[("AGE", shape)]
            key = ("AGE", shape)
            if key not in self.cache:
                self.cache[key] = self.rng.choice(rows)
            row = self.cache[key]
            return re.sub(r"\d+", str(self.age), row["value"], count=1), row["id"]
        pool = self.bank.values.get(slot, []) if slot in ("DIS", "IND") else self.bank.values_by_shape[(slot, shape)]
        key = (slot, shape if slot not in ("DIS", "IND") else "")
        if key not in self.cache:
            self.cache[key] = self.rng.choice(pool)
        row = self.cache[key]
        return row["value"], row["id"]


# ---------------------------------------------------------------------------
def layout(pattern: str, fill_texts: list[str]) -> tuple[list[Piece], list[tuple[str, int]], dict]:
    """The deterministic part of rendering: (pattern, fill texts) -> (pieces, tokens, flags).

    ``tokens`` lists, in pattern order, ``(slot name or "LINK", piece index)``; ``fill_texts`` gives one
    text per slot token (not per link).  The pieces carry no fact marks.  Steps, in order: split the
    pattern at its tokens; split the final full stop of the mined text into its own ``punct`` piece (so
    dropping it never touches a span); a / an agreement with a following filled word (the article is the
    mined one, only its form changes); a sentence-initial capital (refused if it changes the length).
    Raises ``DataError`` on a fill count that does not match the pattern.
    """
    pieces: list[Piece] = []
    tokens: list[tuple[str, int]] = []
    fills = iter(fill_texts)
    pos = 0
    for m in TOKEN.finditer(pattern):
        if m.start() > pos:
            pieces.append(Piece(pattern[pos:m.start()], kind="bank", editable=True))
        pos = m.end()
        if m.group(2) is not None:  # retained link trigger
            tokens.append(("LINK", len(pieces)))
            pieces.append(Piece(m.group(2), (), "link"))
            continue
        text = next(fills, None)
        if text is None:
            raise DataError("fewer fills than slots")
        tokens.append((m.group(1), len(pieces)))
        pieces.append(Piece(text, (), "slot"))
    if next(fills, None) is not None:
        raise DataError("more fills than slots")
    if pos < len(pattern):
        pieces.append(Piece(pattern[pos:], kind="bank", editable=True))
    if not pieces:
        raise DataError("empty pattern")
    flags: dict = {}
    # terminal full stop becomes its own glue-like piece so that dropping it never touches a span
    last = pieces[-1]
    if last.kind == "bank" and last.text.endswith("."):
        last.text = last.text[:-1]
        pieces.append(Piece(GLUE["terminal_full_stop"], (), "punct"))
        if not last.text:  # every token points before this piece, so token indices are unchanged
            pieces.remove(last)
    # a / an agreement with the filled word (mechanical; the article is the mined one, only its form changes)
    for i, p in enumerate(pieces[:-1]):
        if p.kind == "bank" and pieces[i + 1].kind == "slot":
            m2 = re.search(r"\b(a|an)\s$", p.text, re.I)
            if m2:
                want = "an" if pieces[i + 1].text[:1].lower() in "aeiou" else "a"
                if m2.group(1).lower() != want:
                    new = want.capitalize() if m2.group(1)[0].isupper() else want
                    p.text = p.text[:m2.start(1)] + new + p.text[m2.end(1):]
                    flags["a_an_fixed"] = True
    # sentence-initial capital (same length for ASCII; refused otherwise)
    first = pieces[0]
    if first.text and first.text[0].islower():
        up = first.text[0].upper()
        if len(up) != 1:
            raise DataError("capitalisation changed the length")
        first.text = up + first.text[1:]
        flags["initial_cap"] = True
    return pieces, tokens, flags


def make_unit(entry: dict, kind: str, case: Case, keys: KeyGen, *, item: tuple[str, str] | None = None) -> Unit:
    """Fill one bank entry for one case.  ``item`` = (predicate, value) for an item sentence."""
    pat = entry["pattern"]
    fills: list[dict] = []
    slot_i = 0
    slots = entry.get("slots") or []
    for m in TOKEN.finditer(pat):
        if m.group(2) is not None:
            continue
        slot = m.group(1)
        orig = None
        if slot not in ("DRUG", "AE", "CDRUG") or kind == "structural":
            if slot_i < len(slots) and slots[slot_i]["slot"] == slot:
                orig = slots[slot_i]
        if kind == "structural" and slot_i < len(slots):
            slot_i += 1
        text, vid = case.fill(slot, orig)
        fills.append({"slot": slot, "value_id": vid, "text": text})
    pieces, tokens, flags = layout(pat, [f["text"] for f in fills])
    facts: list[FactSpec] = []
    drug_keys: list[int] = []
    ae_keys: list[int] = []
    link_keys: list[int] = []
    for slot, pi in tokens:
        k = keys()
        pieces[pi].marks = (k,)
        if slot == "LINK":
            facts.append(FactSpec(k, "drug_ae_link"))
            link_keys.append(k)
            continue
        predicate, value, attrs = SLOT_FACT[slot]
        facts.append(FactSpec(k, predicate, "present", value, dict(attrs) if attrs else None))
        if slot == "DRUG":
            drug_keys.append(k)
        elif slot == "AE":
            ae_keys.append(k)
    for k in link_keys:
        if not drug_keys or not ae_keys:
            raise DataError(f"{entry['id']}: link without a drug and an event slot")
        next(f for f in facts if f.key == k).args = {"drugs": [drug_keys[0]], "events": [ae_keys[0]]}
    if kind == "item":
        if item is None:
            raise DataError("item unit without its (predicate, value)")
        ik = keys()
        facts.insert(0, FactSpec(ik, item[0], "present", item[1]))
        pieces = [Piece(p.text, (ik, *p.marks), p.kind, p.editable) if p.kind != "punct" else p for p in pieces]
    return Unit(kind, entry["id"], pieces, facts, fills, flags)


def header_text(entry: dict) -> str:
    """A heading as rendered: the mined text with an initial capital."""
    text = entry["text"]
    return text[0].upper() + text[1:]


def header_unit(entry: dict) -> Unit:
    text = entry["text"]
    return Unit("header", entry["id"], [Piece(header_text(entry), (), "bank", True)], [], [], {"initial_cap": text[0].islower()})


def edit_piece(u: Unit, p: Piece, start: int, end: int, new: str, op: str) -> None:
    """Replace ``p.text[start:end]`` by ``new`` and log the edit on the unit (``Unit.edits``): ``at`` is the
    character offset into the unit text, so ``verify_dataset.py`` can replay the edit on the re-rendered
    bank sentence and check it with ``noise.edit_problem``."""
    off = 0
    for q in u.pieces:
        if q is p:
            break
        off += len(q.text)
    else:
        raise DataError("piece is not in its unit")
    u.edits.append({"op": op, "at": off + start, "before": p.text[start:end], "after": new})
    p.text = p.text[:start] + new + p.text[end:]
    u.flags.setdefault("edited", []).append(op)


def snapshot_item_quotes(sections: list[Section]) -> None:
    """Record, on each item fact, the span text as it is *now* (call before text-level noise)."""
    for sec in sections:
        for u in sec.units:
            for f in u.facts:
                if f.predicate in ITEM_PREDICATES:
                    f.clean_quote = "".join(p.text for p in u.pieces if f.key in p.marks)


def clone_unit(u: Unit, keys: KeyGen) -> Unit:
    """A labelled copy of ``u`` (fresh fact keys; link args re-pointed inside the copy)."""
    v = copy.deepcopy(u)
    remap = {f.key: keys() for f in v.facts}
    for f in v.facts:
        f.key = remap[f.key]
        if f.args:
            f.args = {k: [remap[x] for x in xs] for k, xs in f.args.items()}
    for p in v.pieces:
        p.marks = tuple(remap[m] for m in p.marks)
    v.flags["duplicate_of"] = u.bank_id
    return v


# ---------------------------------------------------------------------------
@dataclass
class Section:
    header: Unit | None
    units: list[Unit]


def assemble(sections: list[Section]) -> tuple[str, list[dict], list[dict], list[list], dict[int, str]]:
    """(text, facts, unit provenance, glue list, key -> fact id).  Facts are re-derived from the pieces."""
    parts: list[tuple[Piece, int]] = []  # (piece, unit index or -1 for glue)
    unit_order: list[Unit] = []
    for si, sec in enumerate(sections):
        if si:
            parts.append((Piece(GLUE["section_separator"], (), "glue"), -1))
        if sec.header is not None:
            unit_order.append(sec.header)
            parts += [(p, len(unit_order) - 1) for p in sec.header.pieces]
            parts.append((Piece(GLUE["heading_separator"], (), "glue"), -1))
        for ui, u in enumerate(sec.units):
            if ui:
                parts.append((Piece(GLUE["sentence_separator"], (), "glue"), -1))
            unit_order.append(u)
            parts += [(p, len(unit_order) - 1) for p in u.pieces]
    text = ""
    spans: list[tuple[int, int]] = []
    for p, _ in parts:
        spans.append((len(text), len(text) + len(p.text)))
        text += p.text
    if not text:
        raise DataError("empty record")
    # fact spans from pieces
    key_range: dict[int, list[int]] = {}
    for (p, _), (a, b) in zip(parts, spans, strict=True):
        for k in p.marks:
            lo_hi = key_range.setdefault(k, [a, b])
            lo_hi[0], lo_hi[1] = min(lo_hi[0], a), max(lo_hi[1], b)
    fact_specs = {f.key: f for u in unit_order for f in u.facts}
    # contiguity: every piece between a fact's first and last piece must carry its key
    for (p, _), (a, b) in zip(parts, spans, strict=True):
        for k, (lo, hi) in key_range.items():
            if lo <= a < hi and k not in p.marks and p.kind != "glue" and not (a == lo):
                raise DataError(f"fact {k} has a gap at {a}")
    order = sorted(fact_specs, key=lambda k: (key_range[k][0], -key_range[k][1], k))
    ids = {k: f"f{i}" for i, k in enumerate(order)}
    bsp = char_to_byte_offsets(text, [tuple(key_range[k]) for k in order])
    facts = []
    for k, (bs, be) in zip(order, bsp, strict=True):
        fs = fact_specs[k]
        a, b = key_range[k]
        f = {"id": ids[k], "predicate": fs.predicate, "polarity": fs.polarity, "value": fs.value, "quote": text[a:b],
             "byte_start": bs, "byte_end": be}
        if fs.attrs:
            f["attrs"] = fs.attrs
        if fs.args:
            f["args"] = {kk: [ids[x] for x in xs] for kk, xs in fs.args.items()}
        facts.append(f)
    # provenance
    uprov = []
    cur = 0
    ranges: dict[int, list[int]] = {}
    for (p, ui), (a, b) in zip(parts, spans, strict=True):
        if ui >= 0:
            r = ranges.setdefault(ui, [a, b])
            r[1] = b
    bs_all = char_to_byte_offsets(text, [tuple(ranges[i]) for i in sorted(ranges)])
    for (i, _), (bs, be) in zip(sorted(ranges.items()), bs_all, strict=True):
        u = unit_order[i]
        uprov.append({"kind": u.kind, "bank_id": u.bank_id, "fills": u.fills, "flags": u.flags, "byte_start": bs, "byte_end": be,
                      "edits": u.edits, "facts": [ids[f.key] for f in u.facts]})
        cur = max(cur, be)
    glue = []
    gl = [(a, b, p.text) for (p, ui), (a, b) in zip(parts, spans, strict=True) if ui < 0]
    gb = char_to_byte_offsets(text, [(a, b) for a, b, _ in gl])
    for (a, b, t), (bs, be) in zip(gl, gb, strict=True):
        glue.append([bs, be, t])
    return text, facts, uprov, glue, ids
