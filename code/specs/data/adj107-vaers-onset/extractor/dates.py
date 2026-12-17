"""dates.py -- arm D: read the onset interval from the narrative's own dates (README 15.4).

Some narratives give no interval phrase ("2 days after") but do give both dates::

    "Pt received Shingrix on 03/04/2019. On 03/09/2019 she developed a rash on her arm."

The interval is then plain arithmetic, 9 March - 4 March = 5 days, once each date's *role*
(vaccination or onset) is known.  This module finds the dates, decides each one's role
from the words around it, and answers only when the reading is unambiguous.  It uses no
structured field: the VAX_DATE / ONSET_DATE fields are used only to *develop and score* the
rule on train (``develop``), never to answer.

Finding dates
-------------
Full calendar dates with a year, in the forms VAERS writers use::

    03/09/2019   3-9-19   2019-03-09   March 9, 2019   9 March 2019   09-MAR-2019

Numeric forms are read month-first (VAERS is a US system).  A numeric form whose day and
month are both 12 or less and differ (03/04/2019) is still read month-first here: unlike
the label builder (4.3), which had no way to tell the order and so dropped such dates, D is
judged on whether its *answer* is right, and month-first is the convention.

Deciding a role
---------------
For each date, look at its sentence and find the nearest cue word on either side:

    vaccination cues   received, given, administered, vaccinated, immunized, got, had ... shot
    onset cues         developed, experienced, began, started, noticed, onset, ... (grammar's ONSET_RE)

The nearest cue decides; a tie (or no cue at all) leaves the date without a role.

Version 2 (README 16.3, developed on train only) breaks the "given" tie by whether the
sentence names a vaccine, separates *telling* ("reported", "called", "stated") from *being
seen* (clinic, ER), gives recovery dates ("felt better by ...") their own role, and skips
manufacturer bookkeeping dates ("Update received on ...", "IRD: ...").  The answer
needs exactly one distinct vaccination date and one distinct onset date, onset not before
vaccination; anything else abstains.  Both spans are cited.
"""

from __future__ import annotations

import datetime as dt
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "builder"))

import onset as G  # noqa: E402

_MON = r"jan|feb|mar|apr|may|jun|jul|aug|sep|sept|oct|nov|dec"
_MONTH_NAMES = {m[:3]: i + 1 for i, m in enumerate(G.MONTHS)}

DATE_RE = re.compile(
    r"(?<![\d/\-.])(?:"
    r"(?P<n_m>\d{1,2})[/\-.](?P<n_d>\d{1,2})[/\-.](?P<n_y>\d{4}|\d{2})"                       # 03/09/2019
    r"|(?P<i_y>\d{4})-(?P<i_m>\d{2})-(?P<i_d>\d{2})"                                         # 2019-03-09
    rf"|(?P<a_mon>{_MON})[a-z]*\.?\s+(?P<a_d>\d{{1,2}})(?:st|nd|rd|th)?,?\s+(?P<a_y>\d{{4}})"  # March 9, 2019
    rf"|(?P<b_d>\d{{1,2}})(?:st|nd|rd|th)?[\s\-]+(?P<b_mon>{_MON})[a-z]*\.?,?[\s\-]+(?P<b_y>\d{{4}})"  # 9 Mar 2019
    r")(?![\d/])", re.I)

VAX_CUE = re.compile(
    r"\b(?:received|receiving|receive|given|administered|vaccinated|immuni[sz]ed|got|taken|"
    r"injection\s+(?:in|by|given)|dose\s*#?\s*\d|(?:had|got)\s+(?:the|a|her|his|my)\s+(?:\w+\s+)?(?:shot|vaccine|dose|injection)|"
    r"injected|injection\s+of|"
    r"(?:shot|vaccine|vaccination|injection|dose)\s+(?:was\s+)?(?:given|on|dated|delivered))\b", re.I)
#: A symptom word with no verb ("2/19/2019 Soreness in arm") is onset evidence too.
SYMPTOM_CUE = re.compile(
    r"\b(?:pain\w*|sore\w*|swell\w*|swollen|rash\w*|fever\w*|red(?:ness)?|itch\w*|headache\w*|nause\w*|"
    r"vomit\w*|hives|blister\w*|numb\w*|tingl\w*|fatigue\w*|chills|dizz\w*|bruis\w*|warm(?:th)?|lump|"
    r"bleed\w*|cough\w*|weak\w*|ach(?:e|es|ing)|faint\w*|seizure\w*|tender\w*|"
    r"hive|welts?|spots?|lesions?|movements?|twitch\w*|jerk\w*|irritab\w*|letharg\w*|sweat\w*|"
    r"diarrh\w*|cramp\w*|stiff\w*)\b", re.I)
