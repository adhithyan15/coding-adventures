"""onset.py -- turn one VAERS report into verified onset-interval evidence (README section 4).

A VAERS report carries two independent records of *when* an adverse event began:

    the narrative      free text typed by the reporter:   "... 2 days after the shot she developed ..."
    the coded fields   VAX_DATE, ONSET_DATE and NUMDAYS = ONSET_DATE - VAX_DATE

When a phrase in the narrative states the same interval the coded fields record, the
phrase becomes a training label: the text says it and the record confirms it, with no
model and no human asserting anything. This module is that check, plus the rule-only
baseline (arm A0) that answers *without* looking at NUMDAYS.

Everything here is a pure function of strings and integers. There is no file, clock,
network or randomness, so the same report always gives the same bytes (README 2.5).

The pipeline for one report, as a picture:

    narrative --PHRASE--> candidate phrases --stated()--> (days, tolerance) each
                                 |
                                 +-- context filter (same sentence; nearest cue decides)
                                 |
    NUMDAYS ----agrees?----------+--> exactly one agreeing phrase that passes the filter
                                         => onset_interval label (UTF-8 byte span)

    A0 (no NUMDAYS):  exactly one candidate that passes the filter => answer its days
                      anything else                                 => abstain
"""

from __future__ import annotations

import datetime as dt
import re
from dataclasses import dataclass

# ---------------------------------------------------------------------------------------
# 1. The interval grammar (README 4.2 step 2).
#
# The first three alternatives are copied unchanged from feasibility/interval_agreement.py
# (whose digest is pinned in README 3.1), so the label counts below can be traced back to
# the feasibility counts. Each match is turned into (days, tolerance):
#
#     phrase                                  days        tolerance
#     "N days after/post/following/..."       N           0
#     "next/following day|morning|..."        1           0
#     "same day|morning|..."                  0           0
#     "within N minutes/hours"                0           0
#     "N minutes ..."                         0           1
#     "N hours ...", N < 24                   0           1
#     "N hours ...", N >= 24                  N div 24    1
#     "N weeks ..."                           7N          3
# ---------------------------------------------------------------------------------------

NUM = {"one": 1, "two": 2, "three": 3, "four": 4, "five": 5, "six": 6, "seven": 7, "eight": 8,
       "nine": 9, "ten": 10, "a": 1}

PHRASE = re.compile(
    r"\b(?P<n>\d+|one|two|three|four|five|six|seven|eight|nine|ten|a)\s+"
    r"(?P<u>minutes?|mins?|hours?|hrs?|days?|weeks?)\s+(?:after|post|following|later|from)\b"
    r"|\b(?:the\s+)?(?P<rel>next|following|same)\s+(?:day|morning|evening|night)\b"
    r"|\bwithin\s+(?:\d+|one|two|a\s+few|a)\s+(?P<wu>minutes?|mins?|hours?|hrs?)\b",
    re.I)


