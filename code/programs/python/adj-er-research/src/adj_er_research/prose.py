"""Classify token suffix windows at sentence and connective boundaries."""

import re
from functools import lru_cache
from math import exp, sqrt
from zlib import crc32

from .schema import EXPERT

FIELD_NAMES = tuple(EXPERT)

BREAK = re.compile(
    rb"[.;!|\r\n]+(?=\s|$)|\s+(?:and|but|while|alongside|plus|then|as well as|together with)\s+",
    re.IGNORECASE,
)
WORD = re.compile(rb"\S+")
HISTORY = re.compile(
    r"\b(?:prior|previous|historical|family history|old chart|remote|sibling|visitor|aunt|cousin|father|mother|teaching|handout|resolved|past|earlier episode)\b"
)
INTRO = re.compile(
    r"(?:\b(?:notes?|noted|states?|says?|lists?|adds?|reports?|records?|describes?|presents?|mentions?|heard|observed|includes?|indicates?|finds?|documents?|was|is|has|with|shows?|complains of)|[:,>])$"
)
SIGNALS = tuple(
    re.compile(r"\b(?:" + s + r")\b")
    for s in (
        r"chest|substernal|sternum|breastbone|retrosternal",
        r"dyspn\w*|sob|breath\w*|respiratory|winded|air hunger",
        r"confus\w*|disorient\w*|orient\w*|mentation|mental status|ams|muddled",
        r"sweat\w*|diaphor\w*|perspir\w*|clammy",
        r"weak\w*|strength|power|motor|focal|limb|arm|leg|one.sided",
        r"speech|language|articul\w*|slurr\w*|words?|dysarth\w*|word.finding",
        r"glucose|sugar|fingerstick|bgl|fsbs|mg/dl|capillary",
        r"ecg|ekg|electrocardiogram|lead|tracing|ischemi\w*|st changes?",
        r"onset|abrupt\w*|sudden\w*|gradual\w*|instant\w*|began|started|all at once|developed|start time|beginning",
        r"lkw|last|normal through|baseline (?:interaction|at)|[0-9]+:[0-9]+",
    )
)
NEG = re.compile(
    r"\b(?:no|not|deni\w*|without|negative|absent|unchanged|symmetric|equal|normal|dry|oriented|gradual\w*|stable|reassuring|comfortable|easy|nonconcerning|slowly|unknown|unobtainable)\b"
)
UNC = re.compile(
    r"\?|\b(?:unknown|uncertain\w*|unclear|cannot|can.t|possible|question\w*|unconfirmed|unsure|unavailable|unable|tentative\w*|pending|await\w*|estimate\w*|approx\w*|perhaps|maybe|doubt\w*|versus|limited|limits|not (?:confirmed|verified|established|known|clear|available))\b"
)
POS = re.compile(
    r"\b(?:positive|new\w*|visible|present|observed|acute|on arrival|concerning|abnormal|below|low|confirmed|documented|sudden|abrupt|witness\w*)\b"
)
HASH = 256
DIM = HASH + 24


def windows(raw):
    """Enumerate bounded overlapping suffixes with UTF-8 locators."""
    start = 0
    for end, after in [
        *((m.start(), m.end()) for m in BREAK.finditer(raw)),
        (len(raw), len(raw)),
    ]:
        tokens = list(WORD.finditer(raw, start, end))
        if tokens:
            stop = tokens[-1].end()
            history = bool(HISTORY.search(raw[start:stop].decode().casefold()))
            for m in tokens[-15:]:
                begin = m.start()
                prefix = raw[start:begin].decode().strip().casefold()
                yield (
                    begin,
                    stop,
                    raw[begin:stop],
                    (bool(prefix), bool(INTRO.search(prefix)), history),
                )
        start = after


@lru_cache(maxsize=16384)
def vector(raw, context):
    text = raw.decode().casefold()
    tokens = text.split()
    buf = b" " + re.sub(rb"\d+", b"#", raw.lower()) + b" "
    indices = {
        crc32(buf[i : i + n]) % HASH for n in (3, 4, 5) for i in range(len(buf) - n + 1)
    }
    flags = [bool(s.search(text)) for s in SIGNALS]
    flags.extend(
        (
            bool(NEG.search(text)),
            bool(UNC.search(text)),
            bool(POS.search(text)),
            bool(HISTORY.search(text)),
            *context,
            bool(INTRO.search(tokens[0])),
            bool(INTRO.search(" ".join(tokens[:2]))),
            bool(INTRO.search(" ".join(tokens[:3]))),
            bool(NEG.search(tokens[0])),
            bool(UNC.search(tokens[0])),
            bool(POS.search(tokens[0])),
            len(tokens) / 10,
        )
    )
    return tuple((i, 1 / sqrt(max(1, len(indices)))) for i in sorted(indices)) + tuple(
        (HASH + i, 2.0 * v) for i, v in enumerate(flags) if v
    )


def infer(page, vec):
    hidden = page["b1"].copy()
    for i, x in vec:
        for j, v in enumerate(page["w1"][i]):
            hidden[j] += x * v
    logits = page["b2"].copy()
    for i, x in enumerate(hidden):
        if x > 0:
            for j, v in enumerate(page["w2"][i]):
                logits[j] += x * v
    k = max(range(len(logits)), key=logits.__getitem__)
    if not k:
        return 0.0, None
    return 1 / sum(exp(y - logits[k]) for y in logits), page["labels"][k - 1]


def read_prose(pool, text, routes):
    events = []
    require_cue = pool.prose_reader.get("require_cue", False)
    options = []
    for i, j, buf, ctx in windows(text.encode()):
        if require_cue and ctx[-1]:
            continue
        vec = vector(buf, ctx)
        cues = {
            FIELD_NAMES[k - HASH] for k, _ in vec if HASH <= k < HASH + len(FIELD_NAMES)
        }
        options.append((i, j, vec, cues))
    inline = None
    if routes and pool.inline is not None:
        from .inline_overlay import InlineRequest

        inline = InlineRequest(text, pool.inline)
    hits = []

    def read_page(group):
        page = pool.page(group, events)
        if inline is not None:
            inline.score_page(group, page["_inline_reader"])
        weights = page["_span_reader"]
        for i, j, vec, cues in options:
            if require_cue and not any(EXPERT[field] == group for field in cues):
                continue
            p, label = infer(weights, vec)
            if require_cue and label and label.split(":")[0] not in cues:
                continue
            if label and p >= pool.prose_reader["threshold"]:
                hits.append((p, i, j, label))

    for group in routes:
        read_page(group)
    facts = []
    for _, i, j, label in sorted(hits, reverse=True):
        if any(f["span"][0] < j and i < f["span"][1] for f in facts):
            continue
        field, value = label.split(":")
        facts.append({"field": field, "value": value, "span": [i, j]})
    if inline is not None:
        facts = inline.combine(facts)
    return {
        "input": text,
        "routes": routes,
        "facts": sorted(facts, key=lambda f: (f["field"], f["span"])),
        "cache_events": events,
    }
