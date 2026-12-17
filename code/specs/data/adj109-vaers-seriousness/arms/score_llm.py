"""score_llm.py -- the LLM arms' sample, output schemas and deterministic scoring (README 7, 15.5).

The local LLMs only produce completions (``llm_ser.py``). Everything here is deterministic
code over those completions, with no model in the loop.

Two arms per model
------------------
::

    B-direct   the LLM decides: {"serious": yes|no|insufficient_evidence,
                                 "criteria": [{"criterion": c, "quote": "..."}]}
    B-facts    the LLM only describes mentions, as facts in OUR closed vocabulary:
                                {"facts": [{"kind", "polarity", "subject", "timing",
                                            "setting", "quote"}]}
               and OUR rulebook decides (rulebook/seriousness.py).

So B-facts is "LLM as reader, rules as reasoner", the same architecture as arms A and A0
with a different reader. B-direct is "LLM as reader and reasoner".

The byte check (defensibility)
------------------------------
A quote is only evidence if it is really in the narrative. ``locate`` finds a quote in the
shown cut, character for character, and returns its byte span; a quote that is not there
gets no span. Then:

* B-direct is scored twice. **raw** takes the model's answer as given. **verified** keeps
  only criteria whose quote is found, and says serious only if one remains (a "yes" with no
  verifiable quote becomes "not_serious").
* B-facts drops every fact whose quote is not found, before the rulebook sees it.

The sample (README 15.5)
------------------------
A seeded sample of 400 dev reports (``Random("adj109-llm-v1|dev")`` over report ids in
sorted order) plus every dev report that is answerable for some criterion (6.3). The union
is run once per model and variant.
"""

from __future__ import annotations

import json
import os
import random
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
for _sub in ("facts", "rulebook"):
    sys.path.insert(0, os.path.join(ROOT, _sub))

import extract as X  # noqa: E402
import seriousness as R  # noqa: E402

SAMPLE_SEED = "adj109-llm-v1"
DEV_N = 400
MAX_RAW_CHARS = 16384
MAX_QUOTE_CHARS = 200
MAX_FACTS = 8
KINDS = R.CRITERIA + ("er_visit", "observation", "office_visit")
POLARITY = ("affirmed", "negated", "uncertain")
SUBJECT = ("patient", "other", "unknown")
TIMING = ("after_vaccination", "before_vaccination", "unknown")
SETTING = ("none", "er", "observation")


# ---------------------------------------------------------------------------------------
# The sample.
# ---------------------------------------------------------------------------------------
def _row_key(rid: str) -> tuple[int, int]:
    a, b = rid.split("#")
    return int(a), int(b)


def sample(rows: list[dict], answerable_ids: set[str], split: str = "dev", n: int = DEV_N) -> list[dict]:
    """The seeded ``n`` of the split plus every answerable report, in row-id order."""
    pool = sorted((r for r in rows if r["split"] == split), key=lambda r: _row_key(r["id"]))
    take = {r["id"] for r in random.Random(f"{SAMPLE_SEED}|{split}").sample(pool, min(n, len(pool)))}
    return [r for r in pool if r["id"] in take or r["id"] in answerable_ids]


def seeded_ids(rows: list[dict], split: str = "dev", n: int = DEV_N) -> set[str]:
    """Only the seeded part, for metrics that must not be skewed toward answerable reports."""
    pool = sorted((r for r in rows if r["split"] == split), key=lambda r: _row_key(r["id"]))
    return {r["id"] for r in random.Random(f"{SAMPLE_SEED}|{split}").sample(pool, min(n, len(pool)))}


# ---------------------------------------------------------------------------------------
# Schemas: compiled to a grammar by llama.cpp, so a completion is always well-formed JSON of
# this shape unless it is cut off at the token limit.
# ---------------------------------------------------------------------------------------
def _quote() -> dict:
    return {"type": "string", "minLength": 1, "maxLength": MAX_QUOTE_CHARS}


def schema(variant: str) -> dict:
    if variant == "direct":
        item = {"type": "object", "properties": {"criterion": {"enum": list(R.CRITERIA)}, "quote": _quote()},
                "required": ["criterion", "quote"], "additionalProperties": False}
        return {"type": "object",
                "properties": {"serious": {"enum": ["yes", "no", "insufficient_evidence"]},
                               "criteria": {"type": "array", "items": item, "maxItems": len(R.CRITERIA)}},
                "required": ["serious", "criteria"], "additionalProperties": False}
    if variant == "facts":
        item = {"type": "object",
                "properties": {"kind": {"enum": list(KINDS)}, "polarity": {"enum": list(POLARITY)},
                               "subject": {"enum": list(SUBJECT)}, "timing": {"enum": list(TIMING)},
                               "setting": {"enum": list(SETTING)}, "quote": _quote()},
                "required": ["kind", "polarity", "subject", "timing", "setting", "quote"],
                "additionalProperties": False}
        return {"type": "object", "properties": {"facts": {"type": "array", "items": item, "maxItems": MAX_FACTS}},
                "required": ["facts"], "additionalProperties": False}
    raise ValueError(f"unknown variant {variant!r}")


