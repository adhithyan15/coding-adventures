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
        for _ in range(rng.choice([1, 1, 2])):
            cands = [(u, p, m) for u, p in _editable(sections) for m in re.finditer(r"[A-Za-z]{5,}", p.text)]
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
            hit = next(((u, p, m) for u, p in _editable(sections) for m in [rx.search(p.text)] if m), None)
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
        commas = [(u, p, i) for u, p in _editable(sections) for i in [p.text.find(", ")] if i >= 0]
        if commas and rng.random() < 0.5:
            u, p, i = rng.choice(commas)
            edit_piece(u, p, i, i + 2, " ", "punct")
            ops.append({"op": "punct", "what": "comma", "bank_id": u.bank_id})
    return ops
