"""pipeline.py -- narrative -> Extractor -> verifier gate -> Naranjo rulebook -> category or
typed abstention, plus the injected extractor interfaces and signed local overrides.

ADJ-CPU-FIRST in one picture::

    narrative bytes
         |
         v   NONDETERMINISTIC EDGE (recorded)             any object with .extract(text)
    +-----------+  candidate facts, each a byte span      PointerExtractor  (this phase)
    | Extractor |  ------------------------------------>  QuoteJsonExtractor (phase-3 LLM arms)
    +-----------+
         |  signed local overrides (reviewer) are applied here, then everything below is
         v  DETERMINISTIC and recomputed, never trusted
    +-----------+  admits a fact only if: vocabulary ok, span == input bytes, no contradiction
    | the gate  |  drops (and logs) the rest; never repairs
    +-----------+
         |
         v
    +-----------+  Naranjo score + category, or a TYPED abstention:
    | rulebook  |  no_subject | contradiction | key_fact_not_reported | low_confidence
    +-----------+
         |
         v   one JSON record per case (hashes of input, weights, code, rulebook, pipeline)

Dependency injection (CLAUDE.md rule 16): ``run_case`` receives the extractor as an argument
and never builds one.  A ``DirectAnswerer`` is the phase-3 "ask the LLM for the category and skip
the rulebook" arm; it plugs into the same scorer.  The weights file, the rulebook module and the
override keys are likewise passed in by the application boundary (evaluate.py, verify_record.py).
"""

from __future__ import annotations

import hashlib
import hmac
import importlib.util
import json
import os
from dataclasses import dataclass, field
from typing import Protocol

import adj106_core as C


def _load(name: str, path: str):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


COMMON_PATH = os.path.join(C.ROOT, "training", "common.py")
COMMON = _load("adj106_common", COMMON_PATH)
RB = _load("adj106_naranjo", C.RULEBOOK_PATH)

SCHEMA = "adj106.record/1"
ABSTAIN_REASONS = ("no_subject", "contradiction", "key_fact_not_reported", "low_confidence")

# Demo HMAC keys (hex).  Public on purpose: this experiment demonstrates the MECHANISM of
# reviewer-signed overrides.  HMAC is symmetric, so these signatures prove nothing about
# authorship; real use needs asymmetric signatures (the verifier would hold public keys only).
DEMO_KEYS = {"reviewer:alice": "61646a3130362064656d6f206b657920616c696365",
             "reviewer:bob": "61646a3130362064656d6f206b657920626f62"}


def pipeline_sha256() -> str:
    return C.file_sha256(os.path.abspath(__file__))


def rulebook_sha256() -> str:
    return C.file_sha256(C.RULEBOOK_PATH)


def vocabulary_sha256() -> str:
    return C.file_sha256(COMMON_PATH)


# ---------------------------------------------------------------------------
# Injected interfaces.
# ---------------------------------------------------------------------------
@dataclass
class ExtractionResult:
    """What an extractor hands to the gate.  ``facts`` are CANDIDATES (untrusted); ``info`` is
    whatever the extractor wants recorded (logits hash, raw LLM completion hash, ...)."""

    facts: list[dict]
    info: dict = field(default_factory=dict)
    rejected: list[dict] = field(default_factory=list)   # candidates the extractor itself withheld


class Extractor(Protocol):
    """Anything that turns narrative text into candidate facts with byte spans."""

    kind: str

    def extract(self, text: str) -> ExtractionResult: ...

    def model_block(self) -> dict: ...


class DirectAnswerer(Protocol):
    """Phase-3 direct-answer arm: asks for the Naranjo category itself, skipping the rulebook."""

    kind: str

    def answer(self, text: str) -> dict: ...   # {"category": str|None, "abstain": str|None}


def run_direct(answerer: DirectAnswerer, text: str) -> dict:
    out = answerer.answer(text)
    cat = out.get("category")
    if cat is not None and cat not in RB.NARANJO_CATEGORIES:
        return {"category": None, "abstain": "invalid_category"}
    return {"category": cat, "abstain": None if cat else (out.get("abstain") or "abstain")}


