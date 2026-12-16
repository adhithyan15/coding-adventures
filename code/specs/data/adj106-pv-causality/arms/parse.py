"""parse.py -- strict, length-capped parsing of untrusted local-LLM output (stdlib only).

Model output is untrusted data.  It is never ``eval``-ed, never executed, never used as a path,
and never repaired.  The rules, in the order they are applied:

1. **Length cap.**  More than ``MAX_RAW_CHARS`` characters -> ``malformed`` before any parsing.
2. **Strict JSON.**  ``json.loads`` with duplicate keys rejected, the literals ``NaN``,
   ``Infinity`` and ``-Infinity`` rejected, a number that overflows to infinity (``1e400``)
   rejected, and a nesting guard (``RecursionError`` is caught: a hostile ``[[[[...`` is
   malformed, not a crash).
3. **Exact shape.**  The top level is an object with EXACTLY the keys of the mode-B schema (no
   more, no fewer).  Each question holds an object with exactly ``answer`` and ``quote``; the
   answer is in that question's closed list; every quote is a ``str`` of at most
   ``MAX_QUOTE_CHARS`` characters that encodes as UTF-8 (a JSON ``"\\ud800"`` escape decodes to a
   lone UTF-16 surrogate, which has no UTF-8 form, and the quote locator needs the bytes);
   ``not_reported`` must carry ``""`` and every other answer a non-empty quote; the two mention
   quotes are non-empty.  (The grammar in ``schema_b`` encodes
   the same contract, so a run that respects the grammar always parses.)
4. Anything else -> ``ParseResult(ok=False, error=...)``.  The caller turns that into the
   typed abstention ``malformed_output``: malformed output is an abstention, never a crash and
   never a guess.

What a well-formed output becomes (``to_candidate_facts``)::

    suspect_drug_quote   -> drug_mention   value "suspect"   (needed by the rulebook's subject check)
    adverse_event_quote  -> ae_mention                       (idem)
    <question>: {answer: v, quote: q}, v != not_reported
                         -> <question predicate> value v, polarity present, quote q

The facts carry quotes only, no offsets.  ``pipeline.QuoteJsonExtractor`` locates each quote in
the input bytes (absent or ambiguous -> rejected) and the verifier gate re-checks the bytes.  This
module never claims a quote is valid; it only refuses shapes it does not understand.
"""

from __future__ import annotations

import json
import math
from dataclasses import dataclass, field

MAX_RAW_CHARS = 16_000
MAX_QUOTE_CHARS = 300
MENTION_KEYS = ("suspect_drug_quote", "adverse_event_quote")

#: question key -> allowed answers (the rulebook's closed values plus "not_reported").
#: Order is the order the schema asks for (and the Naranjo question order).
ITEM_ANSWERS: dict[str, tuple[str, ...]] = {
    "prior_literature_reports": ("yes", "no", "not_reported"),
    "temporal_sequence": ("compatible", "incompatible", "not_reported"),
    "dechallenge": ("positive", "negative", "not_done", "not_reported"),
    "rechallenge": ("positive", "negative", "not_done", "not_reported"),
    "alternative_causes": ("present", "absent", "not_reported"),
    "placebo_given": ("reaction_recurred", "no_reaction", "not_reported"),
    "drug_level_toxic": ("toxic", "not_toxic", "not_reported"),
    "dose_response": ("yes", "no", "not_reported"),
    "previous_similar_reaction": ("yes", "no", "not_reported"),
    "objective_evidence": ("yes", "no", "not_reported"),
}
B_KEYS = MENTION_KEYS + tuple(ITEM_ANSWERS)

#: Mode A options, in the order the prompt lists them.
A_OPTIONS = ("definite", "probable", "possible", "doubtful", "abstain")


def schema_b() -> dict:
    """JSON schema for mode B.  llama.cpp compiles it to a GBNF grammar, so a well-behaved run
    is syntactically valid by construction; the strict parser above still re-checks everything
    (the grammar is a convenience, not a trust boundary)."""
    quote = {"type": "string", "minLength": 1, "maxLength": MAX_QUOTE_CHARS}
    props: dict = {k: dict(quote) for k in MENTION_KEYS}
    for k, vals in ITEM_ANSWERS.items():
        answered = [v for v in vals if v != "not_reported"]
        props[k] = {"anyOf": [
            {"type": "object", "properties": {"answer": {"const": "not_reported"}, "quote": {"const": ""}},
             "required": ["answer", "quote"], "additionalProperties": False},
            {"type": "object", "properties": {"answer": {"enum": answered}, "quote": dict(quote)},
             "required": ["answer", "quote"], "additionalProperties": False}]}
    return {"type": "object", "properties": props, "required": list(B_KEYS), "additionalProperties": False}


@dataclass
class ParseResult:
    ok: bool
    error: str | None = None
    data: dict = field(default_factory=dict)


