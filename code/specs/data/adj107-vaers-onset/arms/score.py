"""score.py -- the deterministic half of every ADJ107 arm (README 6.2, 6.2a, 12.4).

A model run is nondeterministic only at its edge: the LLM's raw completion, or arm A's
logits, are recorded.  Everything here turns recorded outputs into decisions with no model
in the loop, so every number in the results can be recomputed from the recordings.

What lives here
---------------
* ``truncate`` -- the 2,000-byte narrative cut shared by every arm (6.2a).
* ``dev_sample`` / ``pilot_sample`` -- the seeded 400-row subsample and 20-row pilot.
* ``parse_llm`` -- strict parse of an LLM completion (the grammar is a convenience, not a
  trust boundary: the completion is re-checked here key by key).
* ``llm_answer`` -- completion -> answered interval, citation flag (12.4 "Scoring").
* ``tally`` -- right / wrong / abstain counts, coverage and wrong rate with Wilson bounds.

The benefit of the grammar
--------------------------
An LLM answers in whole days, ``days``.  Arm A answers with the interval its grammar reads
in the cited span (``"2 weeks after"`` is [11, 17]).  To compare like with like, an LLM
answer whose quote is verbatim AND whose quote the grammar reads as exactly one phrase
whose interval contains ``days`` is widened to that interval::

    quote "about 2 weeks after the shot", days 14  ->  [11, 17]
    quote "2 weeks after the shot",        days 3   ->  [3, 3]   (interval does not hold 3)
    quote not in the narrative,            days 14  ->  [14, 14], uncited

An uncited answer still counts as answered (and can be right or wrong): the raw metric
never forgives a made-up quote, it only reports it separately.
"""

from __future__ import annotations

import json
import math
import os
import random
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "builder"))

import onset as G  # noqa: E402  (the frozen grammar G2)

MAX_BYTES = 2000                          # 6.2a: every arm sees at most this much narrative
DEV_N = 400                               # 6.2a
PILOT_N = 20                              # 12.4
SAMPLE_SEED = "adj107-llm-v1"
MAX_QUOTE_CHARS = 300
MAX_DAYS = 3650
KEYS = ("answer", "quote", "days")


# ---------------------------------------------------------------------------------------
# 1. The shared narrative cut.
# ---------------------------------------------------------------------------------------
def truncate(text: str, limit: int = MAX_BYTES) -> tuple[str, bool]:
    """The longest prefix of ``text`` whose UTF-8 encoding is at most ``limit`` bytes, cut on
    a character boundary, and whether anything was cut.  A UTF-8 continuation byte has the
    bit pattern 10xxxxxx, so the cut steps back while the byte at the cut is one::

        b"caf\\xc3\\xa9" cut at 4 -> the cut lands inside "\\xc3\\xa9", step back to 3 -> "caf"
    """
    raw = text.encode("utf-8")
    if len(raw) <= limit:
        return text, False
    cut = limit
    while cut > 0 and (raw[cut] & 0xC0) == 0x80:
        cut -= 1
    return raw[:cut].decode("utf-8"), True


# ---------------------------------------------------------------------------------------
# 2. Which dev rows the LLM arms see (6.2a, 12.4).
# ---------------------------------------------------------------------------------------
def _row_key(row_id: str) -> tuple[int, int]:
    """``"812345#2"`` -> (812345, 2): row ids sort by VAERS_ID, then ORDER, numerically."""
    a, _, b = row_id.partition("#")
    return int(a), int(b or 0)


def p_all(records: list[dict], split: str) -> list[dict]:
    """P-all of one split: every row with a valid NUMDAYS (README 5.2)."""
    return [r for r in records if r["split"] == split and r["numdays"] is not None]


def _one_per_group(rows: list[dict]) -> dict[str, dict]:
    """Group key -> the group's P-all row with the smallest row id.  Drawing groups, not rows,
    keeps near-duplicate narratives (5.4) from taking two places in a 400-row sample."""
    best: dict[str, dict] = {}
    for r in rows:
        g = r["group"]
        if g not in best or _row_key(r["id"]) < _row_key(best[g]["id"]):
            best[g] = r
    return best


def dev_sample(records: list[dict], split: str = "dev", n: int = DEV_N) -> list[dict]:
    """6.2a: ``random.Random("adj107-llm-v1|dev").sample`` over the sorted group keys of the
    split's P-all, one row per drawn group; returned in row-id order."""
    by_group = _one_per_group(p_all(records, split))
    keys = sorted(by_group, key=_row_key)
    take = random.Random(f"{SAMPLE_SEED}|{split}").sample(keys, min(n, len(keys)))
    return sorted((by_group[k] for k in take), key=lambda r: _row_key(r["id"]))


