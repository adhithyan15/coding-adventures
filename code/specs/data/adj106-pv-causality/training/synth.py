"""synth.py -- fact-first generator for the template tier, built only from mined phrase banks.

    python3 synth.py --n 3000 --seed 106 --out data/template.jsonl.gz [--noise standard|none] [--label-noise 0.0]

THE RULE (repo owner, 2026-12-16): every natural-language sentence or phrase in a training set comes from
licensed real text, an open-weights model whose licence permits training on its outputs, or the owner.
This file therefore contains **no sentence or phrase**.  Claude-written code only

* *selects* mined sentences (``phrasebank/bank.py``),
* *slot-fills* them with mined values of the same shape (``render.py``),
* *orders* them (and may reorder them, ``noise.py``), and
* *perturbs* them (typos, abbreviations, missing punctuation, distractors, duplicates; ``noise.py``).

"Fact-first" still holds: (1) sample a *case* -- a mined (drug, event) pair, an age and sex, and for each
Naranjo item either "not reported" or a value; (2) choose a mined sentence for every fact; (3) render, and
derive each labelled span from the pieces that carry it.  The label of an item span is the label the
miner derived for the *real sentence* it was copied from (cue grammar + an independent second classifier,
or the authors' own table), so the labels are exact relative to the mining, and the text is real.

What changed relative to the first template tier (70 hand-written phrasings):

* an item value whose bank has fewer than ``bank.MIN_BANK`` sentences is **never generated**; the
  generator does not invent text to fill a thin bank (see ``DATASET.md`` for which values are affected);
* item sentences may now name the suspect drug and the event (they are slotted), and every such
  mention is labelled;
* negated drug->event links and ``no_subject`` abstentions are no longer generated: no mined sentence
  supports them (PHEE annotates only asserted links);
* gold is recomputed by ``rulebook/naranjo.py`` from the *final* facts (after noise), so a duplicated
  or contradictory sentence is reflected in the gold, never papered over.

Gold per record (``meta.gold``) comes from the facts; ``meta.sampled_items`` records what the sampler
intended, and ``test_synth.py`` re-derives the score from those by arithmetic written separately.
"""

from __future__ import annotations

import argparse
import gzip
import json
import random
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "rulebook"))
sys.path.insert(0, str(HERE))

import naranjo  # noqa: E402
from common import DataError, dumps, sha256_hex, verify_record  # noqa: E402
from noise import PROFILES, apply_noise  # noqa: E402
from phrasebank.bank import MIN_BANK, Bank  # noqa: E402
from render import AGE_MAX, AGE_MIN, Case, KeyGen, Section, assemble, header_unit, make_unit  # noqa: E402

# Per-item probability that the text reports it at all; favourable value for a "likely causal" case.
P_REPORTED = {"temporal_sequence": 0.93, "dechallenge": 0.75, "rechallenge": 0.35, "alternative_causes": 0.85,
              "placebo_given": 0.04, "drug_level_toxic": 0.12, "dose_response": 0.15,
              "previous_similar_reaction": 0.2, "objective_evidence": 0.55, "prior_literature_reports": 0.3}
FAVOURABLE = {"temporal_sequence": "compatible", "dechallenge": "positive", "rechallenge": "positive",
              "alternative_causes": "absent", "placebo_given": "no_reaction", "drug_level_toxic": "toxic",
              "dose_response": "yes", "previous_similar_reaction": "yes", "objective_evidence": "yes",
              "prior_literature_reports": "yes"}
ANSWER = {pred: vmap for _, pred, vmap in naranjo.ITEMS}  # predicate -> value -> yes/no/dk
CASE_HEADER = ("case", "history", "patient", "report", "presentation")
ITEM_HEADER = ("discussion", "outcome", "follow", "course", "management", "comment", "result")


def pick_header(bank: Bank, words: tuple[str, ...], rng: random.Random) -> dict | None:
    pool = [h for h in bank.headers if any(w in h["text"].lower() for w in words)]
    return rng.choice(pool) if pool else None


