"""feasibility.py -- how much exact-quote training signal is in one year of VAERS?

    python3 -I feasibility.py RAW_DIR YEAR OUT.json

RAW_DIR holds the files unpacked from VAERS's yearly download (``YEARVAERSDATA.csv``,
``YEARVAERSVAX.csv``, ``YEARVAERSSYMPTOMS.csv``). The files are untrusted input, so this
script only reads them as CSV text: nothing is executed or deserialised.

The question we care about. ADJ106 failed because labelled real narratives were scarce:
the only labels were the authors' Naranjo tables, found in 87 reports. VAERS pairs every
free-text narrative (SYMPTOM_TEXT) with structured fields filled in by the reporter. Those
fields become *exact-quote* labels only when the narrative states the same fact in words we
can find. For each label type we therefore count:

    available   the structured field is filled in
    quotable    the fact appears verbatim in the narrative, exactly once  (a span label)
    ambiguous   it appears more than once (unusable as a single span without more work)

Label types checked:
  * onset date / vaccination date  (written in common US formats)
  * onset interval in words ("2 days after", "the next day", "within 30 minutes")
  * each coded symptom term (MedDRA preferred-term text, case-insensitive whole words)
  * outcomes (died / hospitalised / recovered) as words in the text

It also counts duplicate narratives (boilerplate) and reports per symptom of interest,
which are the candidates for a Brighton-style rulebook (anaphylaxis, myocarditis).
Output: aggregate counts only, no narrative text and no VAERS IDs.
"""

from __future__ import annotations

import csv
import datetime as dt
import hashlib
import json
import re
import statistics
import sys
from collections import Counter
from pathlib import Path

csv.field_size_limit(10_000_000)
ENC = "latin-1"   # VAERS CSVs are not UTF-8; latin-1 never fails, so no row is silently dropped

MONTHS = ["january", "february", "march", "april", "may", "june", "july", "august",
          "september", "october", "november", "december"]


def rows(path: Path):
    with open(path, newline="", encoding=ENC) as fh:
        yield from csv.DictReader(fh)


def parse_date(s: str | None) -> dt.date | None:
    """VAERS dates are MM/DD/YYYY."""
    if not s:
        return None
    try:
        return dt.datetime.strptime(s.strip(), "%m/%d/%Y").date()
    except ValueError:
        return None


def date_patterns(d: dt.date) -> re.Pattern:
    """One regex for the ways a US reporter writes a date: 1/5/2019, 01/05/19, 1-5-2019,
    Jan 5, 2019, January 5th 2019, 5 Jan 2019, 2019-01-05.  Digit boundaries stop
    '11/5/2019' from matching inside '11/15/2019'."""
    m, day, y = d.month, d.day, d.year
    mon = MONTHS[m - 1]
    alts = [
        rf"0?{m}[/\-.]0?{day}[/\-.](?:{y}|{y % 100:02d})",
        rf"{mon[:3]}[a-z]*\.?\s+0?{day}(?:st|nd|rd|th)?,?\s+{y}",
        rf"0?{day}(?:st|nd|rd|th)?\s+{mon[:3]}[a-z]*\.?,?\s+{y}",
        rf"{y}-{m:02d}-{day:02d}",
    ]
    return re.compile(r"(?<!\d)(?:" + "|".join(alts) + r")(?!\d)", re.I)


# Words that state the onset interval in the narrative (the "temporal sequence" fact that
# ADJ106's extractor found in only 4 of 52 benchmark narratives).
INTERVAL_RE = re.compile(
    r"\b(?:\d+|one|two|three|four|five|six|seven|eight|nine|ten|several|few|a)\s+"
    r"(?:minutes?|mins?|hours?|hrs?|days?|weeks?|months?)\s+(?:after|post|following|later|from)\b"
    r"|\b(?:the\s+)?(?:next|following|same)\s+(?:day|morning|evening|night)\b"
    r"|\bwithin\s+(?:\d+|one|two|a\s+few|a)\s+(?:minutes?|mins?|hours?|hrs?|days?)\b"
    r"|\b(?:immediately|shortly|soon)\s+after\b",
    re.I)

OUTCOME_WORDS = {
    "DIED": re.compile(r"\b(?:died|death|deceased|expired|passed away)\b", re.I),
    "HOSPITAL": re.compile(r"\b(?:hospitali[sz]ed|admitted|admission|inpatient)\b", re.I),
    "RECOVD": re.compile(r"\b(?:recovered|resolved|resolution|improved)\b", re.I),
}

FOCUS = {  # symptom term (lower case) -> name; candidates for a Brighton-style rulebook
    "anaphylactic reaction": "anaphylaxis", "anaphylactic shock": "anaphylaxis",
    "myocarditis": "myocarditis", "pericarditis": "pericarditis",
    "guillain-barre syndrome": "guillain_barre", "syncope": "syncope",
}


def count_once(pat: re.Pattern, text: str) -> int:
    return sum(1 for _ in pat.finditer(text))