def pilot_sample(records: list[dict], n: int = PILOT_N) -> list[dict]:
    """12.4: 20 dev P-all rows from groups OUTSIDE the 400, ``Random("adj107-llm-v1|pilot")``."""
    by_group = _one_per_group(p_all(records, "dev"))
    used = {r["group"] for r in dev_sample(records)}
    keys = sorted((k for k in by_group if k not in used), key=_row_key)
    take = random.Random(f"{SAMPLE_SEED}|pilot").sample(keys, min(n, len(keys)))
    return sorted((by_group[k] for k in take), key=lambda r: _row_key(r["id"]))


def extended_sample(records: list[dict], split: str = "test") -> list[dict]:
    """README 18.1: the 400-row sample plus every answerable P-all row of the split (15.1),
    in row-id order.  The union lets one run give both the risk-coverage curves (over the
    400) and the owner's bar over ALL answerable rows (not only the 58 inside the 400)."""
    rows = {r["id"]: r for r in dev_sample(records, split)}
    for r in p_all(records, split):
        if answerable(r, len(truncate(r["text"])[0].encode("utf-8"))):
            rows.setdefault(r["id"], r)
    return sorted(rows.values(), key=lambda r: _row_key(r["id"]))


# ---------------------------------------------------------------------------------------
# 3. LLM completions.
# ---------------------------------------------------------------------------------------
def schema() -> dict:
    """JSON schema compiled to a GBNF grammar by llama.cpp (12.4 "Decoding").  Two shapes:
    ``{"answer": "unknown", "quote": "", "days": 0}`` or a known answer with a non-empty
    quote of at most 300 characters and 0 <= days <= 3650."""
    return {"anyOf": [
        {"type": "object",
         "properties": {"answer": {"const": "unknown"}, "quote": {"const": ""}, "days": {"const": 0}},
         "required": list(KEYS), "additionalProperties": False},
        {"type": "object",
         "properties": {"answer": {"const": "known"},
                        "quote": {"type": "string", "minLength": 1, "maxLength": MAX_QUOTE_CHARS},
                        "days": {"type": "integer", "minimum": 0, "maximum": MAX_DAYS}},
         "required": list(KEYS), "additionalProperties": False}]}


