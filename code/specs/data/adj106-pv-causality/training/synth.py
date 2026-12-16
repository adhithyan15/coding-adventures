"""synth.py -- fact-first generator for the Naranjo-item template tier.

    python3 synth.py --n 3000 --seed 106 --out data/template.jsonl.gz

"Fact-first" means the order of operations is: (1) sample a *case*: demographics, a drug,
an event and a Naranjo answer for each item (or "not reported"); (2) choose a template
for every fact; (3) render the sentences and strip the ``[[role|text]]`` markers, recording
where each marked span lands.  The labels are therefore exact by construction: the span
that is labelled ``dechallenge=positive`` is the span that was *rendered from* a
``dechallenge=positive`` template.  What construction cannot rule out is a *systematic*
slip (a key->fact map that drifts), which byte checks cannot see; ``test_synth.py``
re-derives every label from the quote text by a second route.

Gold per record (``meta.gold``) is recomputed from the facts by ``rulebook/naranjo.py`` and
cross-checked against the arithmetic on the sampled answers (``meta.sampled_answers``).
"""

from __future__ import annotations

import argparse
import gzip
import random
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "rulebook"))

import naranjo  # noqa: E402
import templates as T  # noqa: E402
from common import DataError, char_to_byte_offsets, dumps, sha256_hex, verify_record  # noqa: E402

MARK = re.compile(r"\[\[(\w+)\|(.*?)\]\]")
SLOT = re.compile(r"\{(\w+)\}")

# Per-item probability that the text reports it at all, and value distribution for a
# "likely causal" case.  An "unlikely" case flips the favourable values.
P_REPORTED = {"temporal_sequence": 0.93, "dechallenge": 0.75, "rechallenge": 0.35, "alternative_causes": 0.85,
              "placebo_given": 0.04, "drug_level_toxic": 0.12, "dose_response": 0.15,
              "previous_similar_reaction": 0.2, "objective_evidence": 0.55, "prior_literature_reports": 0.3}
FAVOURABLE = {"temporal_sequence": "compatible", "dechallenge": "positive", "rechallenge": "positive",
              "alternative_causes": "absent", "placebo_given": "no_reaction", "drug_level_toxic": "toxic",
              "dose_response": "yes", "previous_similar_reaction": "yes", "objective_evidence": "yes",
              "prior_literature_reports": "yes"}
OTHER_VALUES = {k: [v for (p, v) in T.ITEM if p == k and v != FAVOURABLE[k]] for k in FAVOURABLE}


def sample_case(rng: random.Random) -> dict:
    likely = rng.random() < 0.65
    sparse = rng.random() < 0.15
    items: dict[str, str] = {}
    for pred, p in P_REPORTED.items():
        if rng.random() < (p * (0.35 if sparse else 1.0)):
            fav_p = 0.85 if likely else 0.2
            if rng.random() < fav_p:
                items[pred] = FAVOURABLE[pred]
            else:
                items[pred] = rng.choice(OTHER_VALUES[pred])
    contradiction = None
    if items and rng.random() < 0.06:
        contradiction = rng.choice(sorted(items))
    cdrug = rng.choice(T.CDRUGS) if rng.random() < 0.5 else None
    age = rng.randint(2, 89)
    female = rng.random() < 0.5
    sexw = rng.choice(["girl", "female"] if age < 16 and female else ["boy", "male"] if age < 16
                      else ["woman", "female"] if female else ["man", "male"])
    return {
        "age": age, "sexw": sexw, "Pro": "She" if female else "He", "Pos": "Her" if female else "His",
        "dis": rng.choice(T.DISORDERS) if rng.random() < 0.7 else None,
        "drug": rng.choice(T.DRUGS), "cdrug": cdrug, "dose": rng.choice(T.DOSES), "freq": rng.choice(T.FREQS),
        "route": rng.choice(T.ROUTES), "dur": rng.choice(T.DURS), "ae": rng.choice(T.EVENTS),
        "ae2": rng.choice(T.EVENTS), "onset": rng.choice(T.ONSETS) if rng.random() < 0.8 else None,
        "linkp": rng.choice(T.LINK_PHRASES), "nlinkp": rng.choice(T.NEGATED_LINK_PHRASES),
        "items": items, "contradiction": contradiction,
        "exposure_style": rng.randrange(len(T.EXPOSURE)), "likely": likely, "sparse": sparse,
    }


def fill(tpl: str, case: dict, rng: random.Random) -> str:
    vals = {"n": str(rng.randint(2, 14)), "alt": rng.choice(T.ALTERNATIVES), "lvl": rng.choice(["above", "well above"])}
    return SLOT.sub(lambda m: str(case[m.group(1)]) if m.group(1) in case else vals[m.group(1)], tpl)