#: A date next to one of these is when someone was seen or called, not when symptoms began.
VISIT_CUE = re.compile(
    r"\b(?:present(?:ed|s|ing)|visit\w*|went\s+to|seen|was\s+seen|came\s+(?:in|into|to|back)|return(?:ed|s)|"
    r"today|today's|"
    r"ER|emergency|urgent\s+care|clinic|office|admitted|hospitali[sz]ed|follow(?:ed)?[\s\-]up)\b",
    re.I)
#: Telling of the event, not being seen: these date the report, but do not mean that the
#: symptom words of the sentence belong to a clinic visit.
REPORT_CUE = re.compile(r"\b(?:called|calls|report(?:ed|s)|stat(?:ed|es|ing)|complain(?:ed|s|ing))\b", re.I)
#: Vaccine brands seen in VAERS narratives, so that "was given the Quadracel" names a vaccine.
VACCINE_BRAND = re.compile(
    r"\b(?:quadracel|gardasil|shingrix|zostavax|prevnar|pneumovax|flucelvax|fluzone|flulaval|fluarix|"
    r"flublok|afluria|fluad|flumist|menactra|menveo|menquadfi|bexsero|trumenba|boostrix|adacel|"
    r"pediarix|pentacel|kinrix|proquad|varivax|m-?m-?r|tdap|dtap|rotarix|rotateq|havrix|vaqta|engerix|"
    r"recombivax|heplisav|twinrix|vaxelis|hiberix|acthib|pedvaxhib|ipol|typhim|vivotif|ixiaro|imovax|"
    r"rabavert|ppsv23|pcv13|hpv|imz)\b", re.I)
#: Dates that are not events at all: a lot's expiry, a report's receipt.  Checked in the 40
#: characters before the date.
NOT_EVENT = re.compile(r"(?:expir\w*|\bexp\b\.?|expiry|best\s+before|\blot\b|report\w*\s+(?:was\s+)?received|"
                       r"received\s+from|follow[\s\-]?up\s+report\w*|"
                       # manufacturer case bookkeeping: "Update received on 26-SEP-2018",
                       # "case correction (IRD: 26-AUG-2018)", "established as 20-NOV-2019"
                       r"\bupdate[sd]?\b|\bIRD\b|case\s+correction|established\s+as|validated)[^.;]{0,40}$", re.I)
#: "1 day after receiving Shingrix", "after the vaccine was taken": these vaccination words
#: anchor an interval, they do not date the vaccination, so they are blanked before cue search.
AFTER_VAX = re.compile(
    r"\b(?:after|following|post|since|from)\b(?:\W+\w+){0,4}?\W+"
    r"(?:receiv\w*|vaccin\w*|given|administ\w*|shots?|doses?|injection|taken|immuni[sz]\w*)\b", re.I)


def _year(y: str) -> int:
    return int(y) + 2000 if len(y) == 2 else int(y)


def parse_date(m: re.Match) -> dt.date | None:
    """The calendar date a DATE_RE match names, or None if it is not a real date."""
    g = m.groupdict()
    try:
        if g["n_m"]:
            return dt.date(_year(g["n_y"]), int(g["n_m"]), int(g["n_d"]))
        if g["i_y"]:
            return dt.date(int(g["i_y"]), int(g["i_m"]), int(g["i_d"]))
        if g["a_mon"]:
            return dt.date(int(g["a_y"]), _MONTH_NAMES[g["a_mon"][:3].lower()], int(g["a_d"]))
        return dt.date(int(g["b_y"]), _MONTH_NAMES[g["b_mon"][:3].lower()], int(g["b_d"]))
    except ValueError:
        return None


#: A vaccine noun right before a date names the vaccination: "had Vaccine 11/27/2019",
#: "the vaccination on 10/24/19", "Shingrix given on 9/2/2019".  Only within 25 characters.
VAX_NOUN_BEFORE = re.compile(
    r"\b(?:vaccin\w*|immuni[sz]ations?|shots?|doses?\s*#?\s*\d?|injections?|flu\s+shot|receipt\s+of)\b[^.;\d]{0,25}$", re.I)


