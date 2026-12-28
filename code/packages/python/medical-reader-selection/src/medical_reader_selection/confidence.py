"""Reconstruct a raw span diagnostic without changing decoding or grounding.

The frozen decoder withholds low-confidence spans but omits confidence on its
accepted outputs. This helper recovers exactly the same minimum posterior from
already-produced logits and original argmax labels. It cannot validate source
quotes, choose spans/thresholds, load a model or measure calibration.
"""

from math import exp, isfinite, log

HEADS = ("kind", "subject", "predicate", "value", "polarity", "time", "certainty")


def span_confidence(outputs, selected, start, end):
    """Return minimum pooled-attribute and per-byte BIO posterior for one raw span."""
    if (
        type(outputs) is not dict
        or len(outputs) != 8
        or set(outputs) != {"bio", *HEADS}
        or type(selected) is not dict
        or len(selected) != 7
        or set(selected) != set(HEADS)
        or type(start) is not int
        or type(end) is not int
    ):
        raise ValueError("exact raw heads, labels and span are required")
    if type(outputs["bio"]) not in (list, tuple) or not 1 <= len(outputs["bio"]) <= 2048:
        raise ValueError("source-length budget exceeded")
    count = len(outputs["bio"])
    if not 0 <= start < end <= count:
        raise ValueError("span outside raw output")
    for name in ("bio", *HEADS):
        rows = outputs[name]
        if type(rows) not in (list, tuple) or len(rows) != count:
            raise ValueError("head/source shapes differ")
        if type(rows[0]) not in (list, tuple) or not 1 <= len(rows[0]) <= 256:
            raise ValueError("class budget exceeded")
        width = len(rows[0])
        if name == "bio" and width != 3:
            raise ValueError("BIO has exactly three classes")
        for row in rows:
            if (
                type(row) not in (list, tuple)
                or len(row) != width
                or any(
                    type(v) not in (int, float) or not -1e6 <= v <= 1e6 or not isfinite(v)
                    for v in row
                )
            ):
                raise ValueError("nonfinite, unbounded or inconsistent logits")
        if name != "bio" and (type(selected[name]) is not int or not 0 <= selected[name] < width):
            raise ValueError("raw label index outside head")

    def posterior(values, index):
        maximum = max(values)
        return exp(values[index] - (maximum + log(sum(exp(v - maximum) for v in values))))

    confidence = 1.0
    for name in HEADS:
        pooled = [
            sum(outputs[name][i][j] for i in range(start, end)) / (end - start)
            for j in range(len(outputs[name][0]))
        ]
        chosen = max(range(len(pooled)), key=pooled.__getitem__)
        if chosen != selected[name]:
            raise ValueError("labels differ from original raw argmax; grounding is separate")
        confidence = min(confidence, posterior(pooled, chosen))
    return min(
        confidence,
        *(posterior(outputs["bio"][i], 1 if i == start else 2) for i in range(start, end)),
    )