def stated(m: re.Match) -> tuple[int, int] | None:
    """(days, tolerance) a phrase states, or None if it states no day count.

    >>> stated(PHRASE.search("3 days after"))
    (3, 0)
    >>> stated(PHRASE.search("2 weeks later"))
    (14, 3)
    """
    if m.group("rel"):
        return (0 if m.group("rel").lower() == "same" else 1, 0)
    if m.group("wu"):
        return (0, 0)                       # within minutes/hours: same day
    n = m.group("n").lower()
    k = int(n) if n.isdigit() else NUM.get(n)
    if k is None:                           # unreachable with this grammar; kept fail-closed
        return None
    u = m.group("u").lower()
    if u.startswith(("min", "hour", "hr")):
        return (0, 1) if k < 24 or u.startswith("min") else (k // 24, 1)
    if u.startswith("day"):
        return (k, 0)
    if u.startswith("week"):
        return (7 * k, 3)
    return None                             # unreachable: the unit alternatives are exhaustive


def family(m: re.Match) -> str:
    """The phrase family, used to stratify the audit (README 4.4)."""
    if m.group("rel"):
        return "relative_day"
    if m.group("wu"):
        return "within"
    u = m.group("u").lower()
    return "weeks" if u.startswith("week") else "days" if u.startswith("day") else "sub_day"


# ---------------------------------------------------------------------------------------
# 2. The context filter (README 4.2 steps 5 and 6), as implemented.
#
# The spec names onset verbs, a vaccination anchor, recovery words and drug words. The
# rule that combines them is the *nearest cue in the same sentence*:
#
#     cue nearest the phrase      decision
#     onset verb                  keep      ("... the next day she developed a rash")
#     recovery word               drop      ("... the rash resolved the next day")
#     drug administration         drop      ("... took ibuprofen the same day")
#     (no cue) + vaccine word     keep      ("2 days after the vaccine, rash on arm")
#     (no cue), no vaccine word   drop
#
# Distance is in characters between the phrase and the cue. A tie between a positive and
# a negative cue goes to the negative one (the filter's job is to remove doubtful labels).
# "started on X" / "started taking X" is a drug cue, not an onset verb. A drug word
# followed within three words by a vaccine word ("given the vaccine") is not a drug cue.
# ---------------------------------------------------------------------------------------

ONSET_RE = re.compile(
    r"\b(?:develop(?:ed|s|ing)?|experienc(?:ed|es|ing)|began|begun|begins?|"
    r"start(?:ed|s|ing)?(?!\s+(?:on|taking)\b)|onset|present(?:ed|s|ing)|notic(?:ed|es|ing)|"
    r"woke|awoke|awoken)\b", re.I)
RECOVERY_RE = re.compile(r"\b(?:resolv(?:ed|es|ing)|recover(?:ed|s|ing)|improv(?:ed|es|ing)|subsid(?:ed|es|ing))\b", re.I)
_VACCINE = r"(?:vaccin\w*|immuni[sz]\w*|injection|injected|shots?|doses?|received|receiving)"
DRUG_RE = re.compile(
    r"\b(?:took|taking|given|administered|prescribed|started\s+on|started\s+taking)\b"
    rf"(?!(?:\s+\S+){{0,3}}?\s+{_VACCINE}\b)", re.I)
VACCINE_RE = re.compile(rf"\b{_VACCINE}\b", re.I)

# A sentence ends at . ! ? or ; followed by whitespace and then a capital or a digit, or at
# a line break. "0.5 mL" and "Dr. Smith" mostly survive (no space after the dot, or a
# capital that we accept as a split: a short sentence is harmless, a merged one is not).
SENTENCE_END = re.compile(r"[.!?;](?=\s+[A-Z0-9])|\n")


def sentence_bounds(text: str, start: int, end: int) -> tuple[int, int]:
    """The [lo, hi) character bounds of the sentence holding text[start:end]."""
    lo, hi = 0, len(text)
    for b in SENTENCE_END.finditer(text):
        if b.end() <= start:
            lo = b.end()
        elif b.start() >= end:
            hi = b.start()
            break
    return lo, hi


def context_ok(text: str, start: int, end: int) -> bool:
    """README 4.2 steps 5-6: does the sentence around the phrase make it an onset statement?"""
    lo, hi = sentence_bounds(text, start, end)
    sent = text[lo:hi]
    s0, s1 = start - lo, end - lo

    def dist(m: re.Match) -> int:
        if m.end() <= s0:
            return s0 - m.end()
        if m.start() >= s1:
            return m.start() - s1
        return 0                              # overlapping the phrase itself

    best: tuple[int, int] | None = None       # (distance, sign): sign -1 beats +1 on ties
    for rx, sign in ((ONSET_RE, +1), (RECOVERY_RE, -1), (DRUG_RE, -1)):
        for m in rx.finditer(sent):
            cand = (dist(m), sign)
            if best is None or cand < best:
                best = cand
    if best is not None:
        return best[1] > 0
    return VACCINE_RE.search(sent) is not None


# ---------------------------------------------------------------------------------------
# 3. Labels and the A0 baseline.
# ---------------------------------------------------------------------------------------

@dataclass(frozen=True)
class Phrase:
    start: int          # character offsets into the decoded narrative
    end: int
    days: int
    tol: int
    family: str
    context: bool


def phrases(text: str) -> list[Phrase]:
    out = []
    for m in PHRASE.finditer(text):
        st = stated(m)
        if st is None:                          # pragma: no cover - unreachable, see stated()
            continue
        out.append(Phrase(m.start(), m.end(), st[0], st[1], family(m), context_ok(text, m.start(), m.end())))
    return out


def byte_span(text: str, start: int, end: int) -> tuple[int, int]:
    """Character offsets -> half-open UTF-8 byte offsets (README 4.1)."""
    b0 = len(text[:start].encode("utf-8"))
    return b0, b0 + len(text[start:end].encode("utf-8"))


def parse_date(s: str | None) -> dt.date | None:
    """VAERS dates are MM/DD/YYYY; anything else is missing."""
    if not s:
        return None
    try:
        return dt.datetime.strptime(s.strip(), "%m/%d/%Y").date()
    except ValueError:
        return None


def valid_numdays(numdays: str | None, vax: str | None, onset: str | None) -> int | None:
    """README 4.2 step 1: NUMDAYS present, an integer >= 0, equal to ONSET_DATE - VAX_DATE."""
    if not numdays or not numdays.strip():
        return None
    try:
        f = float(numdays)
    except ValueError:
        return None
    if f != int(f) or f < 0:
        return None
    v, o = parse_date(vax), parse_date(onset)
    if v is None or o is None or (o - v).days != int(f):
        return None
    return int(f)


def agrees(p: Phrase, numdays: int) -> bool:
    return abs(p.days - numdays) <= p.tol


@dataclass(frozen=True)
class OnsetLabel:
    byte_start: int
    byte_end: int
    days: int
    tol: int
    family: str


def onset_label(text: str, numdays: int | None) -> tuple[OnsetLabel | None, str]:
    """The README 4.2 label for one report, and the reason when there is none.

    Reasons (counted in the build summary): no_numdays, no_phrase, none_agree,
    several_agree, context_filtered, labelled.
    """
    if numdays is None:
        return None, "no_numdays"
    ps = phrases(text)
    if not ps:
        return None, "no_phrase"
    ag = [p for p in ps if agrees(p, numdays)]
    if not ag:
        return None, "none_agree"
    if len(ag) > 1:                              # step 4: uniqueness is checked before the filter
        return None, "several_agree"
    p = ag[0]
    if not p.context:
        return None, "context_filtered"
    b0, b1 = byte_span(text, p.start, p.end)
    return OnsetLabel(b0, b1, p.days, p.tol, p.family), "labelled"


def a0_answer(text: str) -> tuple[int, int, int, int] | None:
    """Arm A0 (README 6.1): the label rules *without* NUMDAYS.

    Exactly one phrase that passes the context filter -> (days, tol, byte_start, byte_end);
    otherwise None (abstain). It cites its span, like every arm must.
    """
    cand = [p for p in phrases(text) if p.context]
    if len(cand) != 1:
        return None
    p = cand[0]
    b0, b1 = byte_span(text, p.start, p.end)
    return p.days, p.tol, b0, b1


def score(answer_days: int | None, answer_tol: int, numdays: int) -> str:
    """right / wrong / abstain against the coded interval (README 6.2)."""
    if answer_days is None:
        return "abstain"
    return "right" if abs(answer_days - numdays) <= answer_tol else "wrong"


# ---------------------------------------------------------------------------------------
# 4. Date labels (README 4.3, secondary).
# ---------------------------------------------------------------------------------------

MONTHS = ["january", "february", "march", "april", "may", "june", "july", "august",
          "september", "october", "november", "december"]


def date_pattern(d: dt.date) -> re.Pattern:
    """The US date forms of feasibility.date_patterns, with a named group marking the
    purely numeric form (the only one whose day/month order can be ambiguous)."""
    m, day, y = d.month, d.day, d.year
    mon = MONTHS[m - 1]
    alts = [
        rf"(?P<num>0?{m}[/\-.]0?{day}[/\-.](?:{y}|{y % 100:02d}))",
        rf"{mon[:3]}[a-z]*\.?\s+0?{day}(?:st|nd|rd|th)?,?\s+{y}",
        rf"0?{day}(?:st|nd|rd|th)?\s+{mon[:3]}[a-z]*\.?,?\s+{y}",
        rf"{y}-{m:02d}-{day:02d}",
    ]
    return re.compile(r"(?<!\d)(?:" + "|".join(alts) + r")(?!\d)", re.I)


def date_label(text: str, d: dt.date | None) -> tuple[int, int] | None:
    """Byte span of the one unambiguous mention of date d, or None.

    Ambiguous: a numeric form whose day and month are both <= 12 and differ (3/4/2019 could
    be 4 March). Such a mention gives no label."""
    if d is None:
        return None
    ms = list(date_pattern(d).finditer(text))
    if len(ms) != 1:
        return None
    m = ms[0]
    if m.group("num") and d.day <= 12 and d.month != d.day:
        return None
    return byte_span(text, m.start(), m.end())
