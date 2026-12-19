"""noise.py -- inject mistakes into the *text* of a generated record, never into its labels.

Every operation works on units and pieces (see ``render.py``), so a labelled span is always
recomputed from the pieces that carry it; a perturbation cannot leave a span pointing at the
wrong bytes.  What each operation may touch:

======================  =============================================================================
operation               touches
======================  =============================================================================
``typo``                letters inside *mined bank words* (never a slot fill, never a link trigger)
``abbrev``              a full form replaced by the abbreviation real articles define for it
``punct``               a sentence-final full stop, or one comma, of a mined sentence
``distract``            inserts a real sentence about an *irrelevant* drug or a lab result
``reorder``             the order of sections (heading + body together) or of two adjacent sentences
``duplicate``           a second, *labelled* copy of one sentence (same facts, fresh ids)
======================  =============================================================================

Entity spans (drug, event, dose, route, duration, onset, age, sex, disorder, link trigger) are
protected pieces: their bytes are never edited, only shifted.  Item-sentence spans *can* lose a
letter to a typo; the clean text of every edited item span is kept in ``meta.noise.edited_items`` so
that the label can still be re-derived from the clean sentence.  Harder negation and hedging are
not an edit: they are a *selection* of mined sentences whose own wording is negated or hedged
(``synth.py --hard-rate``).

Labels are never touched here; ``synth.py --label-noise RATE`` is a separate, off-by-default step.

Every text edit goes through ``render.edit_piece``, which logs it on its unit as ``{op, at, before,
after}`` (``provenance.units[].edits``).  ``verify_dataset.py`` does not trust that log: it replays each
edit on the re-rendered bank sentence and asks ``edit_problem`` (below) whether this module could have
made it.  The generator therefore holds itself to the same rules the verifier enforces: a typo or an
abbreviation is applied only to a *whole* word of the unit and never to a stretch an earlier edit wrote,
and the per-record counts never exceed ``RECORD_EDIT_LIMITS``.
"""

from __future__ import annotations

import random
import re
from dataclasses import dataclass

from phrasebank.bank import Bank
from render import Case, KeyGen, Section, Unit, clone_unit, edit_piece, make_unit

# physical neighbours on a QWERTY keyboard: a code table, not language
QWERTY = {c: n for c, n in zip("qwertyuiopasdfghjklzxcvbnm", [
    "wa", "qes", "wrd", "etf", "ryg", "tuh", "yij", "uok", "ipl", "op", "qwsz", "aedxz", "swfcx", "dgvcr", "fhbvt", "gjnbm",
    "hkmn", "jlm", "ko", "zsx", "xdc", "cfv", "vgb", "bhn", "nj", "mk"], strict=True)}


@dataclass
class NoiseConfig:
    profile: str = "standard"
    typo: float = 0.35
    abbrev: float = 0.30
    punct: float = 0.35
    distract: float = 0.40
    reorder: float = 0.25
    duplicate: float = 0.20


PROFILES = {"none": NoiseConfig("none", 0, 0, 0, 0, 0, 0), "standard": NoiseConfig()}


def _editable(sections: list[Section]):
    for si, sec in enumerate(sections):
        for ui, u in enumerate(sec.units):
            for p in u.pieces:
                if p.kind == "bank" and p.editable:
                    yield si, ui, u, p


def typo_word(w: str, rng: random.Random) -> tuple[str, str]:
    """One character-level mistake in ``w`` (kept off the first letter); never returns ``w`` itself."""
    for _ in range(20):
        out, kind = _typo_once(w, rng)
        if out != w:
            return out, kind
    return w[:1] + w[1] + w[1:], "double"  # always differs: a repeated letter


def _typo_once(w: str, rng: random.Random) -> tuple[str, str]:
    i = rng.randrange(1, len(w) - 1)
    kind = rng.choice(["swap", "drop", "double", "neighbour"])
    if kind == "swap":
        return w[:i] + w[i + 1] + w[i] + w[i + 2:], kind
    if kind == "drop":
        return w[:i] + w[i + 1:], kind
    if kind == "double":
        return w[:i] + w[i] + w[i:], kind
    near = QWERTY.get(w[i].lower())
    if not near:
        return w[:i] + w[i + 1:], "drop"
    c = rng.choice(near)
    return w[:i] + (c.upper() if w[i].isupper() else c) + w[i + 1:], kind