def _no_dupes(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError(f"duplicate key {k!r}")
        d[k] = v
    return d


def _no_constants(name):
    raise ValueError(f"non-finite number {name}")


def _finite_float(s: str) -> float:
    """``parse_float`` hook: ``float("1e400")`` is ``inf``, which ``parse_constant`` never sees."""
    v = float(s)
    if not math.isfinite(v):
        raise ValueError("number overflows to a non-finite float")
    return v


def _utf8_ok(s: str) -> bool:
    """True when ``s`` has a UTF-8 encoding (no lone surrogate code points)."""
    try:
        s.encode("utf-8")
    except UnicodeEncodeError:
        return False
    return True


def strict_json(raw: object) -> ParseResult:
    if not isinstance(raw, str):
        return ParseResult(False, "not_text")
    if len(raw) > MAX_RAW_CHARS:
        return ParseResult(False, "too_long")
    try:
        obj = json.loads(raw, object_pairs_hook=_no_dupes, parse_constant=_no_constants,
                         parse_float=_finite_float)
    except RecursionError:
        return ParseResult(False, "too_deep")
    except ValueError as e:                    # JSONDecodeError is a ValueError
        return ParseResult(False, "invalid_json:" + type(e).__name__)
    return ParseResult(True, None, {"value": obj})


def parse_b(raw: object) -> ParseResult:
    """Validate a mode-B completion.  ok=False means: abstain as ``malformed_output``."""
    pr = strict_json(raw)
    if not pr.ok:
        return pr
    obj = pr.data["value"]
    if not isinstance(obj, dict):
        return ParseResult(False, "top_level_not_object")
    if set(obj) != set(B_KEYS):
        return ParseResult(False, "wrong_keys")
    for k in MENTION_KEYS:
        if type(obj[k]) is not str or not obj[k] or len(obj[k]) > MAX_QUOTE_CHARS or not _utf8_ok(obj[k]):
            return ParseResult(False, f"bad_quote:{k}")
    for k, vals in ITEM_ANSWERS.items():
        it = obj[k]
        if not isinstance(it, dict) or set(it) != {"answer", "quote"}:
            return ParseResult(False, f"bad_item:{k}")
        a, q = it["answer"], it["quote"]
        if type(a) is not str or a not in vals:
            return ParseResult(False, f"bad_answer:{k}")
        if type(q) is not str or len(q) > MAX_QUOTE_CHARS or not _utf8_ok(q):
            return ParseResult(False, f"bad_quote:{k}")
        if a == "not_reported" and q != "":
            return ParseResult(False, f"quote_on_not_reported:{k}")
        if a != "not_reported" and q == "":
            return ParseResult(False, f"answer_without_quote:{k}")
    return ParseResult(True, None, obj)


def to_candidate_facts(obj: dict) -> list[dict]:
    """Facts for ``pipeline.QuoteJsonExtractor`` from a parse_b-validated object (every quote of
    an answered item is non-empty there; whether it is in the text is the gate's question)."""
    facts = [dict(predicate="drug_mention", polarity="present", value="suspect", quote=obj["suspect_drug_quote"]),
             dict(predicate="ae_mention", polarity="present", value=None, quote=obj["adverse_event_quote"])]
    for k in ITEM_ANSWERS:
        it = obj[k]
        if it["answer"] != "not_reported":
            facts.append(dict(predicate=k, polarity="present", value=it["answer"], quote=it["quote"]))
    return facts


def decide_a(logprobs: object) -> dict:
    """Mode A decision from the recorded option log-probabilities.

    ``logprobs`` maps each of ``A_OPTIONS`` to the model's total log-probability of that option
    string after the forced prefix ``{"category": "``.  The answer is the arg-max (ties: the
    earlier option in ``A_OPTIONS``); ``confidence`` is its probability renormalised over the
    five options.  A malformed record (missing option, non-finite or non-number value) is the
    abstention ``malformed_output``."""
    if not isinstance(logprobs, dict) or set(logprobs) != set(A_OPTIONS):
        return dict(category=None, abstain="malformed_output", confidence=None, probs=None)
    vals = []
    for o in A_OPTIONS:
        v = logprobs[o]
        if type(v) not in (int, float) or not math.isfinite(v):
            return dict(category=None, abstain="malformed_output", confidence=None, probs=None)
        vals.append(float(v))
    m = max(vals)
    ex = [math.exp(v - m) for v in vals]
    z = sum(ex)
    probs = {o: e / z for o, e in zip(A_OPTIONS, ex)}
    best = A_OPTIONS[vals.index(m)]
    if best == "abstain":
        return dict(category=None, abstain="model_abstained", confidence=probs[best], probs=probs)
    return dict(category=best, abstain=None, confidence=probs[best], probs=probs)