class PointerExtractor:
    """The ADJ106 pointer/copy tagger (v2: one encoder, two label layers, README section 10).
    ``thresholds`` maps "item" / "other" to the minimum span score; the groups are exactly the
    layers (layer A = items, layer B = everything else).  A span below its threshold is withheld
    and listed (with its score) under ``rejected``, which is how the explicit per-predicate
    ``not_reported`` states carry their best candidate.  Spans of the two layers may overlap (an
    item sentence and the drug name inside it); the gate takes each on its own."""

    kind = "pointer-tagger"

    def __init__(self, params, weights_sha256: str, thresholds: dict[str, float], train_meta: dict | None = None):
        self.p = params
        self.weights_sha256 = weights_sha256
        self.thresholds = dict(thresholds)
        self.train_meta = train_meta or {}
        self._cache: dict[str, tuple[list[dict], str]] = {}

    def tag(self, raw: bytes) -> tuple[list[dict], str]:
        k = C.sha_bytes(raw)
        if k not in self._cache:
            self._cache[k] = C.tag_document(self.p, raw)
        return self._cache[k]

    def extract(self, text: str) -> ExtractionResult:
        raw = text.encode("utf-8")
        spans, lh = self.tag(raw)
        facts, rej = [], []
        for sp in spans:
            c = sp["cls"]
            group = "item" if c < C.N_ITEM_CLASSES else "other"
            f = C.fact_from_class(c)
            f.update(byte_start=sp["byte_start"], byte_end=sp["byte_end"], score=round(sp["score"], 6))
            try:
                f["quote"] = raw[sp["byte_start"]: sp["byte_end"]].decode("utf-8")
            except UnicodeDecodeError:
                rej.append(dict(predicate=f["predicate"], reason="quote_not_utf8", score=f["score"],
                                byte_start=sp["byte_start"], byte_end=sp["byte_end"]))
                continue
            if sp["score"] < self.thresholds[group]:
                rej.append(dict(predicate=f["predicate"], value=f["value"], reason="below_threshold",
                                score=f["score"], byte_start=f["byte_start"], byte_end=f["byte_end"]))
                continue
            facts.append(f)
        for i, f in enumerate(facts):
            f["id"] = f"e{i}"
        return ExtractionResult(facts, dict(logits_sha256=lh, n_windows=len(C.windows(raw)),
                                            thresholds=self.thresholds), rej)

    def model_block(self) -> dict:
        return dict(kind=self.kind, weights_sha256=self.weights_sha256, param_count=C.param_count(self.p),
                    code_sha256=C.code_sha256(), thresholds=self.thresholds,
                    arch=self.train_meta.get("arch"), training=self.train_meta)


class QuoteJsonExtractor:
    """Adapter for an LLM that answers with JSON ``{"facts": [{predicate, value, polarity,
    quote, [attrs], [byte_start, byte_end]}]}``.  ``complete`` is injected (text -> str); this
    class never talks to a model itself.

    The LLM's offsets are not trusted and its quote is not trusted: if it gave offsets they
    are kept and the gate checks them against the bytes; if it gave only a quote, the quote is
    located in the input, and an absent or AMBIGUOUS quote (more than one occurrence) is
    rejected rather than guessed.
    """

    kind = "quote-json"

    def __init__(self, complete, model_id: str = "injected"):
        self.complete = complete
        self.model_id = model_id

    def extract(self, text: str) -> ExtractionResult:
        raw = text.encode("utf-8")
        completion = self.complete(text)
        info = dict(completion_sha256=C.sha_bytes(completion.encode("utf-8")))
        facts, rej = [], []
        try:
            items = json.loads(completion)["facts"]
            if not isinstance(items, list):
                raise TypeError("facts is not a list")
        except (ValueError, KeyError, TypeError):
            return ExtractionResult([], dict(info, parse_error=True), [])
        for i, it in enumerate(items):
            if not isinstance(it, dict):
                rej.append(dict(reason="not_an_object"))
                continue
            f = dict(it)
            f["id"] = f"q{i}"
            f.setdefault("polarity", "present")
            f.setdefault("value", None)
            q = f.get("quote")
            if "byte_start" not in f and isinstance(q, str) and q:
                qb = q.encode("utf-8")
                at, pos = [], raw.find(qb)
                while pos != -1:
                    at.append(pos)
                    pos = raw.find(qb, pos + 1)
                if len(at) != 1:
                    rej.append(dict(predicate=f.get("predicate"), reason="quote_absent" if not at else "quote_ambiguous",
                                    occurrences=len(at)))
                    continue
                f["byte_start"], f["byte_end"] = at[0], at[0] + len(qb)
            facts.append(f)
        return ExtractionResult(facts, info, rej)

    def model_block(self) -> dict:
        return dict(kind=self.kind, model_id=self.model_id)


