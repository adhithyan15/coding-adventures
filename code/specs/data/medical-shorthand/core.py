"""Pure language-to-ADJ boundary: exact source anchors, no medical evaluator.

The model supplies interpretations, never code. This module validates the
small structural vocabulary and emits data relations into the existing ADJ
language. Host I/O and model execution are confined to explicit CLI adapters.
"""

from __future__ import annotations

import hashlib
import json
import re

VERSION = 1
MAX_NOTE = 65536
ATOM = re.compile(r"[a-z][a-z0-9_]{0,79}\Z")
KINDS = ("fact", "uncertainty", "query")
POLARITIES = ("affirmed", "denied")
CERTAINTIES = ("certain", "possible", "unknown")
TIMES = ("current", "historical", "planned", "unspecified")
FIELDS = ("kind", "quote", "occurrence", "subject", "predicate", "value", "polarity", "certainty", "time")

# These are workflow policies, not clinical diagnostic rules. The text is a
# separate snapshot so each fired rule can be checked back to its own warrant.
POLICY = (
    b"A possible finding requires clarification about its subject, predicate, value, polarity and time.\n"
    b"A question about a finding requiring clarification in the same scope remains open.\n"
    b"A question without an explicit time can request clarification about any time.\n"
    b"Uninterpreted source text requires review.\n"
)
RULES = (
    ("needs_clarification($S, $P, $V, $Pol, $T)", "finding($S, $P, $V, $Pol, possible, $T)"),
    ("open_question($S, $P, $V, $Pol, $T)", "asked($S, $P, $V, $Pol, $T), needs_clarification($S, $P, $V, $Pol, $T)"),
    ("open_question($S, $P, $V, $Pol, unspecified)", "asked($S, $P, $V, $Pol, unspecified), needs_clarification($S, $P, $V, $Pol, $T)"),
    ("needs_review($Fragment)", "uninterpreted($Fragment)"),
)


class Invalid(ValueError):
    """The producer's output cannot enter the reasoning boundary."""


def digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def canonical(value: object) -> bytes:
    """Stable UTF-8 JSON. No timestamps, NaNs or locale-dependent values."""
    return (json.dumps(value, sort_keys=True, ensure_ascii=False, allow_nan=False, separators=(",", ":")) + "\n").encode()


def text(value: object, name: str, maximum: int = MAX_NOTE) -> str:
    if not isinstance(value, str) or not value or len(value.encode("utf-8")) > maximum:
        raise Invalid(f"invalid {name}")
    return value


def anchor(source: bytes, quote: str, occurrence: int) -> dict:
    """Find an exact zero-based occurrence. Character indices never enter ADJ."""
    quote_bytes = text(quote, "quote").encode()
    if type(occurrence) is not int or not 0 <= occurrence <= 1024:
        raise Invalid("occurrence must be a nonnegative integer <= 1024")
    start = -1
    for _ in range(occurrence + 1):
        start = source.find(quote_bytes, start + 1)
        if start < 0:
            raise Invalid("quote occurrence is absent from original bytes")
    # Decoding also establishes UTF-8 boundaries, including for future producers
    # that supply pointers instead of quoted strings.
    source[:start].decode("utf-8")
    end = start + len(quote_bytes)
    source[end:].decode("utf-8")
    return {"quote": quote, "start": start, "end": end, "snapshot": digest(source)}


