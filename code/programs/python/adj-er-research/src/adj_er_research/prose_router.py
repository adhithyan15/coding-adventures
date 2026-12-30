"""Offline CPU sentence-level multi-label route prediction. Standard library only."""

import math
import re
from functools import lru_cache
from zlib import crc32

from adj_er_research.schema import DIGITS, candidates

BOUNDARY = re.compile(rb"(?:[.;!]+(?=\s|$)|\s+\xe2\x80\x94\s+)")
BUCKETS = 8192


def segments(text):
    raw = text.encode("utf-8")
    for start, end in candidates(raw):
        lo = start
        for match in BOUNDARY.finditer(raw, start, end):
            if raw[lo : match.start()].strip():
                yield lo, match.start()
            lo = match.end()
        if raw[lo:end].strip():
            yield lo, end


@lru_cache(maxsize=32768)
def features(raw):
    buf = b" " + DIGITS.sub(b"#", b" ".join(raw.lower().split())) + b" "
    return tuple(
        sorted(
            {
                crc32(buf[i : i + w]) % BUCKETS
                for w in (3, 4, 5)
                for i in range(len(buf) - w + 1)
            }
        )
    )


def route(text, model):
    raw = text.encode("utf-8")
    best = [None] * len(model["experts"])
    for lo, hi in segments(text):
        ids = features(raw[lo:hi])
        rows = [model["embed"][i] for i in ids]
        scale = math.sqrt(max(1, len(ids)))
        hidden = [
            max(0.0, bias + math.fsum(column) / scale)
            for bias, column in zip(model["bias"], zip(*rows, strict=True), strict=True)
        ]
        for k, head in enumerate(zip(*model["heads"], strict=True)):
            value = model["offsets"][k] + math.fsum(
                x * y for x, y in zip(hidden, head, strict=True)
            )
            if best[k] is None or value > best[k]:
                best[k] = value
    return (
        [
            name
            for name, value, threshold in zip(
                model["experts"], best, model["thresholds"], strict=True
            )
            if value is not None and value >= threshold
        ],
        dict(zip(model["experts"], best, strict=True)),
    )