def sample_items(bank: Bank, rng: random.Random, likely: bool, sparse: bool) -> dict[str, str]:
    usable = bank.usable_item_values()
    items: dict[str, str] = {}
    for pred, p in P_REPORTED.items():
        vals = usable.get(pred)
        if not vals or rng.random() >= p * (0.35 if sparse else 1.0):
            continue
        fav = FAVOURABLE[pred] if FAVOURABLE[pred] in vals else rng.choice(vals)
        others = [v for v in vals if v != fav]
        items[pred] = fav if (not others or rng.random() < (0.85 if likely else 0.2)) else rng.choice(others)
    return items


def choose_entry(bank: Bank, key: tuple[str, str], case: Case, rng: random.Random, hard_rate: float) -> dict | None:
    pool = [e for e in bank.items[key] if case.usable(e)]
    if not pool:
        return None
    if rng.random() < hard_rate:  # harder negation / hedging: prefer mined sentences that are negated or hedged
        hard = [e for e in pool if e["neg"] or e["hedge"]]
        if hard:
            pool = hard
    return rng.choice(pool)


def sample_case(bank: Bank, rng: random.Random) -> Case:
    pair = rng.choices(bank.pairs, weights=[p["n"] ** 0.5 for p in bank.pairs])[0]
    others = [p for p in bank.pairs if p["drug"].lower() != pair["drug"].lower()]
    other = rng.choice(others)
    return Case(bank=bank, rng=rng, drug=pair["drug"], ae=pair["ae"], cdrug=other["drug"], age=rng.randint(AGE_MIN, AGE_MAX),
                sex="f" if rng.random() < 0.5 else "m", pair_id=pair["id"], cdrug_id=other["id"])


