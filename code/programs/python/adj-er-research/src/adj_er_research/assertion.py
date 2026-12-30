"""Experimental symbolic target rescue for an already routed symptom page.

The NN58 reader remains responsible for routing and all other findings. For
three targets we can also recognize a short current assertion independently
of the reader margin. The rule match is explicit in the returned diagnostics
and never receives a fabricated calibrated probability.
"""

import re

from .contrast import TARGETS

# Keep these structural labels much narrower than an arbitrary colon prefix:
# dropping "family history" could turn historical evidence into a current claim.
_PREFIX = re.compile(
    rb"^(?:(?:at |from )?(?:desk|triage|intake|arrival|handoff|reception|exam|note|patient|pt|staff|ems|rn|current|now|today)(?: note| report| update)?"
    rb"(?:\s*[:>]|\s+\xe2\x86\x92|\s+\xe2\x80\x94)\s+|[-*]\s+)",
    re.I,
)
_SUFFIX = re.compile(
    rb"\s+(?:\[|\()(?:current |new |at |on )?(?:entry|arrival|intake|triage|handoff|desk|note|exam|today|now)(?:\]|\))\s*$",
    re.I,
)
# Multiple independent clauses may inhabit a single segmented line.
_BREAK = re.compile(rb";\s+|\s+\xe2\x80\x94\s+|[.!]\s+")
_CUES = {
    "confusion:present": re.compile(
        r"\b(?:confus(?:ed|ion)|disorient(?:ed|ation)|muddled|ams|altered (?:mental status|mentation)|mental status (?:change|alteration)|(?:change|alteration) in mental status)\b"
    ),
    "dyspnea:uncertain": re.compile(
        r"\b(?:dyspn(?:o?ea|eic)|sob|short(?:ness)? of breath|breath(?:less(?:ness)?|ing)|respiratory|air hunger)\b"
    ),
    "sweating:present": re.compile(
        r"\b(?:sweat(?:s|ing|y)?|perspir(?:ation|ing|es)|diaphor(?:esis|etic))\b"
    ),
}
_BACKGROUND = re.compile(
    r"\b(?:family history|remote|prior|previous|archive\w*|old (?:note|chart|visit)|histor\w*|resolved|past|last (?:year|week|winter)|years? ago|childhood|training|poster|form|screening|sibling|brother|sister|mother|father|aunt|uncle|visitor|another patient|companion (?:is|was|has)|relative (?:is|was|has))\b"
)
_UNKNOWN = re.compile(
    r"\?|\b(?:uncertain\w*|unconfirmed|unverified|unknown|unclear|unsure|unavailable|question\w*|doubt\w*|possibl\w*|perhaps|maybe|may be|could be|unable to|inconclusive|pending|cannot (?:tell|verify|confirm|assess)|not (?:sure|clear|verified|confirmed|known|established|assessed))\b"
)
_DENIAL = re.compile(
    r"\b(?:no|not|never|without|absent|negative|denies|denied|denying|none|free of|ruled out|baseline|normal|unchanged|usual|resolved|dry)\b|n['’]t\b"
)


def proposals(raw, span):
    """Return byte-exact clause alternatives inside one native candidate."""
    start, end = span
    for sep in _BREAK.finditer(raw, start, end):
        yield from _trim(raw, start, sep.start())
        start = sep.end()
    yield from _trim(raw, start, end)


def _trim(raw, start, end):
    while match := _PREFIX.match(raw[start:end]):
        start += match.end()
    if match := _SUFFIX.search(raw[start:end]):
        end = start + match.start()
    if start < end:
        yield (start, end)


def target_claims(raw, span):
    """Reject ambiguity across fields and requests with doubtful attribution."""
    whole = raw[slice(*span)].decode().casefold()
    if _BACKGROUND.search(whole):
        return
    for left, right in proposals(raw, span):
        text = raw[left:right].decode().casefold()
        labels = [key for key, pattern in _CUES.items() if pattern.search(text)]
        if len(labels) != 1:
            continue
        label = labels[0]
        unknown = bool(_UNKNOWN.search(text))
        if label == "dyspnea:uncertain":
            if not unknown or _DENIAL.search(_UNKNOWN.sub("", text)):
                continue
        elif unknown or _DENIAL.search(text):
            continue
        field, value = label.split(":")
        yield {"field": field, "value": value, "span": [left, right]}


def adjust(raw, span, selected):
    """Protect existing non-target decisions, and record the symbolic origin."""
    if (
        selected is not None
        and selected["field"] + ":" + selected["value"] not in TARGETS
    ):
        return [selected]
    matched = []
    for claim in target_claims(raw, span):
        if selected and all(selected[k] == v for k, v in claim.items()):
            matched.append(selected)
        else:
            matched.append({**claim, "method": "symbolic_assertion"})
    return matched