def validate(source: bytes, obj: object) -> dict:
    source.decode("utf-8")
    if not source or len(source) > MAX_NOTE:
        raise Invalid("note must contain 1..65536 UTF-8 bytes")
    if not isinstance(obj, dict) or set(obj) != {"items", "discards"}:
        raise Invalid("expected exactly items and discards")
    if any(not isinstance(obj[k], list) or len(obj[k]) > 256 for k in obj):
        raise Invalid("items and discards must be arrays of at most 256 entries")
    items, discards = [], []
    covered = bytearray(len(source))
    for item in obj["items"]:
        if not isinstance(item, dict) or set(item) not in (set(FIELDS), set(FIELDS) - {"occurrence"}):
            raise Invalid("item fields do not match contract")
        item = dict(item)
        if "occurrence" not in item:
            quote = text(item["quote"], "quote").encode()
            first = source.find(quote)
            if first < 0 or source.find(quote, first + 1) >= 0:
                raise Invalid("quote without occurrence must appear exactly once")
            item["occurrence"] = 0
        for field in ("subject", "predicate", "value"):
            if not isinstance(item[field], str) or not ATOM.fullmatch(item[field]):
                raise Invalid(f"{field} must be a lowercase ADJ atom")
        for field, choices in (("kind", KINDS), ("polarity", POLARITIES), ("certainty", CERTAINTIES), ("time", TIMES)):
            if item[field] not in choices:
                raise Invalid(f"invalid {field}")
        if item["kind"] == "uncertainty" and item["certainty"] != "possible":
            raise Invalid("uncertainty requires possible certainty")
        if item["kind"] == "fact" and item["certainty"] != "certain":
            raise Invalid("uncertain assertions must use uncertainty kind")
        if item["kind"] == "query" and item["certainty"] != "unknown":
            raise Invalid("query requires unknown certainty")
        span = anchor(source, item["quote"], item["occurrence"])
        items.append(dict(item, span=span))
        covered[span["start"]:span["end"]] = b"\1" * (span["end"] - span["start"])
    for entry in obj["discards"]:
        if not isinstance(entry, dict) or set(entry) != {"quote", "occurrence", "reason"}:
            raise Invalid("discard requires quote, occurrence and reason")
        text(entry["reason"], "discard reason", 1000)
        span = anchor(source, entry["quote"], entry["occurrence"])
        discards.append(dict(entry, span=span))
        covered[span["start"]:span["end"]] = b"\1" * (span["end"] - span["start"])

    # Only layout separators may disappear. Uncovered words, question marks,
    # symbols and numerals remain explicit gaps, each grounded in its bytes.
    gaps, start = [], 0
    while start < len(source):
        if covered[start]:
            start += 1
            continue
        end = start + 1
        while end < len(source) and not covered[end]:
            end += 1
        quote = source[start:end].decode()
        if quote.strip(" \t\r\n;,.:"):
            gaps.append({"quote": quote, "start": start, "end": end, "snapshot": digest(source)})
        start = end
    return {"items": items, "discards": discards, "uninterpreted": gaps, "complete": not gaps}


def citation(span: dict, label: str, trust: str = "inferred") -> str:
    # JSON quoting matches the ADJ string escape syntax for the quotes,
    # backslashes and control characters a source can contain.
    quote = json.dumps(span["quote"], ensure_ascii=False)
    return f'quote {quote} at {span["start"]} snapshot "{span["snapshot"]}" source "{label}" trust {trust}'


def finding(item: dict) -> str:
    values = [item[k] for k in ("subject", "predicate", "value", "polarity", "certainty", "time")]
    return "finding(" + ", ".join(values) + ")"


