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

    narrative --PHRASE--> candidate phrases --stated()--> [lo, hi] days each
                                 |
                                 +-- context filter (same sentence; nearest cue decides)
                                 |
    NUMDAYS ----agrees?----------+--> exactly one agreeing phrase that passes the filter
                                         => onset_interval label (UTF-8 byte span)

    A0 (no NUMDAYS):  exactly one candidate that passes the filter => answer its [lo, hi]
                      anything else                                 => abstain
"""

from __future__ import annotations

import datetime as dt
import re
from dataclasses import dataclass

# ---------------------------------------------------------------------------------------
# 1. The interval grammar (README 4.2 step 2), revision G2 (README 4.6).
#
# The three alternatives start from those of feasibility/interval_agreement.py (whose
# digest is pinned in README 3.1). Each match states an *interval of days* [lo, hi]: the
# onset happened lo to hi calendar days after vaccination. A phrase agrees with NUMDAYS
# when lo <= NUMDAYS <= hi.
#
#     phrase                                      [lo, hi]
#     "N days after/post/following/later/from"    [N, N]
#     "A to B days after" (also "A-B", "A or B")  [A, B]
#     "less than / under N days after"            [0, N]
#     "next/following day|morning|..."            [1, 1]
#     "same day|morning|..."                      [0, 0]
#     "within N minutes"                          [0, 0]
#     "within N hours", "within a few hours"      [0, 1]     (can cross midnight)
#     "N minutes ..."                             [0, 1]
#     "N hours ...", N < 24                       [0, 1]
#     "N hours ...", N >= 24                      [N div 24 - 1, N div 24 + 1], lo >= 0
#     "less than N hours ..."                     [0, ceil(N / 24)]
#     "N weeks ..."                               [7N - 3, 7N + 3]
#     "less than N weeks ..."                     [0, 7N]
#
# Changes from the feasibility grammar, each found by an audit, never by tuning on dev:
#   * a number right after "<digit>." is a decimal fraction ("3.5 hours from" is not
#     "5 hours from"): round-1 label audit (README 4.5);
#   * "less than/under", ranges, and "within N hours" crossing midnight: the A0 error
#     diagnostic (README 4.6), where 21 of 50 sampled A0 "wrongs" were these mis-readings.
# (lo, hi) is the same information as the spec's (days, tolerance), written as two ends
# because a bound ("less than a week") is not symmetric.
# ---------------------------------------------------------------------------------------

NUM = {"one": 1, "two": 2, "three": 3, "four": 4, "five": 5, "six": 6, "seven": 7, "eight": 8,
       "nine": 9, "ten": 10, "a": 1}
_N = r"\d+|one|two|three|four|five|six|seven|eight|nine|ten|a"

PHRASE = re.compile(
    rf"(?:\b(?P<lt>less\s+than|under)\s+)?"
    rf"(?<!\d\.)\b(?:(?P<a>\d+|one|two|three|four|five|six|seven|eight|nine|ten)\s*(?:-|to|or)\s*)?"
    rf"(?P<n>{_N})\s+"
    r"(?P<u>minutes?|mins?|hours?|hrs?|days?|weeks?)\s+(?:after|post|following|later|from)\b"
    r"|\b(?:the\s+)?(?P<rel>next|following|same)\s+(?:day|morning|evening|night)\b"
    r"|\bwithin\s+(?:\d+|one|two|a\s+few|a)\s+(?P<wu>minutes?|mins?|hours?|hrs?)\b",
    re.I)


#: A digit run longer than this is read as BIG, not converted: int() of a 4,300-digit string
#: raises (CPython's conversion limit) and a long run costs quadratic time. No onset interval
#: has ten digits, so BIG only has to be larger than any real one (security review round 2).
MAX_DIGITS = 9
BIG = 10**MAX_DIGITS


def _num(s: str) -> int:
    s = s.lower()
    if s.isdigit():
        return int(s) if len(s) <= MAX_DIGITS else BIG
    return NUM[s]


def _unit_interval(k: int, u: str) -> tuple[int, int]:
    """[lo, hi] days for "k <unit> after"."""
    if u.startswith("min"):
        return (0, 1)
    if u.startswith(("hour", "hr")):
        return (0, 1) if k < 24 else (max(0, k // 24 - 1), k // 24 + 1)
    if u.startswith("day"):
        return (k, k)
    return (max(0, 7 * k - 3), 7 * k + 3)    # weeks


def stated(m: re.Match) -> tuple[int, int]:
    """[lo, hi]: the interval of days a phrase states.

    >>> stated(PHRASE.search("3 days after"))
    (3, 3)
    >>> stated(PHRASE.search("less than a week after"))
    (0, 7)
    >>> stated(PHRASE.search("2 to 3 days post"))
    (2, 3)
    """
    if m.group("rel"):
        return (0, 0) if m.group("rel").lower() == "same" else (1, 1)
    if m.group("wu"):
        return (0, 0) if m.group("wu").lower().startswith("min") else (0, 1)
    k = _num(m.group("n"))
    u = m.group("u").lower()
    if m.group("lt"):
        if u.startswith("min"):
            return (0, 1)
        if u.startswith(("hour", "hr")):
            return (0, -(-k // 24))
        return (0, k) if u.startswith("day") else (0, 7 * k)
    hi_lo, hi_hi = _unit_interval(k, u)
    if m.group("a"):
        lo_lo, _ = _unit_interval(_num(m.group("a")), u)
        return (min(lo_lo, hi_lo), hi_hi)
    return (hi_lo, hi_hi)


def overlap(x: tuple[int, int], y: tuple[int, int]) -> bool:
    return x[0] <= y[1] and y[0] <= x[1]


def family(m: re.Match) -> str:
    """The phrase family, used to stratify the audit (README 4.4). Unchanged in v2."""
    if m.group("rel"):
        return "relative_day"
    if m.group("wu"):
        return "within"
    u = m.group("u").lower()
    return "weeks" if u.startswith("week") else "days" if u.startswith("day") else "sub_day"


# ---------------------------------------------------------------------------------------
# 2. The context filter (README 4.2 steps 5 and 6), revision v2 (README 4.5).
#
# v1 (commit ba29453) used one rule for every phrase: the cue nearest the phrase in the
# same sentence decides (onset verb keeps; recovery or drug word drops), and with no cue a
# vaccine word anywhere in the sentence keeps. The round-1 audit (200 labels) found 16
# wrong and 9 partial labels, which failed the gate. The wrong ones fell into five
# categories, and v2 adds one rule for each, in this order:
#
#   category (round-1 count)                      v2 rule
#   decimal mis-parse (2)                         grammar: no phrase right after "<digit>."  (R0)
#   a second, disagreeing interval in the         drop if another phrase in the same sentence
#     sentence, i.e. timed from another event (1) states a different interval             (R1)
#   timed from another event, "N minutes after    "N unit after/post/following/from" must be
#     passing out", "N hours from onset" (2+1)    followed within 4 words by a vaccine word (R2)
#   duration / persistence / recovery: "lasted",  more negative cues: lasted, lasting, persist*,
#     "persisting", "went away", "better",        until, continu*, went away, gone, better;
#     "for 15 minutes after" (5)                  and "for" right before the phrase drops it (R3)
#   same-day co-administration, advice, other     relative-day ("next/same day") and "N unit
#     events on that day: "also received",        later" phrases need an onset verb as the
#     "was vaccinated with", "left the room" (7)  nearest cue; a vaccine word alone no longer
#                                                 keeps them; "also received", "vaccinated
#                                                 with" are drug cues                        (R4)
#
# The onset-verb list gains the forms that clean round-1 labels used and v1 lacked
# (appeared, broke out, became, occurred/occurring, felt, complained). Nothing here was
# tuned on round 2: round 2 is a fresh sample that measures v2.
#
# The nearest-cue rule itself is unchanged:
#
#     cue nearest the phrase      decision
#     onset verb                  keep
#     recovery/duration word      drop
#     drug / co-administration    drop
#     (no cue)                    keep only for "after"-type phrases (anchored by R2) and
#                                 "within" phrases with a vaccine word in the sentence
#
# Distance is in characters between the phrase and the cue; a tie goes to the negative cue.
# ---------------------------------------------------------------------------------------

ONSET_RE = re.compile(
    r"\b(?:develop(?:ed|s|ing)?|experienc(?:ed|es|ing)|began|begun|begins?|"
    r"start(?:ed|s|ing)?(?!\s+(?:on|taking)\b)|onset|present(?:ed|s|ing)|notic(?:ed|es|ing)|"
    r"woke|awoke|awoken|appear(?:ed|s|ing)|broke\s+out|became|occur(?:red|s|ring)|felt|complain(?:ed|s|ing))\b", re.I)
RECOVERY_RE = re.compile(
    r"\b(?:resolv(?:ed|es|ing)|recover(?:ed|s|ing)|improv(?:ed|es|ing)|subsid(?:ed|es|ing)|"
    r"last(?:ed|ing)|persist(?:ed|s|ing|ent)?|until|continu(?:ed|es|ing)|went\s+away|gone|better)\b", re.I)
_VACCINE = r"(?:vaccin\w*|immuni[sz]\w*|injection|injected|shots?|doses?|received|receiving|administration|jab)"
DRUG_RE = re.compile(
    r"\b(?:also\s+received|also\s+given|(?:was|were)\s+vaccinated\s+with|"
    r"took|taking|given|administered|prescribed|started\s+on|started\s+taking)\b"
    rf"(?!(?:\s+\S+){{0,3}}?\s+{_VACCINE}\b)", re.I)
VACCINE_RE = re.compile(rf"\b{_VACCINE}\b", re.I)
# R2: the words right after an "after/post/following/from" phrase must name the vaccination
# Bounded on purpose: the prefix allows at most 20 spaces/dashes and the search only ever
# sees ANCHOR_WINDOW characters (security review: an unbounded "[\s-]*" before "\S*?"
# backtracks quadratically on a long run of dashes).
ANCHOR_AFTER_RE = re.compile(rf"^[\s\-]{{0,20}}(?:\S+\s+){{0,3}}?\S*?{_VACCINE}\b", re.I)
ANCHOR_WINDOW = 200
DURATION_BEFORE_RE = re.compile(r"\bfor\s+(?:about\s+|approximately\s+|approx\.?\s+|around\s+)?$", re.I)

# A sentence ends at . ! ? or ; followed by whitespace and then a capital or a digit, or at
# a line break. "0.5 mL" and "Dr. Smith" mostly survive (no space after the dot, or a
# capital that we accept as a split: a short sentence is harmless, a merged one is not).
SENTENCE_END = re.compile(r"[.!?;](?=\s+[A-Z0-9])|\n")


def sentence_ends(text: str) -> list[tuple[int, int]]:
    """Every sentence break as (start, end), computed once per text."""
    return [(b.start(), b.end()) for b in SENTENCE_END.finditer(text)]


def sentence_bounds(text: str, start: int, end: int, ends: list[tuple[int, int]] | None = None) -> tuple[int, int]:
    """The [lo, hi) character bounds of the sentence holding text[start:end]."""
    lo, hi = 0, len(text)
    for bs, be in (sentence_ends(text) if ends is None else ends):
        if be <= start:
            lo = be
        elif bs >= end:
            hi = bs
            break
    return lo, hi


def kind(m: re.Match) -> str:
    """after (anchored connective), later, relative (next/same day) or within."""
    if m.group("rel"):
        return "relative"
    if m.group("wu"):
        return "within"
    return "later" if m.group(0).lower().rstrip().endswith("later") else "after"


def context_ok(text: str, m: re.Match, ends: list[tuple[int, int]] | None = None) -> bool:
    """README 4.2 steps 5-6 (v2, README 4.5): is this phrase an onset statement?"""
    start, end = m.start(), m.end()
    lo, hi = sentence_bounds(text, start, end, ends)
    sent = text[lo:hi]
    s0, s1 = start - lo, end - lo
    k = kind(m)
    me = stated(m)

    # R1: another phrase in the sentence that states a different interval
    for o in PHRASE.finditer(sent):
        if (o.start() + lo, o.end() + lo) == (start, end):
            continue
        if not overlap(stated(o), me):
            return False
    # R3: a duration ("for 15 minutes after ...")
    if DURATION_BEFORE_RE.search(sent[:s0]):
        return False
    # R2: "after/post/following/from" must be followed by the vaccination
    if k == "after" and not ANCHOR_AFTER_RE.search(sent[s1:s1 + ANCHOR_WINDOW]):
        return False

    def dist(c: re.Match) -> int:
        if c.end() <= s0:
            return s0 - c.end()
        if c.start() >= s1:
            return c.start() - s1
        return 0                              # overlapping the phrase itself

    best: tuple[int, int] | None = None       # (distance, sign): sign -1 beats +1 on ties
    for rx, sign in ((ONSET_RE, +1), (RECOVERY_RE, -1), (DRUG_RE, -1)):
        for c in rx.finditer(sent):
            cand = (dist(c), sign)
            if best is None or cand < best:
                best = cand
    if best is not None:
        return best[1] > 0
    # R4: with no cue, only an anchored "after" phrase or a "within" phrase near a vaccine word
    if k == "after":
        return True
    if k == "within":
        return VACCINE_RE.search(sent) is not None
    return False


# ---------------------------------------------------------------------------------------
# 3. Labels and the A0 baseline.
# ---------------------------------------------------------------------------------------

@dataclass(frozen=True)
class Phrase:
    start: int          # character offsets into the decoded narrative
    end: int
    lo: int             # the stated interval of days, [lo, hi]
    hi: int
    family: str
    context: bool


# More phrases than this in one narrative is not a narrative a reader can resolve (the 2019
# maximum is 13); the row gets no label and A0 abstains. The cap also bounds the work per
# row, which is otherwise (phrases x sentence length) (security review).
MAX_PHRASES = 50


def phrases(text: str) -> list[Phrase] | None:
    """Every grammar phrase with its interval, family and context verdict; None if there are
    more than MAX_PHRASES."""
    ms = []
    for m in PHRASE.finditer(text):
        ms.append(m)
        if len(ms) > MAX_PHRASES:
            return None
    ends = sentence_ends(text) if ms else []
    out = []
    for m in ms:
        lo, hi = stated(m)
        out.append(Phrase(m.start(), m.end(), lo, hi, family(m), context_ok(text, m, ends)))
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
    return p.lo <= numdays <= p.hi


@dataclass(frozen=True)
class OnsetLabel:
    byte_start: int
    byte_end: int
    lo: int
    hi: int
    family: str


def onset_label(text: str, numdays: int | None, ps: list[Phrase] | None = None) -> tuple[OnsetLabel | None, str]:
    """The README 4.2 label for one report, and the reason when there is none.

    Reasons (counted in the build summary): no_numdays, too_many_phrases, no_phrase,
    none_agree, several_agree, context_filtered, labelled. ps: phrases(text), if the caller
    already has them.
    """
    if numdays is None:
        return None, "no_numdays"
    if ps is None:
        ps = phrases(text)
    if ps is None:
        return None, "too_many_phrases"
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
    return OnsetLabel(b0, b1, p.lo, p.hi, p.family), "labelled"


def a0_answer(text: str, ps: list[Phrase] | None = None) -> tuple[int, int, int, int] | None:
    """Arm A0 (README 6.1): the label rules *without* NUMDAYS.

    Exactly one phrase that passes the context filter -> (lo, hi, byte_start, byte_end);
    otherwise None (abstain). It cites its span, like every arm must.
    """
    if ps is None:
        ps = phrases(text)
    if ps is None:
        return None
    cand = [p for p in ps if p.context]
    if len(cand) != 1:
        return None
    p = cand[0]
    b0, b1 = byte_span(text, p.start, p.end)
    return p.lo, p.hi, b0, b1


def score(answer: tuple[int, int] | None, numdays: int) -> str:
    """right / wrong / abstain: does the answered interval [lo, hi] hold NUMDAYS? (README 6.2)"""
    if answer is None:
        return "abstain"
    return "right" if answer[0] <= numdays <= answer[1] else "wrong"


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
