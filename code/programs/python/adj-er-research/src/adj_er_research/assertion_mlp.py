"""Small CPU MLP for a target assertion or rejection on a proposed byte span.

Inference deliberately uses only the standard library. Training exports the
two weight matrices as JSON; no NumPy or training runtime is imported here.
"""

import re
from math import exp, sqrt
from zlib import crc32

from .assertion import _BACKGROUND, _CUES, _DENIAL, _UNKNOWN, proposals
from .contrast import TARGETS

HASH_SIZE = 512
SCALE = 2.5
_SCOPE = re.compile(
    r"\b(?:housemate|neighbou?r|wife|husband|parent|grandparent|family member|coworker|caregiver|daughter|son|someone else|past|formerly|last month|years earlier|previously|previous admission|their own|medical history|hx of)\b"
)
_NEGATIVE = re.compile(
    r"\b(?:denies|no|not|absent|denied|negative|never|without|neither|none)\b"
)
_AFFIRM = re.compile(
    r"\b(?:current|today|new|now|recent|newly|observed|arrival|acute|reports|present|positive|visible|marked|noted|onset)\b"
)
_DISTRACTOR = re.compile(
    r"\b(?:instructions|leaflet|screening|family history|exercise|resolved|prior admission|visitor|own symptoms|no longer)\b"
)


def vector(raw):
    """Return sparse indices and values for hashed bytes and assertion context."""
    text = " ".join(raw.decode().casefold().split())
    buf = b" " + text.encode() + b" "
    buckets = {
        crc32(buf[i : i + w]) % HASH_SIZE
        for w in (2, 3, 4, 5)
        for i in range(len(buf) - w + 1)
    }
    unknown = _UNKNOWN.search(text)
    cue = [_CUES[t].search(text) for t in TARGETS]
    flags = [
        *cue,
        unknown,
        _DENIAL.search(_UNKNOWN.sub("", text)),
        _BACKGROUND.search(text),
        _SCOPE.search(text),
        _NEGATIVE.search(text),
        _AFFIRM.search(text),
        _DISTRACTOR.search(text),
        "?" in text,
        sum(map(bool, cue)) > 1,
    ]
    scale = 1 / sqrt(max(1, len(buckets)))
    return [(idx, scale) for idx in sorted(buckets)] + [
        (HASH_SIZE + i, SCALE) for i, value in enumerate(flags) if value
    ]


DIM = HASH_SIZE + 12


def predict(model, raw):
    hidden = model["b1"].copy()
    for i, scale in vector(raw):
        row = model["w1"][i]
        for j, value in enumerate(row):
            hidden[j] += value * scale
    logits = model["b2"].copy()
    for i, activation in enumerate(hidden):
        if activation > 0:
            for k, w in enumerate(model["w2"][i]):
                logits[k] += activation * w
    peak = max(logits)
    p = [exp(value - peak) for value in logits]
    return tuple(value / sum(p) for value in p)


def score_proposals(model, raw, span):
    """Consume the symptom page here. Return only offsets and scalar scores."""
    rows = []
    for start, end in proposals(raw, span):
        probabilities = predict(model, raw[start:end])
        index = max(range(len(probabilities)), key=probabilities.__getitem__)
        rows.append((start, end, index, probabilities[index]))
    return rows


def adjust(scored, selected, threshold):
    """Resolve conflicts after the last page without retaining any weight arrays."""
    protected = selected and selected["field"] + ":" + selected["value"] not in TARGETS
    claims = []
    for start, end, index, probability in scored:
        if index == 0 or probability < threshold:
            continue
        if protected and probability < 0.98:
            continue
        field, value = TARGETS[index - 1].split(":")
        claims.append(
            {
                "field": field,
                "value": value,
                "span": [start, end],
                "method": "assertion_mlp",
                "score": probability,
            }
        )
    return claims or ([selected] if protected else [])