def emit(validated: dict, policy: bytes = POLICY) -> bytes:
    if policy != POLICY:
        raise Invalid("unsupported workflow policy version")
    lines = ["% Medical language-to-ADJ v1; model interpretations are inferred, not clinical truth."]
    for item in validated["items"]:
        term = (f'asked({item["subject"]}, {item["predicate"]}, {item["value"]}, {item["polarity"]}, {item["time"]})'
                if item["kind"] == "query" else finding(item))
        lines.append(f'relate {term}\n    {citation(item["span"], "local medical note")}')
    for i, span in enumerate(validated["uninterpreted"]):
        lines.append(f'relate uninterpreted(fragment_{i})\n    {citation(span, "uninterpreted medical input")}')
    for (head, body), quote in zip(RULES, policy.decode().splitlines(), strict=True):
        span = anchor(policy, quote, 0)
        lines.append(f'rule {{ head: {head}\n    when: {body}\n    {citation(span, "demonstration workflow policy v1", "authoritative")}\n}}')
    # Enumerate all input relations as well as conclusions: a fact that did not
    # fire a rule must still reach the native citation verifier's proof path.
    lines += [
        "? finding($Subject, $Predicate, $Value, $Polarity, $Certainty, $Time)",
        "? asked($Subject, $Predicate, $Value, $Polarity, $Time)",
        "? uninterpreted($Fragment)",
        "? needs_clarification($Subject, $Predicate, $Value, $Polarity, $Time)",
        "? open_question($Subject, $Predicate, $Value, $Polarity, $Time)",
        "? needs_review($Fragment)",
    ]
    for index, item in enumerate(validated["items"]):
        if item["kind"] == "query":
            time = "$Time" if item["time"] == "unspecified" else item["time"]
            # Keep a binding query even with an explicit time: the CLI returns
            # relational recall (including an honest empty answer), not an LR
            # prior. Certainty must unify with the literal `certain` fact slot.
            if time == "$Time":
                goal = f'finding({item["subject"]}, {item["predicate"]}, {item["value"]}, {item["polarity"]}, certain, $Time)'
            else:
                # A small ADJ query rule carries the question's own source;
                # matching the explicit time happens in ADJ, not Python.
                name = f"question_{index}"
                body = f'finding({item["subject"]}, {item["predicate"]}, {item["value"]}, {item["polarity"]}, certain, {time})'
                lines.append(f'rule {{ head: {name}(supported)\n    when: {body}\n    {citation(item["span"], "local medical question")}\n}}')
                goal = f"{name}($Answer)"
            lines.append(f'? {goal}')
    return ("\n".join(lines) + "\n").encode()


def semantic_key(item: dict) -> tuple:
    return tuple(item[k] for k in ("kind", "subject", "predicate", "value", "polarity", "certainty", "time"))


def compare_spec(validated: dict, specification: dict) -> dict:
    """Structural equality is necessary, not sufficient, for training gold."""
    predicted = {semantic_key(item) for item in validated["items"]}
    intended = {semantic_key(item) for item in specification["items"]}
    return {"matches": predicted == intended and validated["complete"] and not validated["discards"],
            "missing": sorted(intended - predicted), "extra": sorted(predicted - intended)}


def make_spec(seed: int, index: int) -> dict:
    """Stable case families precede style variations and data splitting.

    These are structured concepts, not assistant-authored narrative training
    text. Only a pinned local teacher or licensed source supplies prose.
    """
    if type(seed) is not int or type(index) is not int or index < 0:
        raise Invalid("seed/index must be integers; index must be nonnegative")
    family = index // 3
    h = bytes.fromhex(digest(f"{seed}:{family}".encode()))
    symptom = ("chest_pain", "cough", "headache", "abdominal_pain", "dizziness", "rash")[h[0] % 6]
    condition = ("pneumonia", "migraine", "asthma", "diabetes", "hypertension", "anemia")[h[1] % 6]
    subject = ("patient", "mother", "father")[h[2] % 3]
    def row(kind, who, pred, value, polarity="affirmed", certainty="certain", when="current"):
        return {"kind": kind, "subject": who, "predicate": pred, "value": value, "polarity": polarity, "certainty": certainty, "time": when}
    items = [row("fact", "patient", "symptom", symptom, POLARITIES[h[3] % 2]),
             row("uncertainty", "patient", "condition", condition, certainty="possible"),
             row("query", "patient", "condition", condition, certainty="unknown", when="unspecified"),
             row("fact", subject, "condition", "diabetes", when="historical")]
    # The same semantic scenario sampled twice (even under different seeds)
    # must remain in the same split. Index-only grouping leaks paraphrases.
    family_hash = digest(canonical(items))
    split_number = int(family_hash[-4:], 16) % 100
    return {"id": f"s{seed}-{index:09d}", "family": f"clinical-{family_hash[:16]}",
            "split": "train" if split_number < 80 else "dev" if split_number < 90 else "test",
            "style": ("medical_shorthand", "patient_message", "dictated_note")[index % 3], "items": items}
