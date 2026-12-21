"""cues.py -- polarity, subject, timing and setting of one mention (README 5.1).

A mention from ``lexicon.py`` says only that a word was written. Four questions decide
whether it can meet a seriousness criterion, and each is answered here by a small,
readable rule over the mention's sentence. No model is involved.

============ ========================= ===================================================
attribute    values                    rule (window = the mention's own sentence)
============ ========================= ===================================================
polarity     affirmed                  default
             negated                   a negation trigger in the 8 tokens before
                                       ("not admitted", "no hospitalization", "denies"),
                                       or a post-trigger in the 6 tokens after
                                       ("hospitalization was not required", "... not reported")
             uncertain                 an uncertainty trigger in the 8 tokens before
                                       ("may need admission", "fear of death", "almost died"),
                                       or a simile just before ("felt like dying").  A legal
                                       list of claimed damages ("including but not limited
                                       to") is recorded as cue "claim" but stays affirmed:
                                       an alleged outcome is processed as reported
subject      patient                   default
             other                     a kin or other-person word within 3 tokens before,
                                       with no reporting verb in between ("her mother
                                       died"), or "family history" in the sentence
timing       before_vaccination        a history cue earlier in the sentence ("history",
                                       "pre-existing", "previously", "years ago"), or a 4-digit year in
                                       the sentence earlier than the vaccination year
             unknown                   default (counts as not-before: README 5.2)
setting      er / observation / none   for admission words only: "admitted to the ER",
                                       "admitted for observation"
============ ========================= ===================================================

Triggers stop at a clause boundary word ("but", "however", "although", "which", "who"),
so "no fever but was admitted" stays affirmed. That is the NegEx idea (Chapman et al.,
2001), reduced to the few triggers seriousness needs.
"""

from __future__ import annotations

import re

_TOKEN = re.compile(r"[A-Za-z][A-Za-z'/-]*|\d+")
_SENT_END = re.compile(r"(?<=[.!?;])\s+|\n+")

NEG_PRE = {"no", "not", "never", "denies", "denied", "deny", "without", "didn't", "wasn't", "weren't", "nor", "neither",
           "refused", "declined", "negative", "avoid", "avoided", "n't"}
NEG_PRE_PHRASES = ("did not", "was not", "were not", "has not", "have not", "had not", "is not", "no need", "ruled out",
                   "rule out", "no signs of", "not require")
NEG_POST_PHRASES = ("not required", "not needed", "not necessary", "not indicated", "was unnecessary", "not warranted",
                    "not reported", "were reported as none", "none reported")
UNC_PRE = {"may", "might", "could", "possible", "possibly", "potential", "potentially", "if", "whether", "consider",
           "considering", "fear", "feared", "afraid", "worried", "concern", "concerned", "would", "should",
           "nearly", "almost", "risk", "threat", "suspect", "suspected", "probable", "likely", "unless", "thought"}
UNC_NEAR = {"like", "as if", "as though"}             # a simile right before: "felt like dying"
CLAIM_PHRASES = ("including but not limited to",)   # a legal list of claimed damages (recorded only)
STOP = {"but", "however", "although", "though", "which", "who", "whom", "yet", "except"}
KIN = {"mother", "mom", "mum", "father", "dad", "sister", "brother", "husband", "wife", "spouse", "son", "daughter",
       "grandmother", "grandfather", "grandma", "grandpa", "aunt", "uncle", "cousin", "friend", "sibling", "niece",
       "nephew", "twin", "boyfriend", "girlfriend", "partner", "neighbor", "neighbour", "coworker", "co-worker"}
OTHER_PHRASES = ("another patient", "other patient", "other patients", "family history", "family member", "fhx")
REPORTING = {"states", "stated", "stating", "reports", "reported", "says", "said", "called", "notes", "noted", "that",
             "informed", "explained", "mentioned", "advised"}
HISTORY_PHRASES = ("history", "hx of", "h/o", "pmh", "pre-existing", "preexisting", "previously",
                   "prior history", "years ago", "year ago", "months ago", "last year", "as a child", "in the past",
                   "previous", "prior to vaccination", "prior to the vaccine", "before the vaccine",
                   "before vaccination", "before receiving", "prior to receiving")
_YEAR = re.compile(r"\b(19[5-9]\d|20[0-4]\d)\b")


