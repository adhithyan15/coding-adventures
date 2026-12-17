"""interval_agreement.py -- do the narrative's onset-interval phrases agree with the coded dates?

    python3 -I interval_agreement.py RAW_DIR YEAR

A phrase like "2 days after" or "the next day" is only a usable training label if it
really states the vaccination-to-onset interval. VAERS codes that interval separately
(NUMDAYS = ONSET_DATE - VAX_DATE), so each phrase can be checked mechanically:

    phrase -> stated days      "3 days after" -> 3, "next day" -> 1, "same day" -> 0,
                               "within 30 minutes" / "N hours after" -> 0 (same day, <24 h),
                               "N weeks after" -> 7N (+/- 3 days)
    agrees                     stated days == NUMDAYS (weeks: within 3 days)

A report whose only interval phrase agrees with the coded interval yields a *verified*
span label: the text says it and the structured record confirms it, with no model and no
human involved. Aggregate counts only.
"""

from __future__ import annotations

import csv
import re
import sys
from collections import Counter
from pathlib import Path

csv.field_size_limit(10_000_000)
NUM = {"one": 1, "two": 2, "three": 3, "four": 4, "five": 5, "six": 6, "seven": 7, "eight": 8,
       "nine": 9, "ten": 10, "a": 1}
PHRASE = re.compile(
    r"\b(?P<n>\d+|one|two|three|four|five|six|seven|eight|nine|ten|a)\s+"
    r"(?P<u>minutes?|mins?|hours?|hrs?|days?|weeks?)\s+(?:after|post|following|later|from)\b"
    r"|\b(?:the\s+)?(?P<rel>next|following|same)\s+(?:day|morning|evening|night)\b"
    r"|\bwithin\s+(?:\d+|one|two|a\s+few|a)\s+(?P<wu>minutes?|mins?|hours?|hrs?)\b",
    re.I)


def stated(m: re.Match) -> tuple[int, int] | None:
    """(days, tolerance) a phrase states, or None if it states no day count."""
    if m.group("rel"):
        return (0 if m.group("rel").lower() == "same" else 1, 0)
    if m.group("wu"):
        return (0, 0)                       # within minutes/hours: same day
    n = m.group("n").lower()
    k = int(n) if n.isdigit() else NUM.get(n)
    if k is None:
        return None
    u = m.group("u").lower()
    if u.startswith(("min", "hour", "hr")):
        return (0, 1) if k < 24 or u.startswith("min") else (k // 24, 1)
    if u.startswith("day"):
        return (k, 0)
    if u.startswith("week"):
        return (7 * k, 3)
    return None


def main() -> None:
    raw, year = Path(sys.argv[1]), sys.argv[2]
    c: Counter = Counter()
    with open(raw / f"{year}VAERSDATA.csv", newline="", encoding="latin-1") as fh:
        for r in csv.DictReader(fh):
            text = (r.get("SYMPTOM_TEXT") or "")
            nd = (r.get("NUMDAYS") or "").strip()
            if not text or not nd:
                continue
            try:
                days = int(float(nd))
            except ValueError:
                continue
            ms = list(PHRASE.finditer(text))
            if not ms:
                continue
            c["with_phrase_and_numdays"] += 1
            s = [stated(m) for m in ms]
            agree = [x is not None and abs(x[0] - days) <= x[1] for x in s]
            if any(agree):
                c["some_phrase_agrees"] += 1
            if len(ms) == 1:
                c["single_phrase"] += 1
                if agree[0]:
                    c["single_phrase_agrees"] += 1     # a verified, unambiguous span label
            if sum(agree) == 1:
                c["exactly_one_agreeing_phrase"] += 1
    for k in sorted(c):
        print(f"{k}: {c[k]}")
    if c["single_phrase"]:
        print(f"single-phrase agreement rate: {c['single_phrase_agrees'] / c['single_phrase']:.3f}")


if __name__ == "__main__":
    main()
