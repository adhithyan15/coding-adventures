"""noise.py -- put mistakes into the *text* of a generated record, never into its labels.

Every operation works on sections, units and pieces (``render.py``), so a labelled span is always
recomputed from the pieces that carry it; a perturbation cannot leave a span pointing at the
wrong bytes.  Adapted from ADJ106's ``noise.py``.

==============  ===================================================================================
operation       what it does
==============  ===================================================================================
``typo``        one character-level slip (swap, drop, double, keyboard neighbour) inside a word of
                five or more letters of a mined sentence, never its first letter
``abbrev``      a full form replaced by the abbreviation real articles define for it
                (``abbreviations.jsonl.gz``: "shortness of breath" -> "SOB" only if articles do)
``punct``       a sentence's own full stop dropped, or one ", " turned into " "
``distract``    a mined distractor (no chest-pain concept) or trap (a test named with no result)
                inserted: no label
``reorder``     two adjacent sentences of a section swapped (contradiction notes keep their order)
``duplicate``   a second, *labelled* copy of a fact sentence (same facts, fresh keys)
==============  ===================================================================================

Each text edit is logged on its unit (offset, before, after) by ``render.edit_piece``; the clean
span text of every fact is snapshotted before the first text edit (``meta.noise.edited``).  Labels
are never changed here.  The typo table below is a keyboard layout, not language.
"""

from __future__ import annotations

import collections
import random
import re
from dataclasses import dataclass

from phrasebank.bank import Bank
from render import KeyGen, Section, clone_unit, edit_piece, make_unit, snapshot_quotes

QWERTY = {c: n for c, n in zip("qwertyuiopasdfghjklzxcvbnm", [
    "wa", "qes", "wrd", "etf", "ryg", "tuh", "yij", "uok", "ipl", "op", "qwsz", "aedxz", "swfcx", "dgvcr", "fhbvt", "gjnbm",
    "hkmn", "jlm", "ko", "zsx", "xdc", "cfv", "vgb", "bhn", "nj", "mk"], strict=True)}


@dataclass
class NoiseConfig:
    profile: str = "standard"
    typo: float = 0.30
    abbrev: float = 0.25
    punct: float = 0.30
    distract: float = 0.45
    reorder: float = 0.25
    duplicate: float = 0.12


PROFILES = {"none": NoiseConfig("none", 0, 0, 0, 0, 0, 0), "standard": NoiseConfig()}


def _editable(sections: list[Section]):
    for sec in sections:
        for u in sec.units:
            for p in u.pieces:
                if p.kind == "bank" and p.editable:
                    yield u, p


def typo_word(w: str, rng: random.Random) -> tuple[str, str]:
    """One character-level mistake in ``w`` (never on the first letter); never returns ``w`` itself."""
    for _ in range(20):
        out, kind = _typo_once(w, rng)
        if out != w:
            return out, kind
    return w[:1] + w[1] + w[1:], "double"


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
# training record while still "replaying".  So the verifier asks this module, which *makes* the
# edits, whether each logged edit is one it could have made.
#
#   op       before                                   after
#   -------  ---------------------------------------  ------------------------------------------------
#   typo     one word, 5+ ASCII letters               one swap / drop / double / keyboard-neighbour
#                                                     change, never on the first letter
#   abbrev   a bank abbreviation's full form          that abbreviation, exactly; not glued to a
#            (case-insensitive)                       neighbouring letter or hyphen
#   punct    the unit's final "."                     "" (the full stop dropped)
#   punct    ", "                                     " " (a comma dropped)
# ---------------------------------------------------------------------------
#: the most edits of each kind ``apply_noise`` makes in one *record* (the verifier allows no more)
MAX_TYPOS = 2
RECORD_EDIT_LIMITS = {"typo": MAX_TYPOS, "abbrev": 1, "punct:full_stop": 1, "punct:comma": 1}
MAX_EDITS_PER_UNIT = sum(RECORD_EDIT_LIMITS.values())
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
    if any(at < e and s < at + len(before) for s, e in edited):
        return "edit_overlaps_an_earlier_edit"
    left = text[at - 1] if at > 0 else ""
    right = text[at + len(before)] if at + len(before) < len(text) else ""
    if op == "typo":
        if not TYPO_WORD.fullmatch(before) or after not in typo_outputs(before):
            return "typo_not_a_single_slip"
        if re.fullmatch(r"[A-Za-z]", left) or re.fullmatch(r"[A-Za-z]", right):
            return "typo_not_a_whole_word"
        return None
    if op == "abbrev":
        if after not in abbreviations.get(before.lower(), ()):
            return "abbrev_not_in_bank"
        if re.fullmatch(r"[A-Za-z-]", left) or re.fullmatch(r"[A-Za-z-]", right):  # apply_noise's look-arounds
            return "abbrev_inside_a_word"
        return None
    if op == "punct":
        if (before, after) == (".", "") and at == len(text) - 1:
            return None
        if (before, after) == (", ", " "):
            return None
        return "punct_not_a_noise_edit"
    return "unknown_edit_op"