# ---------------------------------------------------------------------------
# What a logged edit may be.  ``verify_dataset.py`` must not trust a record's own edit list: an edit
# {"op": "typo", "before": <a whole sentence>, "after": <anything>} would let arbitrary prose into a
# training record while still "replaying".  So the verifier asks this module, which *makes* the edits,
# whether each logged edit is one it could have made.
#
#   op       before                                   after
#   -------  ---------------------------------------  ------------------------------------------------
#   typo     one whole word, 5-64 ASCII letters       one swap / drop / double / keyboard-neighbour
#                                                     change, never on the first letter
#   abbrev   a bank abbreviation's full form          that abbreviation, exactly; a whole word
#            (case-insensitive)
#   punct    the unit's final "."                     "" (the full stop dropped)
#   punct    ", "                                     " " (a comma dropped)
#
# "Whole word": the characters either side, in the unit text, are not letters (``str.isalpha``).  An
# edit never overlaps a stretch an earlier edit wrote (four valid one-letter typos could otherwise turn
# "without" into "with").  Which *piece* an edit may touch (mined text, or the final full stop's own
# piece; never a slot fill or a link trigger) is checked by the verifier, which knows the pieces.
# ---------------------------------------------------------------------------
TYPO_COUNTS = (1, 2, 3)  # typos attempted per record (rng.choice)
ABBREV_MAX = 2  # abbreviations per record
STOP_COUNTS = (1, 2)  # full stops dropped per record (rng.choice)
#: the most edits of each kind ``apply_noise`` makes in one *record* (the verifier allows no more)
RECORD_EDIT_LIMITS = {"typo": max(TYPO_COUNTS), "abbrev": ABBREV_MAX, "punct:full_stop": max(STOP_COUNTS), "punct:comma": 1}
TYPO_WORD = re.compile(r"[A-Za-z]{5,64}")
EDIT_KEYS = {"op", "at", "before", "after"}


def typo_outputs(w: str) -> set[str]:
    """Every string ``typo_word(w, rng)`` can return, for any ``rng``."""
    out = set()
    for i in range(1, len(w) - 1):
        out.add(w[:i] + w[i + 1] + w[i] + w[i + 2:])  # swap
        out.add(w[:i] + w[i + 1:])  # drop
        out.add(w[:i] + w[i] + w[i:])  # double
        for c in QWERTY.get(w[i].lower(), ""):
            out.add(w[:i] + (c.upper() if w[i].isupper() else c) + w[i + 1:])  # neighbour
    out.discard(w)
    return out


def edit_kind(edit: dict) -> str:
    """The ``RECORD_EDIT_LIMITS`` key of a (well-formed) edit."""
    if edit["op"] == "punct":
        return "punct:full_stop" if edit["before"] == "." else "punct:comma"
    return edit["op"]


def whole_word(text: str, start: int, end: int) -> bool:
    """``text[start:end]`` is not glued to a letter on either side."""
    return not (start > 0 and text[start - 1].isalpha()) and not (end < len(text) and text[end].isalpha())


def overlaps(start: int, end: int, edited: list[tuple[int, int]]) -> bool:
    return any(start < e and s < end for s, e in edited)


def edit_problem(edit: object, text: str, abbreviations: dict[str, set[str]],
                 edited: list[tuple[int, int]] = ()) -> str | None:
    """Why ``edit`` is not an edit this module can make on ``text`` (the unit text just before the
    edit), or None.  ``abbreviations`` maps a lower-cased full form to the abbreviations defined for it;
    ``edited`` holds the [start, end) ranges of ``text`` that earlier edits wrote (never edited again)."""
    if not isinstance(edit, dict) or set(edit) != EDIT_KEYS:
        return "edit_fields"
    op, at, before, after = edit["op"], edit["at"], edit["before"], edit["after"]
    if type(at) is not int or not isinstance(op, str) or not isinstance(before, str) or not isinstance(after, str):
        return "edit_field_types"
    if not before or not (0 <= at <= len(text) - len(before)) or text[at:at + len(before)] != before:
        return "edit_does_not_apply"
    if overlaps(at, at + len(before), list(edited)):
        return "edit_overlaps_an_earlier_edit"
    if op == "typo":
        if not TYPO_WORD.fullmatch(before) or after not in typo_outputs(before):
            return "typo_not_a_single_slip"
        if not whole_word(text, at, at + len(before)):
            return "typo_not_a_whole_word"
        return None
    if op == "abbrev":
        if after not in abbreviations.get(before.lower(), ()):
            return "abbrev_not_in_bank"
        if not whole_word(text, at, at + len(before)):
            return "abbrev_inside_a_word"
        return None
    if op == "punct":
        if (before, after) == (".", "") and at == len(text) - 1:
            return None
        if (before, after) == (", ", " "):
            return None
        return "punct_not_a_noise_edit"
    return "unknown_edit_op"


def edited_ranges(u: Unit) -> list[tuple[int, int]]:
    """[start, end) ranges of the unit's current text that its logged edits wrote."""
    out: list[tuple[int, int]] = []
    for e in u.edits:
        at, d = e["at"], len(e["after"]) - len(e["before"])
        out = [(s + d, x + d) if s >= at + len(e["before"]) else (s, x) for s, x in out] + [(at, at + len(e["after"]))]
    return out


def _offset(u: Unit, p) -> int:
    off = 0
    for q in u.pieces:
        if q is p:
            return off
        off += len(q.text)
    raise ValueError("piece not in unit")


def _usable(u: Unit, p, start: int, end: int) -> bool:
    """A whole word of the unit that no earlier edit wrote (what ``edit_problem`` will demand)."""
    off = _offset(u, p)
    return whole_word(u.text, off + start, off + end) and not overlaps(off + start, off + end, edited_ranges(u))


