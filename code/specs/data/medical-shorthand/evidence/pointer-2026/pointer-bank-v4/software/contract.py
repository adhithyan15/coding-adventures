"""The evidence bottleneck, independent of a neural library or a specialty.

The network selects boundaries and attributes; this decoder alone constructs
quotes. A schema changes the allowed meanings without changing the byte format.
This is constrained classification, not an assertion of zero-shot understanding.
"""
from __future__ import annotations

import math

import core

ATTRIBUTES = ("kind", "subject", "predicate", "value", "polarity", "certainty", "time")


def schema(records: list[dict]) -> dict:
    """Build vocabulary from TRAIN only; held-out records never add labels."""
    if not records:
        raise core.Invalid("empty training set")
    result = {name: sorted({item[name] for row in records for item in row["items"]}) for name in ATTRIBUTES}
    check_schema(result)
    return result


def check_schema(value: object) -> None:
    if not isinstance(value, dict) or set(value) != set(ATTRIBUTES):
        raise core.Invalid("invalid attribute schema")
    for name, labels in value.items():
        if (not isinstance(labels, list) or not 1 <= len(labels) <= 4096
                or any(not isinstance(x, str) or not core.ATOM.fullmatch(x) for x in labels)
                or labels != sorted(set(labels))):
            raise core.Invalid(f"invalid vocabulary: {name}")
    for name, allowed in (("kind", core.KINDS), ("polarity", core.POLARITIES),
                          ("certainty", core.CERTAINTIES), ("time", core.TIMES)):
        if not set(value[name]) <= set(allowed):
            raise core.Invalid(f"unsupported {name}")


def checked_record(row: dict) -> dict:
    if not isinstance(row, dict) or not isinstance(row.get("text"), str):
        raise core.Invalid("record needs UTF-8 text")
    source = row["text"].encode()
    if not 1 <= len(source) <= 65536 or not isinstance(row.get("items"), list):
        raise core.Invalid("invalid record size/items")
    obj = {"items": [], "discards": []}
    for item in row["items"]:
        start, end = item.get("start"), item.get("end")
        if type(start) is not int or type(end) is not int or not 0 <= start < end <= len(source):
            raise core.Invalid("invalid source pointer")
        quote = source[start:end].decode()
        occurrence = sum(source[i:i + len(quote.encode())] == quote.encode() for i in range(start))
        obj["items"].append({**{k: item[k] for k in ATTRIBUTES}, "quote": quote, "occurrence": occurrence})
    validated = core.validate(source, obj)
    occupied = bytearray(len(source))
    for item, original in zip(validated["items"], row["items"], strict=True):
        span = item["span"]
        if (span["start"], span["end"]) != (original["start"], original["end"]):
            raise core.Invalid("pointer does not round-trip")
        if any(occupied[span["start"]:span["end"]]):
            raise core.Invalid("overlapping evidence frames are unsupported in student v1")
        occupied[span["start"]:span["end"]] = b"\1" * (span["end"] - span["start"])
    return validated


def byte_characters(source: bytes) -> list[tuple[int, int]]:
    result, start = [], 0
    for character in source.decode():
        end = start + len(character.encode())
        result.append((start, end))
        start = end
    return result


def log_probs(logits: list[float]) -> list[float]:
    if not logits or any(not math.isfinite(float(x)) for x in logits):
        raise core.Invalid("nonfinite/empty model output")
    top = max(logits)
    normalizer = top + math.log(sum(math.exp(float(x) - top) for x in logits))
    return [float(x) - normalizer for x in logits]


def bio_spans(source: bytes, logits: list[list[float]]) -> list[tuple[int, int]]:
    """Viterbi over characters, scoring each ORIGINAL byte.

    O/B/I are 0/1/2. A multibyte character receives O on every byte,
    B then I, or I on every byte. Thus no path can split a UTF-8 character.
    I cannot follow O. This constrains the model's search rather than snapping
    a selected citation to different bytes afterwards.
    """
    if not source or len(logits) != len(source) or any(len(x) != 3 for x in logits):
        raise core.Invalid("BIO output shape differs from source")
    probabilities = [log_probs(row) for row in logits]
    bounds = byte_characters(source)
    previous = [0.0, -math.inf, -math.inf]
    back = []
    for start, end in bounds:
        scores = [sum(probabilities[i][0] for i in range(start, end)),
                  probabilities[start][1] + sum(probabilities[i][2] for i in range(start + 1, end)),
                  sum(probabilities[i][2] for i in range(start, end))]
        current, parents = [], []
        for state in range(3):
            candidates = [p for p in range(3) if state != 2 or p != 0]
            parent = max(candidates, key=lambda p: previous[p])
            current.append(previous[parent] + scores[state])
            parents.append(parent)
        previous = current
        back.append(parents)
    state = max(range(3), key=lambda x: previous[x])
    path = []
    for parents in reversed(back):
        path.append(state)
        state = parents[state]
    path.reverse()
    spans, opened = [], None
    for (start, _), state in zip(bounds, path, strict=True):
        if state in (0, 1) and opened is not None:
            spans.append((opened, start))
            opened = None
        if state == 1:
            opened = start
    if opened is not None:
        spans.append((opened, len(source)))
    return spans


def decode(source: bytes, outputs: dict, vocabulary: dict, threshold: float = 0.0) -> tuple[dict, list[dict]]:
    check_schema(vocabulary)
    if not 0 <= threshold <= 1:
        raise core.Invalid("threshold must be in [0,1]")
    if set(outputs) != {"bio", *ATTRIBUTES}:
        raise core.Invalid("missing neural output head")
    for name in ATTRIBUTES:
        if len(outputs[name]) != len(source) or any(len(row) != len(vocabulary[name]) for row in outputs[name]):
            raise core.Invalid("attribute output shape differs from schema")
    result, withheld = {"items": [], "discards": []}, []
    for start, end in bio_spans(source, outputs["bio"]):
        attributes, confidence = {}, 1.0
        for name in ATTRIBUTES:
            pooled = [sum(float(outputs[name][i][j]) for i in range(start, end)) / (end - start)
                      for j in range(len(vocabulary[name]))]
            lp = log_probs(pooled)
            chosen = max(range(len(lp)), key=lambda i: lp[i])
            attributes[name] = vocabulary[name][chosen]
            confidence = min(confidence, math.exp(lp[chosen]))
        bio_confidence = min(math.exp(log_probs(outputs["bio"][i])[1 if i == start else 2])
                             for i in range(start, end))
        confidence = min(confidence, bio_confidence)
        quote = source[start:end].decode()
        occurrence = sum(source[i:i + end - start] == source[start:end] for i in range(start))
        item = {**attributes, "quote": quote, "occurrence": occurrence}
        try:
            core.validate(source, {"items": [item], "discards": []})
            if confidence < threshold:
                raise core.Invalid("below confidence threshold")
        except core.Invalid as error:
            withheld.append({"start": start, "end": end, "confidence": confidence, "reason": str(error)})
        else:
            result["items"].append(item)
    # Withheld text is left uncovered, never disguised as an approved discard.
    core.validate(source, result)
    return result, withheld


def scores(source: bytes, expected: list[dict], predicted: dict) -> dict:
    validated = core.validate(source, predicted)
    def key(item):
        span = item.get("span", item)
        return (span["start"], span["end"], *(item[k] for k in ATTRIBUTES))
    gold = {key(x) for x in expected}
    actual = {key(x) for x in validated["items"]}
    return {"gold": len(gold), "predicted": len(actual), "correct": len(gold & actual),
            "exact": gold == actual, "complete": validated["complete"], "byte_valid": True}