# ---------------------------------------------------------------------------
# The verifier gate.
# ---------------------------------------------------------------------------
def vocab_problem(f: dict) -> str | None:
    """Why a fact is outside the closed vocabulary, or None."""
    p = f.get("predicate")
    if type(p) is not str or p not in COMMON.PREDICATES:
        return "predicate_outside_vocabulary"
    if f.get("polarity") not in COMMON.POLARITIES:
        return "polarity_outside_vocabulary"
    allowed = COMMON.PREDICATES[p]
    v = f.get("value")
    if allowed is None:
        if v is not None:
            return "value_not_allowed"
    elif v not in allowed:
        return "value_outside_vocabulary"
    if p in COMMON.ITEM_PREDICATES and f["polarity"] != "present":
        return "item_polarity_must_be_present"
    attrs = f.get("attrs")
    if attrs is not None:
        spec = COMMON.ATTRS.get(p)
        if spec is None or not isinstance(attrs, dict) or set(attrs) - set(spec):
            return "attrs_outside_vocabulary"
        if any(attrs[k] not in spec[k] for k in attrs):
            return "attr_value_outside_vocabulary"
    return None


def gate(raw: bytes, candidates: list[dict]) -> tuple[list[dict], list[dict]]:
    """(admitted, rejected).  A fact passes only with vocabulary ok AND span == input bytes."""
    admitted, rejected = [], []
    for f in candidates:
        why = vocab_problem(f)
        if why is None and not COMMON.verify_span(raw, f.get("byte_start"), f.get("byte_end"), f.get("quote")):
            why = "span_not_input_bytes"
        if why:
            rejected.append(dict(id=f.get("id"), predicate=f.get("predicate"), reason=why))
        else:
            admitted.append(f)
    return admitted, rejected


# ---------------------------------------------------------------------------
# Signed overrides.
# ---------------------------------------------------------------------------
def canon_payload(o: dict) -> str:
    return C.canon({k: v for k, v in o.items() if k not in ("signature", "by")} | {"by": o.get("by")})


def sign(keys: dict, o: dict) -> dict:
    o = dict(o)
    o["signature"] = hmac.new(bytes.fromhex(keys[o["by"]]), canon_payload(o).encode(), hashlib.sha256).hexdigest()
    return o


def signature_ok(keys: dict, o: dict) -> bool:
    try:
        k = (keys or {}).get(o.get("by"))
        if k is None or not isinstance(o.get("signature"), str):
            return False
        want = hmac.new(bytes.fromhex(k), canon_payload(o).encode(), hashlib.sha256).hexdigest()
        return hmac.compare_digest(want, o["signature"])
    except (TypeError, ValueError, AttributeError):
        return False


MIN_PATTERN_BYTES = 8       # a phrase rule keyed by fewer bytes would match almost everywhere
MAX_OCCURRENCES = 64        # and a rule that fires more often than this is a mistake, not a correction
MAX_OVERRIDES = 1000


def _occurrences(raw: bytes, pat: bytes, cap: int) -> list[int]:
    """Start offsets of ``pat`` in ``raw`` (overlaps allowed), at most ``cap + 1`` of them, one pass."""
    out, pos = [], raw.find(pat)
    while pos != -1 and len(out) <= cap:
        out.append(pos)
        pos = raw.find(pat, pos + 1)
    return out