def render(case: dict, rng: random.Random) -> tuple[str, list[dict]]:
    """Return (text, facts).  Each sentence is a list of (role, text) pieces."""
    sentences: list[tuple[str, str | None, str | None]] = []  # (template, pred, value) -- item facts carry pred/value
    sentences.append((rng.choice(T.DEMOGRAPHIC if case["dis"] else T.DEMOGRAPHIC_NO_DIS), None, None))
    if rng.random() < 0.8:
        sentences.append((T.EXPOSURE[case["exposure_style"]], None, None))
    if case["cdrug"]:
        sentences.append((rng.choice(T.CONCOMITANT), None, None))
    sentences.append((rng.choice(T.EVENT if case["onset"] else T.EVENT_NO_ONSET), None, None))
    if case["cdrug"] and rng.random() < 0.3:
        sentences.append((rng.choice(T.NEGATED_LINK), None, None))
    items: list[tuple[str, str]] = sorted(case["items"].items())
    if case["contradiction"]:
        p = case["contradiction"]
        items.append((p, rng.choice([v for (q, v) in T.ITEM if q == p and v != case["items"][p]])))
    rng.shuffle(items)
    for pred, val in items:
        sentences.append((rng.choice(T.ITEM[(pred, val)]), pred, val))
    for _ in range(rng.choice([0, 1, 1, 2])):
        sentences.insert(rng.randrange(min(3, len(sentences)), len(sentences) + 1), (rng.choice(T.TRAPS), None, "trap"))
    text_parts: list[str] = []
    marks: list[tuple[int, int, str, str | None, str | None]] = []  # char start, end, role, pred, val
    pos = 0
    for tpl, pred, val in sentences:
        s = fill(tpl, case, rng)
        out, last = [], 0
        for m in MARK.finditer(s):
            out.append(s[last:m.start()])
            start = pos + sum(len(x) for x in out)
            out.append(m.group(2))
            marks.append((start, start + len(m.group(2)), m.group(1), pred, val))  # quote is re-read from text below
            last = m.end()
        out.append(s[last:])
        piece = "".join(out)
        piece = piece[0].upper() + piece[1:]  # sentence-initial capital; same length for ASCII
        if len(piece) != len("".join(out)):
            raise DataError("capitalisation changed the length of a sentence")
        text_parts.append(piece)
        pos += len(piece) + 1  # joined by one space
    text = " ".join(text_parts)
    facts = []
    bspans = char_to_byte_offsets(text, [(a, b) for a, b, *_ in marks])
    ids: dict[str, list[str]] = {"drug": [], "cdrug": [], "ae": []}
    for i, ((a, b, role, pred, val), (bs, be)) in enumerate(zip(marks, bspans, strict=True)):
        if role == "item":
            predicate, value, attrs, pol = pred, val, None, "present"
        else:
            predicate, value, attrs = T.ROLE_FACT[role]
            pol = "negated" if role == "nlink" else "present"
        f = {"id": f"f{i}", "predicate": predicate, "polarity": pol, "value": value, "quote": text[a:b],
             "byte_start": bs, "byte_end": be}
        if attrs:
            f["attrs"] = attrs
        f["_role"] = role
        facts.append(f)
        if role in ids:
            ids[role].append(f"f{i}")
    # Link args: the event/drug mentioned in the same sentence = the nearest preceding ae and
    # the drug that follows; the generator renders each link as "<ae> <phrase> <drug>".
    for idx, f in enumerate(facts):
        if f["_role"] in ("link", "nlink"):
            ae_id = next(g["id"] for g in reversed(facts[:idx]) if g["_role"] == "ae")
            dr_role = "cdrug" if f["_role"] == "nlink" else "drug"
            dr = next(g["id"] for g in facts[idx + 1:] if g["_role"] == dr_role)
            f["args"] = {"drugs": [dr], "events": [ae_id]}
    for f in facts:
        del f["_role"]
    return text, facts


def build(n: int, seed: int) -> list[dict]:
    recs = []
    for i in range(n):
        rng = random.Random(f"{seed}:{i}")
        case = sample_case(rng)
        text, facts = render(case, rng)
        split = ("test" if (h := int(sha256_hex(f"adj106-split:{seed}:{i}".encode())[:8], 16) % 100) < 5
                 else "validation" if h < 10 else "train")
        r = {"id": f"tpl-{seed}-{i:05d}", "tier": "template", "split": split, "text": text,
             "text_sha256": sha256_hex(text.encode("utf-8")), "facts": facts,
             "meta": {"sampled_items": case["items"], "contradiction": case["contradiction"],
                      "likely": case["likely"], "sparse": case["sparse"],
                      "gold": {"naranjo": naranjo.assess_naranjo(facts), "who_umc": naranjo.assess_who_umc(facts)}},
             "provenance": {"generator": "synth.py", "seed": seed, "index": i}}
        if verify_record(r):
            raise DataError(f"{r['id']}: {verify_record(r)}")
        recs.append(r)
    return recs


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--n", type=int, default=3000)
    ap.add_argument("--seed", type=int, default=106)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    recs = build(a.n, a.seed)
    with gzip.GzipFile(a.out, "wb", mtime=0) as gz:
        for r in recs:
            gz.write((dumps(r) + "\n").encode("utf-8"))
    print(len(recs), "records ->", a.out)


if __name__ == "__main__":
    main()