def build_one(bank: Bank, seed: int, i: int, noise: str, hard_rate: float, label_noise: float) -> dict:
    rng = random.Random(f"{seed}:{i}")
    case = sample_case(bank, rng)
    keys = KeyGen()
    likely = rng.random() < 0.65
    sparse = rng.random() < 0.15
    wanted = sample_items(bank, rng, likely, sparse)
    contradiction = None
    if wanted and rng.random() < 0.06:
        contradiction = rng.choice(sorted(wanted))

    # -- structural sentences: one or two PHEE sentences that name the event (and its link) --------------
    usable = [e for e in bank.structural if case.usable(e)]
    with_age = [e for e in usable if "AGE" in e["signature"]]
    first = rng.choice(with_age if with_age and rng.random() < 0.5 else usable)
    structural = [first]
    if rng.random() < 0.3:
        structural.append(rng.choice([e for e in usable if e is not first and "AGE" not in e["signature"]] or usable))
    body = [make_unit(e, "structural", case, keys) for e in structural]

    # -- item sentences ----------------------------------------------------------------------------------
    rendered: dict[str, str] = {}
    item_units = []
    for pred, val in sorted(wanted.items()):
        e = choose_entry(bank, (pred, val), case, rng, hard_rate)
        if e is None:
            continue  # no mined sentence usable for this case's pronouns: the item is simply not reported
        rendered[pred] = val
        item_units.append(make_unit(e, "item", case, keys, item=(pred, val)))
    if contradiction in rendered:
        pool = [v for v in bank.usable_item_values()[contradiction]
                if ANSWER[contradiction][v] != ANSWER[contradiction][rendered[contradiction]]]
        e = choose_entry(bank, (contradiction, rng.choice(pool)), case, rng, hard_rate) if pool else None
        if e is not None:
            second = next(v for v in pool if e in bank.items[(contradiction, v)])
            item_units.append(make_unit(e, "item", case, keys, item=(contradiction, second)))
        else:
            contradiction = None
    else:
        contradiction = None
    rng.shuffle(item_units)
    traps = [make_unit(t, "trap", case, keys) for t in rng.sample([t for t in bank.traps if case.usable(t)], rng.choice([0, 1, 1, 2]))]
    for t in traps:
        item_units.insert(rng.randrange(len(item_units) + 1), t)

    h1 = pick_header(bank, CASE_HEADER, rng) if rng.random() < 0.5 else None
    h2 = pick_header(bank, ITEM_HEADER, rng) if rng.random() < 0.5 else None
    sections = [Section(header_unit(h1) if h1 else None, body)]
    if item_units:
        sections.append(Section(header_unit(h2) if h2 else None, item_units))

    ops = apply_noise(sections, case, bank, random.Random(f"{seed}:{i}:noise"), keys, PROFILES[noise])
    text, facts, uprov, glue, key_ids = assemble(sections)

    edited = {key_ids[f.key]: f.clean_quote for s in sections for u in s.units for f in u.facts
              if f.clean_quote is not None and f.key in key_ids}
    for f in facts:
        if f["id"] in edited and edited[f["id"]] == f["quote"]:
            del edited[f["id"]]
    gold = {"naranjo": naranjo.assess_naranjo(facts), "who_umc": naranjo.assess_who_umc(facts)}

    # -- optional label noise (a separate, off-by-default robustness experiment) ----------------------------
    lrng = random.Random(f"{seed}:{i}:label-noise")
    flipped = []
    gold_clean = None
    if label_noise > 0:
        gold_clean = gold
        for f in facts:
            if f["predicate"] in naranjo.ITEM_PREDICATES and lrng.random() < label_noise:
                alt = [v for v in ANSWER[f["predicate"]] if v != f["value"]]
                new = lrng.choice(alt)
                flipped.append({"fact": f["id"], "from": f["value"], "to": new})
                f["value"] = new
        gold = {"naranjo": naranjo.assess_naranjo(facts), "who_umc": naranjo.assess_who_umc(facts)}

    split = ("test" if (h := int(sha256_hex(f"adj106-split:{seed}:{i}".encode())[:8], 16) % 100) < 5
             else "validation" if h < 10 else "train")
    meta = {"sampled_items": rendered, "contradiction": contradiction, "likely": likely, "sparse": sparse, "gold": gold,
            "pair_id": case.pair_id, "case": {"age": case.age, "sex": case.sex},
            "noise": {"profile": noise, "ops": ops, "edited_items": edited}}
    if gold_clean is not None:
        meta["gold_clean"] = gold_clean
    r = {"id": f"tpl-{seed}-{i:05d}", "tier": "template", "split": split, "text": text,
         "text_sha256": sha256_hex(text.encode("utf-8")), "facts": facts, "meta": meta,
         "provenance": {"generator": "synth.py", "seed": seed, "index": i, "bank": "data/phrasebank", "units": uprov,
                        "glue": glue, "label_noise": {"rate": label_noise, "flipped": flipped}, "hard_rate": hard_rate}}
    if p := verify_record(r):
        raise DataError(f"{r['id']}: {p}")
    return r


def build(n: int, seed: int, bank: Bank | None = None, noise: str = "standard", hard_rate: float = 0.25,
          label_noise: float = 0.0) -> list[dict]:
    bank = bank or Bank.load()
    return [build_one(bank, seed, i, noise, hard_rate, label_noise) for i in range(n)]


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--n", type=int, default=3000)
    ap.add_argument("--seed", type=int, default=106)
    ap.add_argument("--out", required=True)
    ap.add_argument("--bank", default=None, help="phrase-bank directory (default data/phrasebank)")
    ap.add_argument("--noise", choices=sorted(PROFILES), default="standard")
    ap.add_argument("--hard-rate", type=float, default=0.25, help="chance an item sentence is drawn from the negated/hedged mined ones")
    ap.add_argument("--label-noise", type=float, default=0.0, metavar="RATE",
                    help="OFF by default.  Flip each item fact's value with probability RATE (text unchanged); recorded in provenance.label_noise")
    a = ap.parse_args()
    if not 0.0 <= a.label_noise <= 1.0:
        raise SystemExit("--label-noise must be in [0, 1]")
    recs = build(a.n, a.seed, Bank.load(a.bank), a.noise, a.hard_rate, a.label_noise)
    with gzip.GzipFile(a.out, "wb", mtime=0) as gz:
        for r in recs:
            gz.write((dumps(r) + "\n").encode("utf-8"))
    print(len(recs), "records ->", a.out)
    _ = (json, MIN_BANK)


if __name__ == "__main__":
    main()