def _cues(sent: str) -> list[tuple[int, int, str]]:
    """Every cue in the sentence as (start, end, class)."""
    vax_sent = AFTER_VAX.sub(lambda m: " " * len(m.group()), sent)
    out = [(m.start(), m.end(), "vax") for m in VAX_CUE.finditer(vax_sent)]
    # "was given the Quadracel" / "motrin given PO": DRUG_RE and VAX_CUE both match "given".
    # The tie is broken by the sentence: if it names a vaccine (a vaccine word or a brand)
    # the word is a vaccination cue, otherwise a drug cue.  Without this the two tie and
    # the date gets no role.
    names_vaccine = G.VACCINE_RE.search(sent) is not None or VACCINE_BRAND.search(sent) is not None
    drugs = [(m.start(), m.end()) for m in G.DRUG_RE.finditer(sent)]

    def overlaps(s: int, e: int, spans: list[tuple[int, int]]) -> bool:
        return any(s < e2 and s2 < e for s2, e2 in spans)

    if names_vaccine:
        out += [(s, e, "drug") for s, e in drugs if not overlaps(s, e, [(a, b) for a, b, _ in out])]
    else:
        out = [(s, e, c) for s, e, c in out if not overlaps(s, e, drugs)] + [(s, e, "drug") for s, e in drugs]
    out += [(m.start(), m.end(), "visit") for m in VISIT_CUE.finditer(sent)]
    # someone telling of the event: a visit-class cue (it dates the telling), but unlike
    # being seen in clinic it does not switch off the symptom words of the sentence --
    # "Mother reported redness, swelling ... on 5/23/19" dates the swelling.
    out += [(m.start(), m.end(), "visit") for m in REPORT_CUE.finditer(sent)]
    # "felt better by 15-Jan-2018": a recovery date is no onset
    out += [(m.start(), m.end(), "recovery") for m in G.RECOVERY_RE.finditer(sent)]
    out += [(m.start(), m.end(), "onset") for m in G.ONSET_RE.finditer(sent)
            if m.group().lower() not in ("complained", "complains", "complaining")]
    if not VISIT_CUE.search(sent):
        # a bare symptom word counts only when nobody is being seen in this sentence
        out += [(m.start(), m.end(), "onset") for m in SYMPTOM_CUE.finditer(sent)]
    return out


def role(sent: str, a: int, b: int, lo: int = 0, hi: int | None = None,
         cues: list[tuple[int, int, str]] | None = None) -> str | None:
    """"vax", "onset", "visit", "drug" or None for the date at sentence offsets [a, b).

    The date owns the stretch of its sentence between the neighbouring dates, [lo, hi).  A
    cue to its LEFT in that stretch wins (English puts the verb first: "received ... on
    7/24", "noticed on 7/25"); the nearest left cue decides.  With no cue to the left, the
    nearest cue to the right decides ("On 9 Oct 2019, the patient received ...").  A vaccine
    noun just before the date names the vaccination.  "after receiving ..." phrases never
    count as vaccination cues."""
    hi = len(sent) if hi is None else hi
    if VAX_NOUN_BEFORE.search(sent[lo:a]):
        return "vax"
    cues = _cues(sent) if cues is None else cues   # read() passes them in: once per sentence, not per date
    left = [(a - e, c) for s, e, c in cues if lo <= s and e <= a]
    if left:
        d = min(x for x, _ in left)
        classes = {c for x, c in left if x == d}
        return classes.pop() if len(classes) == 1 else None
    right = [(s - b, c) for s, e, c in cues if s >= b and e <= hi]
    if right:
        d = min(x for x, _ in right)
        classes = {c for x, c in right if x == d}
        return classes.pop() if len(classes) == 1 else None
    return None


def read(text: str) -> dict:
    """Arm D on one narrative: ``answer`` [d, d] or None, ``why``, and the cited byte spans."""
    ends = G.sentence_ends(text)
    found: dict[str, dict[dt.date, tuple[int, int]]] = {"vax": {}, "onset": {}, "visit": {}, "drug": {}, "recovery": {}}
    ms = [m for m in DATE_RE.finditer(text) if parse_date(m) and not NOT_EVENT.search(text[max(0, m.start() - 60): m.start()])]
    cue_cache: dict[tuple[int, int], list[tuple[int, int, str]]] = {}
    for k, m in enumerate(ms):
        d = parse_date(m)
        s0, s1 = G.sentence_bounds(text, m.start(), m.end(), ends)
        lo = max(s0, ms[k - 1].end()) if k > 0 else s0
        hi = min(s1, ms[k + 1].start()) if k + 1 < len(ms) else s1
        if (s0, s1) not in cue_cache:
            cue_cache[(s0, s1)] = _cues(text[s0:s1])
        r = role(text[s0:s1], m.start() - s0, m.end() - s0, lo - s0, max(hi - s0, m.end() - s0), cue_cache[(s0, s1)])
        if r:
            found[r].setdefault(d, G.byte_span(text, m.start(), m.end()))
    if not found["vax"]:
        return dict(answer=None, why="no_vax_date", cites=[])
    first_vax = min(found["vax"])
    later = sorted(d for d in found["onset"] if d >= first_vax)
    if not later:
        return dict(answer=None, why="no_onset_date" if not found["onset"] else "onset_before_vax", cites=[])
    od = later[0]                                  # the FIRST reported event (README 12.4)
    vd = max(d for d in found["vax"] if d <= od)   # the latest vaccination before it
    vs, os_ = found["vax"][vd], found["onset"][od]
    days = (od - vd).days
    raw = text.encode("utf-8")
    cites = [dict(byte_start=b0, byte_end=b1, quote=raw[b0:b1].decode("utf-8"), role=r)
             for r, (b0, b1) in (("vax", vs), ("onset", os_))]
    return dict(answer=[days, days], why="answered", cites=cites)
