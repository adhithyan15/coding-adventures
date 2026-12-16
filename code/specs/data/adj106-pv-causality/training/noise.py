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
"""

from __future__ import annotations

import random
import re
from dataclasses import dataclass

from phrasebank.bank import Bank
from render import Case, KeyGen, Section, clone_unit, make_unit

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
                others = [p["drug"] for p in bank.pairs if p["drug"].lower() != case.drug.lower()]
                case.cdrug = rng.choice(others)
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
        for _ in range(rng.choice([1, 2, 3])):
            if not cands:
                break
            si, ui, u, p = rng.choice(cands)
            words = [m for m in re.finditer(r"[A-Za-z]{5,}", p.text)]
            if not words:
                continue
            m = rng.choice(words)
            new, kind = typo_word(m.group(0), rng)
            p.text = p.text[:m.start()] + new + p.text[m.end():]
            u.flags.setdefault("edited", []).append("typo")
            ops.append({"op": "typo", "kind": kind, "bank_id": u.bank_id, "word_before": m.group(0), "word_after": new})
    if rng.random() < cfg.abbrev and bank.abbreviations:
        order = list(bank.abbreviations)
        rng.shuffle(order)
        done = 0
        for ab in order:
            rx = re.compile(r"(?<![A-Za-z])" + re.escape(ab["full"]) + r"(?![A-Za-z])", re.I)
            hit = next(((u, p) for _, _, u, p in _editable(sections) if rx.search(p.text)), None)
            if hit:
                u, p = hit
                p.text = rx.sub(ab["abbr"], p.text, count=1)
                u.flags.setdefault("edited", []).append("abbrev")
                ops.append({"op": "abbrev", "abbreviation_id": ab["id"], "bank_id": u.bank_id})
                done += 1
                if done >= 2:
                    break
    if rng.random() < cfg.punct:
        cands = [(u, p) for s in sections for u in s.units for p in u.pieces if p.kind == "punct" and p.text]
        for u, p in rng.sample(cands, min(len(cands), rng.choice([1, 2]))):
            p.text = ""
            u.flags.setdefault("edited", []).append("punct")
            ops.append({"op": "punct", "what": "full_stop", "bank_id": u.bank_id})
        commas = [(u, p) for _, _, u, p in _editable(sections) if ", " in p.text]
        if commas and rng.random() < 0.5:
            u, p = rng.choice(commas)
            p.text = p.text.replace(", ", " ", 1)
            u.flags.setdefault("edited", []).append("punct")
            ops.append({"op": "punct", "what": "comma", "bank_id": u.bank_id})
    return ops