def apply_noise(sections: list[Section], case: Case, bank: Bank, rng: random.Random, keys: KeyGen, cfg: NoiseConfig) -> list[dict]:
    """Perturb ``sections`` in place; return the log of what was done (goes to ``meta.noise.ops``)."""
    ops: list[dict] = []
    # -- structure first (so text-level edits see every sentence) -----------------------------------
    if rng.random() < cfg.duplicate:
        cands = [(si, ui) for si, s in enumerate(sections) for ui, u in enumerate(s.units) if u.kind in ("structural", "item", "trap")]
        if cands:
            si, ui = rng.choice(cands)
            copy_ = clone_unit(sections[si].units[ui], keys)
            tj, uj = rng.choice([(a, b) for a, s in enumerate(sections) for b in range(len(s.units) + 1)])
            sections[tj].units.insert(uj, copy_)
            ops.append({"op": "duplicate", "bank_id": copy_.flags["duplicate_of"], "at_section": tj, "at_index": uj})
    if rng.random() < cfg.distract:
        for _ in range(rng.choice([1, 1, 2])):
            has_obj_no = any(f.predicate == "objective_evidence" and f.value == "no" for s in sections for u in s.units for f in u.facts)
            pool = [e for e in bank.distractors if (e["distractor_kind"] != "lab" or not has_obj_no) and case.usable(e)]
            if not pool:
                break
            e = rng.choice(pool)
            if e["distractor_kind"] == "other_drug":
                others = [p for p in bank.pairs if p["drug"].lower() != case.drug.lower()]
                other = rng.choice(others)
                case.cdrug, case.cdrug_id = other["drug"], other["id"]
            u = make_unit(e, "distractor", case, keys)
            tj = rng.randrange(len(sections))
            uj = rng.randrange(len(sections[tj].units) + 1)
            sections[tj].units.insert(uj, u)
            ops.append({"op": "distract", "bank_id": e["id"], "kind": e["distractor_kind"], "at_section": tj, "at_index": uj})
    if rng.random() < cfg.reorder:
        if len(sections) >= 2:
            rng.shuffle(sections)
            ops.append({"op": "reorder", "what": "sections"})
        else:
            us = sections[0].units
            if len(us) >= 3:
                i = rng.randrange(len(us) - 1)
                us[i], us[i + 1] = us[i + 1], us[i]
                ops.append({"op": "reorder", "what": "adjacent_sentences", "index": i})
    from render import snapshot_item_quotes  # noqa: PLC0415
    snapshot_item_quotes(sections)  # clean item quotes, taken after structure and before text edits
    # -- text level --------------------------------------------------------------------------------
    if rng.random() < cfg.typo:
        cands = [(si, ui, u, p) for si, ui, u, p in _editable(sections) if re.search(r"[A-Za-z]{5,}", p.text)]
        for _ in range(rng.choice(TYPO_COUNTS)):
            if not cands:
                break
            si, ui, u, p = rng.choice(cands)
            words = [m for m in re.finditer(r"[A-Za-z]{5,}", p.text)]
            if not words:
                continue
            m = rng.choice(words)
            if not TYPO_WORD.fullmatch(m.group(0)) or not _usable(u, p, m.start(), m.end()):
                continue  # part of a longer word, or a word an earlier typo already changed: no chained edits
            new, kind = typo_word(m.group(0), rng)
            edit_piece(u, p, m.start(), m.end(), new, "typo")
            ops.append({"op": "typo", "kind": kind, "bank_id": u.bank_id, "word_before": m.group(0), "word_after": new})
    if rng.random() < cfg.abbrev and bank.abbreviations:
        order = list(bank.abbreviations)
        rng.shuffle(order)
        done = 0
        for ab in order:
            rx = re.compile(r"(?<![A-Za-z])" + re.escape(ab["full"]) + r"(?![A-Za-z])", re.I)
            hit = next(((u, p, m) for _, _, u, p in _editable(sections) for m in rx.finditer(p.text)
                        if _usable(u, p, m.start(), m.end())), None)
            if hit:
                u, p, m = hit
                edit_piece(u, p, m.start(), m.end(), ab["abbr"], "abbrev")
                ops.append({"op": "abbrev", "abbreviation_id": ab["id"], "bank_id": u.bank_id})
                done += 1
                if done >= ABBREV_MAX:
                    break
    if rng.random() < cfg.punct:
        cands = [(u, p) for s in sections for u in s.units for p in u.pieces if p.kind == "punct" and p.text]
        for u, p in rng.sample(cands, min(len(cands), rng.choice(STOP_COUNTS))):
            edit_piece(u, p, 0, len(p.text), "", "punct")
            ops.append({"op": "punct", "what": "full_stop", "bank_id": u.bank_id})
        commas = [(u, p) for _, _, u, p in _editable(sections) if ", " in p.text
                  and not overlaps(_offset(u, p) + p.text.find(", "), _offset(u, p) + p.text.find(", ") + 2, edited_ranges(u))]
        if commas and rng.random() < 0.5:
            u, p = rng.choice(commas)
            i = p.text.find(", ")
            edit_piece(u, p, i, i + 2, " ", "punct")
            ops.append({"op": "punct", "what": "comma", "bank_id": u.bank_id})
    return ops
