"""fixtures.py -- program-generated stand-ins for renderer output (TEST DOUBLES, never training data).

``ingest.py`` and ``ls_checks.py`` have to be exercised on something shaped like a renderer's output
(``{"spec_id", "text", "quotes"}``).  The earlier version of this project committed three outputs a
Claude session had written by hand; under the owner's rule (2026-12-16) no Claude-written prose may sit
in or beside a training set, so those are gone.  This module builds the same shape *by program*:

* every item fact is stated with a **mined, real sentence** (``phrasebank``), slot-filled with the
  spec's own drug, event, age and sex;
* the link fact is a mined PHEE sentence containing a retained link trigger;
* every other fact is stated by its literal (``must_contain``) on its own line, or by the age / sex word.

The result is a *list-like* text, not prose, and no sentence in it is written by Claude.  Specs whose
item values have no mined sentence (the rare values: placebo, rechallenge-negative, ...) cannot be
built; the builder returns ``None`` for them, which is exactly the gap the local renderer exists to fill.
Fixtures are used by ``test_llm_synth.py`` only; ``make_card.py`` records that no tier contains them.
"""

from __future__ import annotations

import json
import random
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE.parent.parent / "rulebook"))

from ls_checks import LINK_NO, LINK_YES, NR_CUES, classify_item, leakage  # noqa: E402
from phrasebank.bank import Bank  # noqa: E402
from render import Case, KeyGen, make_unit  # noqa: E402

LINK_SLOTS = {"AE", "DRUG", "LINK"}


FIXTURE_MODEL = "fixture:program-generated-test-double"  # never in llm.ALLOWED_RENDERERS; tests patch it in-process


def _clean(sentence: str, own: str | None, value: str | None) -> bool:
    """True if the sentence touches no Naranjo topic other than ``own`` (so it cannot break a not-reported
    item or contradict another reported one), classifies to ``value`` for ``own``, and has no leak word."""
    if leakage(sentence) or any(rx.search(sentence) for p, rx in NR_CUES.items() if p != own):
        return False
    return own is None or classify_item(own, sentence)[0] == value


def _unit_text(u) -> str:
    return "".join(p.text for p in u.pieces)


def build_output(spec: dict, bank: Bank, rng: random.Random) -> dict | None:
    """One renderer-shaped output for ``spec``, or ``None`` if some reported item has no mined sentence."""
    lit = {f["id"]: f["must_contain"] for f in spec["facts"] if "must_contain" in f}
    drug = next(lit[f["id"]] for f in spec["facts"] if f["predicate"] == "drug_mention" and f["value"] == "suspect")
    ae = next(lit[f["id"]] for f in spec["facts"] if f["predicate"] == "ae_mention")
    cd = next((lit[f["id"]] for f in spec["facts"] if f["predicate"] == "drug_mention" and f["value"] == "concomitant"), "")
    sex = "m" if spec["patient"]["sex"] == "male" else "f"
    case = Case(bank, rng, drug, ae, cd, spec["patient"]["age"], sex, "fixture")
    keys = KeyGen()
    if any(f["predicate"] == "drug_ae_link" and f["polarity"] != "present" for f in spec["facts"]):
        return None  # no mined sentence negates a link; the local renderer must supply those
    link_pool = [e for e in bank.structural if {s["slot"] for s in e["slots"]} <= LINK_SLOTS and "[[link|" in e["pattern"]
                 and case.usable(e) and 20 <= len(e["pattern"]) <= 200 and LINK_YES.search(e["pattern"]) and not LINK_NO.search(e["pattern"])]
    if not link_pool:
        return None
    lines: list[str] = []
    quotes: dict[str, str] = {}
    for f in spec["facts"]:
        fid, pred = f["id"], f["predicate"]
        if pred == "drug_ae_link":
            cands = [_unit_text(make_unit(e, "structural", case, keys)) for e in rng.sample(link_pool, min(12, len(link_pool)))]
            cands = [c for c in cands if _clean(c, None, None) and LINK_YES.search(c)]
            if not cands:
                return None
            q = rng.choice(cands)
        elif pred in bank_items(spec):
            pool = [e for e in bank.items.get((pred, f["value"]), []) if case.usable(e) and len(e["pattern"]) <= 200]
            if not pool:
                return None
            cands = [_unit_text(make_unit(e, "item", case, keys, item=(pred, f["value"]))) for e in rng.sample(pool, min(12, len(pool)))]
            cands = [c for c in cands if _clean(c, pred, f["value"])]
            if not cands:
                return None
            q = rng.choice(cands)
        elif pred == "subject_age":
            q = f"{lit[fid]} years"
        elif pred == "subject_sex":
            q = "man" if sex == "m" else "woman"
        else:
            q = lit[fid]
        quotes[fid] = q
        if q not in lines:
            lines.append(q)
    return {"spec_id": spec["spec_id"], "text": "\n".join(lines), "quotes": quotes}


def bank_items(spec: dict) -> set[str]:
    return {f["predicate"] for f in spec["facts"] if f["value"] is not None and f["predicate"] in spec["naranjo_items"]}


def build_many(specs: list[dict], bank: Bank, want: int, seed: int = 1, tries: int = 10) -> list[dict]:
    """Outputs for the first ``want`` specs that can be built *and* are accepted by ingest (so tests start from good records)."""
    import ingest

    out: list[dict] = []
    for s in specs:
        for t in range(tries):
            o = build_output(s, bank, random.Random(f"{seed}:{s['spec_id']}:{t}"))
            if o is None:
                break
            rec, _ = ingest.ingest_one(s, o, json.dumps(o).encode(), "fixture", "0" * 64)
            if rec is not None:
                out.append(o)
                break
        if len(out) >= want:
            break
    return out


_ = re