def override_matches(o: dict, sha: str, raw: bytes) -> bool:
    """Does override ``o`` apply to this input?  Computable from bytes alone, which is what
    makes the blast radius predictable before anything is recomputed."""
    if not isinstance(o, dict):
        return False
    if o.get("kind") == "phrase_rule":
        pat = o.get("pattern")
        return isinstance(pat, str) and bool(pat) and pat.encode("utf-8", "replace") in raw
    return o.get("input_sha256") == sha


def _overlaps(f: dict, spans: list[tuple[int, int]], predicate: str) -> bool:
    return (f.get("predicate") == predicate and type(f.get("byte_start")) is int and type(f.get("byte_end")) is int
            and any(f["byte_start"] < e and s < f["byte_end"] for s, e in spans))


def apply_overrides(raw: bytes, sha: str, cands: list[dict], overrides: list[dict], keys: dict | None):
    """Returns (new candidates, applied log, ignored log).

    Every override must carry its own SIGNED integer ``index`` (its position in the reviewer's
    file; fact ids ``o<index>`` derive from it, so numbering is the same for the producer and
    the verifier whatever list each was handed).  Unsigned / badly signed / malformed overrides
    are ignored and logged.  ``keys`` is None or {} -> every override is ignored: there are no
    default keys.  Added facts still go through the gate afterwards.
    """
    keys = keys or {}
    cands = [dict(f) for f in cands]
    applied, ignored, seen = [], [], set()
    for o in list(overrides or [])[:MAX_OVERRIDES]:
        if not override_matches(o, sha, raw):
            continue
        idx = o.get("index") if type(o.get("index")) is int else None
        kind = o.get("kind")
        if idx is None:
            ignored.append(dict(index=None, kind=kind, reason="missing_index"))
            continue
        if not signature_ok(keys, o):
            ignored.append(dict(index=idx, kind=kind, reason="bad_signature"))
            continue
        if idx in seen:                       # two overrides may not share an index (fact ids o<index>)
            ignored.append(dict(index=idx, kind=kind, reason="duplicate_index"))
            continue
        seen.add(idx)
        try:
            cands, effect = _apply_one(raw, cands, o, idx)
        except (KeyError, TypeError, ValueError) as ex:
            ignored.append(dict(index=idx, kind=kind, reason=f"malformed:{type(ex).__name__}"))
            continue
        if effect is None:
            ignored.append(dict(index=idx, kind=kind, reason="rejected_by_limits_or_unknown_kind"))
            continue
        applied.append(dict(index=idx, kind=kind, by=o["by"], effect=effect, override=o))
    return cands, applied, ignored


def _apply_one(raw: bytes, cands: list[dict], o: dict, idx: int):
    kind = o["kind"]
    if kind in ("fact_add", "fact_set"):
        s, e = o["byte_start"], o["byte_end"]
        if type(s) is not int or type(e) is not int or not 0 <= s < e <= len(raw):
            raise ValueError("span")
        before = len(cands)
        if kind == "fact_set":
            cands = [f for f in cands if not _overlaps(f, [(s, e)], o["predicate"])]
        fact = dict(id=f"o{idx}", predicate=o["predicate"], polarity=o.get("polarity", "present"), value=o.get("value"),
                    byte_start=s, byte_end=e, quote=raw[s:e].decode("utf-8", "replace"), source=f"override:{o['by']}")
        if "attrs" in o:
            fact["attrs"] = o["attrs"]
        cands.append(fact)
        return cands, "added" if kind == "fact_add" else f"set:+1/-{before - len(cands) + 1}"
    if kind == "fact_drop":
        before = len(cands)
        cands = [f for f in cands if not (f.get("byte_start") == o["byte_start"] and f.get("byte_end") == o["byte_end"]
                                          and f.get("predicate") == o.get("predicate", f.get("predicate")))]
        return cands, f"dropped:{before - len(cands)}"
    if kind == "phrase_rule":
        pat = o["pattern"].encode("utf-8")
        if len(pat) < MIN_PATTERN_BYTES:
            return cands, None
        occ = _occurrences(raw, pat, MAX_OCCURRENCES)
        if len(occ) > MAX_OCCURRENCES:
            return cands, None
        spans = [(a, a + len(pat)) for a in occ]
        keep = [f for f in cands if not _overlaps(f, spans, o["predicate"])]
        dropped = len(cands) - len(keep)
        for a, b in spans:                       # single pass; one new fact per occurrence
            keep.append(dict(id=f"o{idx}_{a}", predicate=o["predicate"], polarity="present", value=o["value"],
                             byte_start=a, byte_end=b, quote=o["pattern"], source=f"override:{o['by']}"))
        return keep, f"rule:+{len(spans)}/-{dropped}"
    return cands, None


