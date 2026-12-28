"""Source-linked per-note evidence from explicitly bound unchanged services.

No callback can turn this report into clinical truth or grant TEST/promotion
authority. Counts are cross-checked against the actual source-span/attribute
multisets so reporting cannot silently discard model-inexpressible references.
"""

from collections import Counter
from hashlib import sha256
from math import isfinite

ATTRIBUTES = ("kind", "subject", "predicate", "value", "polarity", "time", "certainty")


def _signature(item, *, gold=False):
    span = item if gold else item["span"]
    return (span["start"], span["end"], *(item[k] for k in ATTRIBUTES))


def _state(item):
    return (
        item["span"]["start"],
        item["span"]["end"],
        item["quote"],
        *(item[k] for k in ATTRIBUTES if k not in ("predicate", "value")),
    )


def _counts(source, gold, raw, validated, score):
    left = Counter(_signature(i, gold=True) for i in gold)
    right = Counter(_signature(i) for i in validated["items"])
    observed = score(source, gold, raw)
    expected = {
        "gold": sum(left.values()),
        "predicted": sum(right.values()),
        "correct": sum((left & right).values()),
    }
    if any(
        type(observed.get(k)) is not int or observed[k] != v
        for k, v in expected.items()
    ):
        raise ValueError("scorer differs from actual source-linked frame counts")
    for key in ("exact", "byte_valid", "complete"):
        if type(observed.get(key)) not in (bool, int) or observed[key] not in (0, 1):
            raise ValueError("missing bounded validation score")
    if bool(observed["exact"]) != (left == right):
        raise ValueError("exact-note flag differs from actual frames")
    return observed, list((left - right).elements()), list((right - left).elements())


def audit_note(
    row,
    outputs,
    vocabulary,
    table,
    *,
    threshold=0.0,
    checked_record,
    decode,
    validate,
    normalize,
    score,
    span_confidence,
):
    """Audit one <=128-byte event at its caller-frozen threshold, without search.

    All collaborators are explicit. Callers separately verify their source epochs
    and provide the same source/reference/table population for paired models.
    """
    checked_record(row)
    if (
        type(threshold) not in (int, float)
        or not 0 <= threshold <= 1
        or not isfinite(threshold)
    ):
        raise ValueError("explicit bounded fixed threshold required")
    source = row["text"].encode("utf-8")
    if not 1 <= len(source) <= 128:
        raise ValueError("event exceeds fixed byte context; never truncate")
    if (
        type(vocabulary) is not dict
        or len(vocabulary) != 7
        or set(vocabulary) != set(ATTRIBUTES)
        or type(outputs) is not dict
        or len(outputs) != 8
        or set(outputs) != {"bio", *ATTRIBUTES}
    ):
        raise ValueError("exact configured vocabulary and output heads required")
    for name in ("bio", *ATTRIBUTES):
        if name != "bio" and type(vocabulary[name]) not in (tuple, list):
            raise ValueError("explicit configured vocabulary is required")
        width = 3 if name == "bio" else len(vocabulary[name])
        if name != "bio" and (
            type(vocabulary[name]) not in (tuple, list)
            or not 1 <= width <= 256
            or any(
                type(v) is not str or not 1 <= len(v) <= 256 for v in vocabulary[name]
            )
            or len(set(vocabulary[name])) != width
        ):
            raise ValueError("invalid bounded configured vocabulary")
        rows = outputs[name]
        if type(rows) not in (tuple, list) or len(rows) != len(source):
            raise ValueError("logits and source byte populations differ")
        for values in rows:
            if (
                type(values) not in (tuple, list)
                or len(values) != width
                or any(
                    type(v) not in (int, float)
                    or not -1e6 <= v <= 1e6
                    or not isfinite(v)
                    for v in values
                )
            ):
                raise ValueError("invalid bounded finite logits")
    raw, withheld = decode(source, outputs, vocabulary, threshold)
    validated = validate(source, raw)
    grounded, normalization = normalize(source, raw, table)
    validated_grounded = validate(source, grounded)
    if Counter(_state(i) for i in validated_grounded["items"]) - Counter(
        _state(i) for i in validated["items"]
    ):
        raise ValueError(
            "grounding introduced a span or changed assertion/source state"
        )
    raw_score, missing, extra = _counts(source, row["items"], raw, validated, score)
    grounded_score, grounded_missing, grounded_extra = _counts(
        source, row["items"], grounded, validated_grounded, score
    )
    gold_spans = {(i["start"], i["end"]): i for i in row["items"]}
    raw_spans = {(i["span"]["start"], i["span"]["end"]) for i in validated["items"]}
    correct_remaining = Counter(_signature(i, gold=True) for i in row["items"])
    confidences, attribute_errors = [], Counter()
    for item in validated["items"]:
        start, end = item["span"]["start"], item["span"]["end"]
        if source[start:end].decode("utf-8") != item["quote"]:
            raise ValueError("raw quote differs from exact original bytes")
        labels = {k: vocabulary[k].index(item[k]) for k in ATTRIBUTES}
        confidence = span_confidence(outputs, labels, start, end)
        signature = _signature(item)
        correct = correct_remaining[signature] > 0
        if correct:
            correct_remaining[signature] -= 1
        confidences.append(
            {"span": item["span"], "confidence": confidence, "joint_correct": correct}
        )
        gold = gold_spans.get((start, end))
        if gold is not None:
            attribute_errors.update(k for k in ATTRIBUTES if gold[k] != item[k])
    absent = {
        key: sorted({i[key] for i in row["items"]} - set(vocabulary[key]))
        for key in ATTRIBUTES
    }
    return {
        "record": row,
        "source_sha256": sha256(source).hexdigest(),
        "threshold": threshold,
        "raw_completion": raw,
        "grounded_completion": grounded,
        "raw_score": raw_score,
        "grounded_score": grounded_score,
        "raw_withheld": withheld,
        "normalization": normalization,
        "accepted_confidence": confidences,
        "diagnostics": {
            "missing_raw_joint_frames": missing,
            "extra_raw_joint_frames": extra,
            "missing_grounded_joint_frames": grounded_missing,
            "extra_grounded_joint_frames": grounded_extra,
            "missing_gold_boundaries": sorted(set(gold_spans) - raw_spans),
            "extra_raw_boundaries": sorted(raw_spans - set(gold_spans)),
            "attribute_errors_at_exact_boundaries": dict(attribute_errors),
            "gold_labels_absent_from_model": absent,
            "accepted_confidence_coverage": {
                "reported": len(confidences),
                "raw_frames": len(validated["items"]),
            },
            "clinical_validation": False,
        },
    }