def _no_dupes(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError(f"duplicate key {k!r}")
        d[k] = v
    return d


def parse_llm(raw: str) -> tuple[dict | None, str | None]:
    """(parsed, None) or (None, why).  Exactly the three keys; ``days`` a real int (a JSON
    ``true`` is not a number of days); quote length checked in characters."""
    try:
        o = json.loads(raw, object_pairs_hook=_no_dupes)
    except (ValueError, RecursionError) as e:
        return None, f"json: {type(e).__name__}"
    if not isinstance(o, dict) or set(o) != set(KEYS):
        return None, "keys"
    a, q, d = o["answer"], o["quote"], o["days"]
    if a not in ("known", "unknown") or not isinstance(q, str) or type(d) is not int:
        return None, "types"
    if len(q) > MAX_QUOTE_CHARS or not 0 <= d <= MAX_DAYS:
        return None, "range"
    if a == "known" and not q:
        return None, "empty_quote"
    return o, None


def llm_answer(raw: str, shown: str) -> dict:
    """12.4 scoring of one completion against the narrative it was shown.

    Returns ``answer`` ([lo, hi] or None), ``why`` (answered / unknown / unparseable:<reason>),
    ``cited`` (quote passes the strict byte check) and ``widened`` (grammar benefit used)."""
    o, err = parse_llm(raw)
    if o is None:
        return dict(answer=None, why=f"unparseable:{err}", cited=False, widened=False)
    if o["answer"] == "unknown":
        return dict(answer=None, why="unknown", cited=False, widened=False)
    days, quote = o["days"], o["quote"]
    cited = quote.encode("utf-8") in shown.encode("utf-8")
    lo = hi = days
    widened = False
    if cited:
        ms = list(G.PHRASE.finditer(quote))
        if len(ms) == 1:
            iv = G.stated(ms[0])
            if iv[0] <= days <= iv[1]:
                (lo, hi), widened = iv, iv != (days, days)
    return dict(answer=[lo, hi], why="answered", cited=cited, widened=widened)


_ANSWER_KEY = b'"answer":'
_DAYS_KEY = b'"days":'


def _value_span(raw: bytes, key: bytes) -> tuple[int, int] | None:
    """Byte span of the value after ``key`` in a grammar-shaped completion: a quoted string's
    content, or a run of digits.  ``"days":`` cannot occur inside the quote's content (a quote
    character inside a JSON string is escaped as \\"), so its last occurrence is the key."""
    i = raw.rfind(key)
    if i < 0:
        return None
    j = i + len(key)
    while j < len(raw) and raw[j:j + 1] == b" ":
        j += 1
    if raw[j:j + 1] == b'"':
        k = raw.find(b'"', j + 1)
        return (j + 1, k) if k > j else None
    k = j
    while k < len(raw) and raw[k:k + 1].isdigit():
        k += 1
    return (j, k) if k > j else None


def llm_confidence(raw: str, steps: list[list]) -> float | None:
    """README 18.2: the model's own probability of the decision it emitted.

    ``steps`` is ``[[n_bytes, logprob], ...]`` for the generated tokens, in order.  The
    confidence of an answered completion is

        exp( sum of logprob over every token that overlaps the "answer" value ("known")
             + sum of logprob over every token that overlaps the "days" digits )

    i.e. the raw probability that the model says it knows AND picks this number of days.  The
    quote is left out: its probability measures how long it is, not how sure the model is.
    None for an abstention, an unparseable completion, or steps that do not tile the bytes."""
    o, _ = parse_llm(raw)
    if o is None or o["answer"] != "known":
        return None
    b = raw.encode("utf-8")
    if sum(n for n, _ in steps) != len(b):
        return None
    spans = [_value_span(b, _ANSWER_KEY), _value_span(b, _DAYS_KEY)]
    if None in spans:
        return None
    total, pos = 0.0, 0
    for n, lp in steps:
        a, z = pos, pos + n
        if any(a < hi and z > lo for lo, hi in spans):
            total += lp
        pos = z
    return math.exp(total)


# ---------------------------------------------------------------------------------------
# 4. Counting.
# ---------------------------------------------------------------------------------------
def wilson(k: int, n: int, z: float = 1.96) -> tuple[float, float]:
    """Wilson score interval for k successes in n trials."""
    if n == 0:
        return (0.0, 1.0)
    p = k / n
    d = 1 + z * z / n
    c = (p + z * z / (2 * n)) / d
    h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return (c - h, c + h)


def answerable(r: dict, shown_len: int) -> set[str]:
    """README 15.1: which kinds of full data the shown narrative (``shown_len`` bytes) carries.
    "phrase": an onset_interval label inside the shown text; "date": both date labels inside it."""
    kinds = set()
    if r.get("label") and r["label"]["byte_end"] <= shown_len:
        kinds.add("phrase")
    v, o = r.get("vax_date_span"), r.get("onset_date_span")
    if v and o and v[1] <= shown_len and o[1] <= shown_len:
        kinds.add("date")
    return kinds


BAR_ABSTAIN = 0.02
BAR_WRONG = 0.02


def bar(rows_outcomes: list[tuple[set[str], str]]) -> dict:
    """The 15.1 bar: abstention and wrong rate on answerable rows, per kind and overall."""
    out = {}
    for kind in ("phrase", "date", "any"):
        o = [x for k, x in rows_outcomes if (k if kind == "any" else kind in k)]
        t = tally(o)
        n = t["n"]
        lo, hi = wilson(t["abstain"], n)
        t["abstain_rate"] = round(t["abstain"] / n, 4) if n else None
        t["abstain_rate_wilson"] = [round(lo, 4), round(hi, 4)]
        t["meets_bar"] = bool(n) and t["abstain"] / n <= BAR_ABSTAIN and (t["wrong_rate"] or 0.0) <= BAR_WRONG
        out[kind] = t
    return out


def tally(outcomes: list[str]) -> dict:
    """right / wrong / abstain counts -> the 6.2 summary (rates rounded to 4 places)."""
    r, w, a = (outcomes.count(x) for x in ("right", "wrong", "abstain"))
    n = r + w + a
    ans = r + w
    lo, hi = wilson(w, ans)
    return dict(n=n, right=r, wrong=w, abstain=a, coverage=round(ans / n, 4) if n else 0.0,
                wrong_rate=round(w / ans, 4) if ans else None, wrong_rate_wilson=[round(lo, 4), round(hi, 4)])