# ---------------------------------------------------------------------------
# One case.
# ---------------------------------------------------------------------------
def item_states(admitted: list[dict], rejected_by_extractor: list[dict]) -> dict:
    """Explicit per-predicate output: reported (ids) or not_reported (with the best withheld
    candidate's score, if any)."""
    out = {}
    for pred in C.ITEM_PREDS:
        ids = [f["id"] for f in admitted if f["predicate"] == pred]
        if ids:
            out[pred] = dict(state="reported", facts=ids)
        else:
            sc = [r["score"] for r in rejected_by_extractor if r.get("predicate") == pred and "score" in r]
            out[pred] = dict(state="not_reported", best_withheld_score=max(sc) if sc else None)
    return out


def confidence(admitted: list[dict]) -> float:
    """The weakest admitted item fact (1.0 when the extractor reports no scores)."""
    sc = [f["score"] for f in admitted if f["predicate"] in COMMON.ITEM_PREDICATES and "score" in f]
    return min(sc) if sc else 1.0


def record_hash(rec: dict) -> str:
    return C.sha_bytes(C.canon({k: v for k, v in rec.items() if k != "record_sha256"}).encode())


def run_case(extractor, text: str, min_conf: float = 0.0, overrides: list[dict] | None = None,
             keys: dict | None = None, rulebook=None, rulebook_sha: str | None = None) -> dict:
    """narrative -> record.  ``min_conf``: below it a case that would be answered abstains
    (``low_confidence``); it exists for the risk-coverage sweep and defaults to off."""
    raw = text.encode("utf-8")
    sha = C.sha_bytes(raw)
    res = extractor.extract(text)
    cands, applied, ignored = apply_overrides(raw, sha, res.facts, overrides or [], keys)
    admitted, rejected = gate(raw, cands)
    rb = rulebook or RB                       # the verifier injects the rulebook it hash-checked
    ass = rb.assess_naranjo(admitted)
    who = rb.assess_who_umc(admitted)
    conf = confidence(admitted)
    abstain = ass["abstain"]
    if abstain is None and conf < min_conf:
        abstain = "low_confidence"
    rec = dict(
        schema=SCHEMA,
        input=dict(sha256=sha, length=len(raw)),
        model=dict(extractor=extractor.model_block(), pipeline_sha256=pipeline_sha256(),
                   rulebook_sha256=rulebook_sha or rulebook_sha256(), vocabulary_sha256=vocabulary_sha256()),
        extraction=dict(kind=extractor.kind, info=res.info, candidates=res.facts, withheld=res.rejected),
        overrides=dict(applied=applied, ignored=ignored),   # only overrides that MATCHED this input
        gate=dict(admitted=[f["id"] for f in admitted], rejected=rejected),
        facts=admitted,
        item_states=item_states(admitted, res.rejected),
        rulebook=dict(naranjo=ass, who_umc=who),
        decision=dict(category=None if abstain else ass["category"], abstain=abstain,
                      category_if_forced=ass["category_if_forced"], confidence=conf, min_conf=min_conf),
        numerics=C.numerics())
    rec["record_sha256"] = record_hash(rec)
    return rec


def score_arm_case(category: str | None, gold: str | None) -> str:
    """right / wrong / abstain against a gold category (None gold = nothing to compare)."""
    if category is None:
        return "abstain"
    return "right" if category == gold else "wrong"
