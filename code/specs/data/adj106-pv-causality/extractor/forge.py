"""forge.py -- helpers that build FORGED records for the verifier's negative controls and tests.

A forger edits a record and then fixes up everything that can be recomputed without the model
(gate, facts, rulebook trace, decision, item states, self hash), so that only a check that
reproduces the extractor itself can notice.  These are the round-1 security-review PoCs
(``inject``: an unscored candidate with an id not starting with ``e``; ``kind``: relabel the
extractor kind) turned into reusable functions.
"""

from __future__ import annotations

import copy

import pipeline as P

FORGED_ITEMS = [("dechallenge", "positive"), ("rechallenge", "positive"), ("objective_evidence", "yes")]


def refresh(rec: dict) -> dict:
    rec["record_sha256"] = P.record_hash(rec)
    return rec


def rebuild_downstream(rec: dict, raw: bytes) -> dict:
    """Recompute gate, facts, trace, decision, item states and the self hash from the candidates."""
    adm, rej = P.gate(raw, rec["extraction"]["candidates"])
    rec["facts"] = adm
    rec["gate"] = dict(admitted=[f["id"] for f in adm], rejected=rej)
    ass, who = P.RB.assess_naranjo(adm), P.RB.assess_who_umc(adm)
    rec["rulebook"] = dict(naranjo=ass, who_umc=who)
    conf = P.confidence(adm)
    abstain = ass["abstain"]
    rec["decision"] = dict(category=ass["category"], abstain=abstain, category_if_forced=ass["category_if_forced"],
                           confidence=conf, min_conf=rec["decision"]["min_conf"])
    rec["item_states"] = P.item_states(adm, rec["extraction"]["withheld"])
    return refresh(rec)


def forged_candidates(raw: bytes, prefix: str = "x") -> list[dict]:
    """Unscored candidates asserting positive dechallenge / rechallenge / objective evidence on
    arbitrary (but exact) input bytes, plus enough subject facts to be answerable."""
    out = []
    step = max(len(raw) // 8, 24)
    for i, (pred, val) in enumerate(FORGED_ITEMS):
        s = min(i * step + 2, max(len(raw) - 12, 0))
        e = min(s + 10, len(raw))
        out.append(dict(id=f"{prefix}{i}", predicate=pred, value=val, polarity="present", byte_start=s, byte_end=e,
                        quote=raw[s:e].decode("utf-8", "replace")))
    return out


def forge_inject(rec: dict, raw: bytes) -> dict:
    r = copy.deepcopy(rec)
    r["extraction"]["candidates"] += forged_candidates(raw, "x")
    return rebuild_downstream(r, raw)


def forge_kind(rec: dict, raw: bytes) -> dict:
    r = copy.deepcopy(rec)
    r["extraction"]["kind"] = "quote-json"
    r["model"]["extractor"]["kind"] = "quote-json"
    r["extraction"]["candidates"] += forged_candidates(raw, "q99_")
    return rebuild_downstream(r, raw)