def main() -> None:
    raw, year, out = Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3])
    data = raw / f"{year}VAERSDATA.csv"
    syms = raw / f"{year}VAERSSYMPTOMS.csv"
    vax = raw / f"{year}VAERSVAX.csv"

    symptoms: dict[str, list[str]] = {}
    for r in rows(syms):
        lst = symptoms.setdefault(r["VAERS_ID"], [])
        for i in range(1, 6):
            t = (r.get(f"SYMPTOM{i}") or "").strip()
            if t:
                lst.append(t)
    vax_types: dict[str, set[str]] = {}
    for r in rows(vax):
        vax_types.setdefault(r["VAERS_ID"], set()).add((r.get("VAX_TYPE") or "").strip())

    c: Counter = Counter()
    lengths: list[int] = []
    text_hashes: Counter = Counter()
    focus: Counter = Counter()
    focus_with_text: Counter = Counter()
    vt_counter: Counter = Counter()
    sym_avail = sym_quotable = sym_ambig = 0
    numdays_agree = numdays_checked = 0

    for r in rows(data):
        c["reports"] += 1
        vid = r["VAERS_ID"]
        text = (r.get("SYMPTOM_TEXT") or "").strip()
        for t in vax_types.get(vid, ()):
            vt_counter[t] += 1
        if (r.get("SPLTTYPE") or "").strip():
            c["manufacturer_reports"] += 1
        if not text:
            c["no_narrative"] += 1
            continue
        c["with_narrative"] += 1
        lengths.append(len(text.split()))
        text_hashes[hashlib.sha256(text.lower().encode("utf-8", "replace")).hexdigest()] += 1

        # dates
        vd, od = parse_date(r.get("VAX_DATE")), parse_date(r.get("ONSET_DATE"))
        for name, d in (("vax_date", vd), ("onset_date", od)):
            if d is None:
                continue
            c[f"{name}_available"] += 1
            n = count_once(date_patterns(d), text)
            if n == 1:
                c[f"{name}_quotable"] += 1
            elif n > 1:
                c[f"{name}_ambiguous"] += 1
        if vd and od:
            c["both_dates"] += 1
            nd = (r.get("NUMDAYS") or "").strip()
            if nd:
                numdays_checked += 1
                try:
                    numdays_agree += int(float(nd)) == (od - vd).days
                except ValueError:
                    pass
        n_int = count_once(INTERVAL_RE, text)
        if n_int:
            c["interval_words_present"] += 1
            if n_int == 1:
                c["interval_words_once"] += 1
        if vd and od and n_int:
            c["dates_and_interval_words"] += 1

        # outcomes: structured flag (Y) vs words in the narrative
        for f, pat in OUTCOME_WORDS.items():
            flag = (r.get(f) or "").strip().upper()
            if flag == "Y":
                c[f"{f}_flag_Y"] += 1
                if pat.search(text):
                    c[f"{f}_flag_Y_word_in_text"] += 1

        # coded symptom terms found verbatim
        low = text.lower()
        for term in symptoms.get(vid, []):
            sym_avail += 1
            pat = re.compile(r"(?<![a-z])" + re.escape(term.lower()) + r"(?![a-z])")
            n = len(pat.findall(low))
            if n == 1:
                sym_quotable += 1
            elif n > 1:
                sym_ambig += 1
            name = FOCUS.get(term.lower())
            if name:
                focus[name] += 1
                if len(text.split()) >= 30:
                    focus_with_text[name] += 1

    nn = c["with_narrative"] or 1
    dup_reports = sum(n for n in text_hashes.values() if n > 1)
    res = {
        "year": year,
        "reports": c["reports"],
        "with_narrative": c["with_narrative"],
        "manufacturer_reports": c["manufacturer_reports"],
        "narrative_words": {
            "median": statistics.median(lengths) if lengths else None,
            "p10": sorted(lengths)[len(lengths) // 10] if lengths else None,
            "p90": sorted(lengths)[9 * len(lengths) // 10] if lengths else None,
            "share_under_20_words": round(sum(x < 20 for x in lengths) / nn, 3),
        },
        "duplicate_narratives": {"unique_texts": len(text_hashes),
                                 "reports_sharing_a_text": dup_reports},
        "vaccine_types_top": vt_counter.most_common(10),
        "dates": {k: c[k] for k in ("vax_date_available", "vax_date_quotable", "vax_date_ambiguous",
                                    "onset_date_available", "onset_date_quotable", "onset_date_ambiguous",
                                    "both_dates")},
        "numdays_matches_dates": f"{numdays_agree}/{numdays_checked}",
        "interval_words": {"present": c["interval_words_present"], "exactly_once": c["interval_words_once"],
                           "with_both_dates": c["dates_and_interval_words"]},
        "outcomes": {f: {"flag_Y": c[f"{f}_flag_Y"], "word_in_text": c[f"{f}_flag_Y_word_in_text"]}
                     for f in OUTCOME_WORDS},
        "symptom_terms": {"coded": sym_avail, "verbatim_once": sym_quotable, "verbatim_multiple": sym_ambig},
        "focus_conditions": {"coded": dict(focus), "with_30plus_word_narrative": dict(focus_with_text)},
    }
    out.write_text(json.dumps(res, indent=1, sort_keys=True))
    print(json.dumps(res, indent=1, sort_keys=True))


if __name__ == "__main__":
    main()