def sentence_bounds(text: str, a: int, b: int) -> tuple[int, int]:
    """The [start, end) of the sentence holding the mention [a, b)."""
    start, end = 0, len(text)
    for m in _SENT_END.finditer(text):
        if m.end() <= a:
            start = m.end()
        elif m.start() >= b:
            end = m.start()
            break
    return start, end


def _tokens(s: str) -> list[str]:
    return [t.lower() for t in _TOKEN.findall(s)]


def _clip_at_stop(toks: list[str], from_end: bool) -> list[str]:
    """Keep only the tokens on the mention's side of the nearest clause-boundary word."""
    if from_end:                                   # tokens BEFORE the mention: cut at the last STOP
        for i in range(len(toks) - 1, -1, -1):
            if toks[i] in STOP:
                return toks[i + 1:]
        return toks
    for i, t in enumerate(toks):                   # tokens AFTER the mention: cut at the first STOP
        if t in STOP:
            return toks[:i]
    return toks


PSEUDO_NEXT = {"limited", "only", "necessarily", "just"}   # "not limited to", "not only": not a negation


def _pseudo(toks: list[str], i: int) -> bool:
    """NegEx's pseudo-negations: a trigger followed by one of these words negates nothing."""
    return i + 1 < len(toks) and toks[i + 1] in PSEUDO_NEXT


def _has_phrase(toks: list[str], phrases) -> str | None:
    s = " " + " ".join(toks) + " "
    for p in phrases:
        if f" {p} " in s:
            return p
    return None


def attributes(text: str, a: int, b: int, kind: str, vax_year: int | None) -> dict:
    """Polarity, subject, timing and setting of the mention ``text[a:b]``, plus the cue that
    decided each (``cues``), so the derivation tree can say why."""
    s0, s1 = sentence_bounds(text, a, b)
    before = _clip_at_stop(_tokens(text[s0:a]), from_end=True)
    after = _clip_at_stop(_tokens(text[b:s1]), from_end=False)
    sent_toks = _tokens(text[s0:s1])
    cues = {}

    polarity = "affirmed"
    pre6, post4 = before[-8:], after[:6]
    pre6 = ["_" if t in NEG_PRE and _pseudo(pre6, i) else t for i, t in enumerate(pre6)]
    hit = next((t for t in pre6 if t in NEG_PRE), None) or _has_phrase(pre6, NEG_PRE_PHRASES)
    post = _has_phrase(post4, NEG_POST_PHRASES)
    unc = next((t for t in pre6 if t in UNC_PRE), None) or _has_phrase(before[-2:], UNC_NEAR)
    claim = _has_phrase(sent_toks, CLAIM_PHRASES)
    if claim:
        # Recorded, not a gate: a litigation report's list of claimed damages is an
        # allegation, and pharmacovigilance practice processes alleged outcomes as reported.
        cues["claim"] = claim
    if hit or post:
        polarity, cues["polarity"] = "negated", hit or post
    elif unc:
        polarity, cues["polarity"] = "uncertain", unc

    subject = "patient"
    near = before[-3:]
    kin = next((t for t in near if t in KIN), None)
    if kin and not any(t in REPORTING for t in near[near.index(kin) + 1:]):
        subject, cues["subject"] = "other", kin
    else:
        ph = _has_phrase(sent_toks, OTHER_PHRASES)
        if ph:
            subject, cues["subject"] = "other", ph

    timing = "unknown"
    hist = _has_phrase(before, HISTORY_PHRASES) or _has_phrase(after[:3], ("ago",))
    if hist:
        timing, cues["timing"] = "before_vaccination", hist
    elif vax_year is not None:
        yrs = [int(y) for y in _YEAR.findall(text[s0:s1])]
        if yrs and max(yrs) < vax_year:
            timing, cues["timing"] = "before_vaccination", f"year {max(yrs)} < {vax_year}"

    setting = "none"
    if kind == "hospitalised":
        nxt = " ".join(after[:6])
        mtxt = text[a:b].lower()
        if re.search(r"\b(er|ed|emergency)\b", nxt) or re.search(r"\b(er|ed|emergency)\b", mtxt):
            if not re.search(r"\b(hospital|ward|floor|icu|picu|nicu|unit|inpatient)\b", nxt):
                setting, cues["setting"] = "er", "admitted to the ER/ED"
        if "observation" in nxt or "observation" in mtxt:
            setting, cues["setting"] = "observation", "admitted for observation"
    return {"polarity": polarity, "subject": subject, "timing": timing, "setting": setting, "cues": cues}