def _no_dupes(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError(f"duplicate key {k!r}")
        d[k] = v
    return d


def parse(raw: str, variant: str) -> tuple[dict | None, str | None]:
    """(parsed, None) or (None, why). Re-checks the schema in code: the grammar should
    guarantee it, and a scorer that trusts its input is not a check."""
    # The grammar and max_tokens bound a real completion far below this; the cap (and the
    # RecursionError catch) keep a hostile or corrupt record from crashing a whole scoring run.
    if not isinstance(raw, str) or len(raw) > MAX_RAW_CHARS:
        return None, "too_long"
    try:
        o = json.loads(raw, object_pairs_hook=_no_dupes)
    except (ValueError, RecursionError) as e:
        return None, f"not_json: {str(e)[:80]}"
    if not isinstance(o, dict):
        return None, "not_object"
    sch = schema(variant)
    if set(o) != set(sch["required"]):
        return None, "keys"
    items = o["criteria"] if variant == "direct" else o["facts"]
    if not isinstance(items, list) or len(items) > sch["properties"][sch["required"][-1]]["maxItems"]:
        return None, "items"
    props = sch["properties"][sch["required"][-1]]["items"]["properties"]
    for it in items:
        if not isinstance(it, dict) or set(it) != set(props):
            return None, "item_keys"
        for k, spec in props.items():
            v = it[k]
            if "enum" in spec and v not in spec["enum"]:
                return None, f"enum:{k}"
            if k == "quote" and not (isinstance(v, str) and 1 <= len(v) <= MAX_QUOTE_CHARS):
                return None, "quote"
    if variant == "direct" and o["serious"] not in ("yes", "no", "insufficient_evidence"):
        return None, "enum:serious"
    return o, None


# ---------------------------------------------------------------------------------------
# The byte check and the decisions.
# ---------------------------------------------------------------------------------------
def locate(shown: str, quote: str) -> list[int] | None:
    """Byte span of the first exact occurrence of ``quote`` in ``shown``, or None."""
    i = shown.find(quote)
    if i < 0:
        return None
    return X.byte_span(shown, i, i + len(quote))


_OUT = {"yes": "serious", "no": "not_serious", "insufficient_evidence": "insufficient_evidence"}


def decide_direct(text: str, raw: str) -> dict:
    """{"raw": decision, "verified": decision, "quotes": n, "quotes_found": n, "why": parse error}.
    An unparseable completion is scored as "insufficient_evidence" in both (the arm did not
    answer), with the reason recorded."""
    o, why = parse(raw, "direct")
    if o is None:
        d = {"output": "insufficient_evidence", "criteria": {}}
        return {"raw": d, "verified": d, "quotes": 0, "quotes_found": 0, "why": why}
    shown = X.shown(text)
    crit_raw: dict[str, list] = {}
    crit_ver: dict[str, list] = {}
    found = 0
    for it in o["criteria"]:
        sp = locate(shown, it["quote"])
        crit_raw.setdefault(it["criterion"], []).append(sp)
        if sp is not None:
            found += 1
            crit_ver.setdefault(it["criterion"], []).append(sp)
    out = _OUT[o["serious"]]
    raw_d = {"output": out, "criteria": crit_raw if out == "serious" else {}}
    if out == "serious":
        ver_d = {"output": "serious" if crit_ver else "not_serious", "criteria": crit_ver}
    else:
        ver_d = {"output": out, "criteria": {}}
    return {"raw": raw_d, "verified": ver_d, "quotes": len(o["criteria"]), "quotes_found": found, "why": None}


def decide_facts(text: str, raw: str) -> dict:
    """{"decision": rulebook decision over the verified facts, "facts": n, "facts_found": n,
    "why": parse error}. An unparseable completion gives no facts (so "not_serious")."""
    o, why = parse(raw, "facts")
    if o is None:
        return {"decision": R.decide([]), "facts": 0, "facts_found": 0, "why": why}
    shown = X.shown(text)
    fs = []
    for it in o["facts"]:
        sp = locate(shown, it["quote"])
        if sp is not None:
            fs.append({"kind": it["kind"], "polarity": it["polarity"], "subject": it["subject"],
                       "timing": it["timing"], "setting": it["setting"], "span": sp})
    return {"decision": R.decide(fs), "facts": len(o["facts"]), "facts_found": len(fs), "why": None}