def _fresh(p, start: int, end: int) -> bool:
    """No earlier edit wrote any of ``p.text[start:end]``."""
    return not any(start < e and s < end for s, e in p.edited)


def _whole_word(u, p, start: int, end: int) -> bool:
    """``p.text[start:end]`` is a whole word of the *unit*: a piece boundary may fall inside a word."""
    off = 0
    for q in u.pieces:
        if q is p:
            break
        off += len(q.text)
    text = u.text
    a, b = off + start, off + end
    return not (a > 0 and re.fullmatch(r"[A-Za-z]", text[a - 1])) and not (b < len(text) and re.fullmatch(r"[A-Za-z]", text[b]))


def _gender_ok(entry: dict, sex: str) -> bool:
    return entry.get("gender") in (None, sex)


def apply_noise(sections: list[Section], bank: Bank, sex: str, used: set[str], rng: random.Random, keys: KeyGen,
                cfg: NoiseConfig, contradiction: bool, usage: collections.Counter, max_reuse: int) -> list[dict]:
    """Perturb ``sections`` in place; return the log (``meta.noise.ops``)."""
    ops: list[dict] = []
    # -- structure ----------------------------------------------------------------------------------
    if rng.random() < cfg.duplicate:
        cands = [(si, ui) for si, s in enumerate(sections) for ui, u in enumerate(s.units)
                 if u.kind == "fact" and not any(f.contradiction_group for f in u.facts)]
        if cands:
            si, ui = rng.choice(cands)
            c = clone_unit(sections[si].units[ui], keys)
            at = rng.randrange(len(sections[si].units) + 1)
            sections[si].units.insert(at, c)
            ops.append({"op": "duplicate", "bank_id": c.bank_id, "at_section": si, "at_index": at})
    if rng.random() < cfg.distract:
        for _ in range(rng.choice([1, 1, 2])):
            pool_name = "traps" if rng.random() < 0.2 and bank.traps else "distractors"
            pool = [e for e in getattr(bank, pool_name) if _gender_ok(e, sex) and e["id"] not in used
                    and usage[e["id"]] < max_reuse]
            if not pool:
                continue
            e = rng.choice(pool)
            used.add(e["id"])
            usage[e["id"]] += 1
            si = rng.randrange(len(sections))
            at = rng.randrange(len(sections[si].units) + 1)
            sections[si].units.insert(at, make_unit(e, keys))
            ops.append({"op": "distract", "bank_id": e["id"], "kind": e["kind"], "at_section": si, "at_index": at})
    if rng.random() < cfg.reorder and not contradiction:
        cands = [s for s in sections if len(s.units) >= 3]
        if cands:
            us = rng.choice(cands).units
            i = rng.randrange(1, len(us) - 1)  # never moves the opening sentence of a section
            us[i], us[i + 1] = us[i + 1], us[i]
            ops.append({"op": "reorder", "what": "adjacent_sentences", "index": i})
    snapshot_quotes(sections)
    # -- text ---------------------------------------------------------------------------------------
    if rng.random() < cfg.typo:
        for _ in range(rng.choice([1, 1, MAX_TYPOS])):
            cands = [(u, p, m) for u, p in _editable(sections) for m in re.finditer(r"[A-Za-z]{5,}", p.text)
                     if _whole_word(u, p, m.start(), m.end()) and _fresh(p, m.start(), m.end())]
            if not cands:
                break
            u, p, m = rng.choice(cands)
            new, kind = typo_word(m.group(0), rng)
            edit_piece(u, p, m.start(), m.end(), new, "typo")
            ops.append({"op": "typo", "kind": kind, "bank_id": u.bank_id, "before": m.group(0), "after": new})
    if rng.random() < cfg.abbrev and bank.abbreviations:
        order = list(bank.abbreviations)
        rng.shuffle(order)
        for ab in order:
            rx = re.compile(r"(?<![A-Za-z-])" + re.escape(ab["full"]) + r"(?![A-Za-z-])", re.I)
            hit = next(((u, p, m) for u, p in _editable(sections) for m in rx.finditer(p.text)
                        if _fresh(p, m.start(), m.end())), None)
            if hit:
                u, p, m = hit
                edit_piece(u, p, m.start(), m.end(), ab["abbr"], "abbrev")
                ops.append({"op": "abbrev", "abbreviation_id": ab["id"], "bank_id": u.bank_id})
                break
    if rng.random() < cfg.punct:
        stops = [(u, p) for s in sections for u in s.units for p in u.pieces if p.kind == "punct" and p.text == "."]
        if stops:
            u, p = rng.choice(stops)
            edit_piece(u, p, 0, 1, "", "punct")
            ops.append({"op": "punct", "what": "full_stop", "bank_id": u.bank_id})
        commas = [(u, p, i) for u, p in _editable(sections) for i in [p.text.find(", ")] if i >= 0 and _fresh(p, i, i + 2)]
        if commas and rng.random() < 0.5:
            u, p, i = rng.choice(commas)
            edit_piece(u, p, i, i + 2, " ", "punct")
            ops.append({"op": "punct", "what": "comma", "bank_id": u.bank_id})
    return ops
