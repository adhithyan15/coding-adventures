"""concepts.py -- classifier B of the phrase-bank miner: token windows, not regular expressions.

Classifier A (``cues.py``) reads a sentence with a table of regular expressions and returns
labelled character spans.  This module answers the same question -- *which rulebook predicates
does this sentence state, and is each one asserted or denied?* -- by a different route, so that
the two can disagree:

* the sentence is cut into word tokens (hyphens split words: ``ST-segment`` is ``st``, ``segment``);
* each concept is a set of token *sequences* (``("shortness", "of", "breath")``), looked up
  token by token, not a regular expression over characters;
* negation is NegEx-style: a trigger token opens a window of at most ``WINDOW`` tokens that a
  closing token (punctuation, ``but``, a clause word) shuts early;
* the context rules (exertion must follow a preposition, radiation must reach an arm, a heart
  rate must be a number of at least 100, ...) are written again here from the rulebook glosses,
  not imported from ``cues.py``.

``predicates(sentence)`` returns a set of ``(predicate, polarity)``; spans are not B's business.
``unmapped`` facts are ignored (B has no notion of "every other clinical statement").  ``mine.py``
keeps a sentence only if A's predicate set equals B's.  Both classifiers were written by the same
author for this task, so they can share a blind spot; the point of B is to catch the regexes'
*mechanical* failures (a window that ran past a clause, an optional word that swallowed a cue).
"""

from __future__ import annotations

import re

WINDOW = 14

_TOKEN = re.compile(r"\d{2,3}/\d{2,3}|[A-Za-z]+|\d+(?:\.\d+)?|[.,;:()]")
CLOSE = {".", ";", ":", "(", ")", "but", "however", "although", "though", "except", "besides", "which", "who", "that", "whose",
         "while", "whereas", "because", "since", "as", "after", "before", "until", "when", "where", "despite", "then", "so",
         "was", "were", "is", "are", "had", "has", "have", "did", "does", "on", "in", "at", "during", "upon", "following", "over",
         "than", "other"}
SKIP_AFTER_TRIGGER = {"have", "has", "had", "any", "a", "an", "report", "experience", "complain", "endorse", "prior", "known"}
REOPEN = {"on", "in", "at", "during", "upon", "over"}  # a preposition keeps the window open for an item tail
CLAUSE_AFTER_AND = {"he", "she", "the", "his", "her", "they", "there", "it", "this", "these", "those", "was", "were", "had",
                    "has", "is", "are", "did", "reported",
                    "described", "presented", "developed", "complained", "noted", "endorsed", "admitted"}
SINGLE_TRIGGERS = {"no", "denied", "denies", "denying", "without"}
PAIR_TRIGGERS = {("negative", "for"), ("absence", "of"), ("lack", "of"), ("did", "not"), ("does", "not"), ("never", "had"),
                 ("has", "not"),
                 ("had", "not")}

SIMPLE: dict[str, list[tuple[str, ...]]] = {
    "pmh(hypertension)": [("hypertension",), ("htn",), ("high", "blood", "pressure")],
    "pmh(diabetes)": [("diabetes",), ("diabetic",), ("dm",), ("t2dm",), ("t1dm",), ("iddm",), ("niddm",)],
    "associated_symptom(diaphoresis)": [("diaphoresis",), ("diaphoretic",), ("sweating",), ("sweats",), ("sweaty",),
                                        ("sweat",), ("clammy",), ("clamminess",)],
    "associated_symptom(nausea_vomiting)": [("nausea",), ("nauseous",), ("nauseated",), ("vomiting",), ("vomited",),
                                            ("emesis",), ("retching",)],
    "associated_symptom(dyspnea)": [("dyspnea",), ("dyspnoea",), ("shortness", "of", "breath"), ("short", "of", "breath"),
                                    ("breathlessness",), ("breathless",), ("sob",), ("difficulty", "breathing")],
    "symptom_quality(sharp)": [("sharp",), ("stabbing",), ("knife", "like"), ("lancinating",)],
    "ecg(new_st_elevation)": [("st", "elevation"), ("st", "elevations"), ("st", "segment", "elevation"),
                              ("st", "segment", "elevations")],
    "ecg(new_st_depression)": [("st", "depression"), ("st", "depressions"), ("st", "segment", "depression"),
                               ("st", "segment", "depressions")],
    "ecg(new_t_wave_inversion)": [("t", "wave", "inversion"), ("t", "wave", "inversions"), ("t", "waves", "inversion"),
                                  ("t", "waves", "inversions"), ("inverted", "t", "waves"), ("inverted", "t", "wave"),
                                  ("t", "wave", "inverted")],
    "ecg(new_q_waves)": [("q", "wave"), ("q", "waves"), ("qwave",), ("qwaves",)],
    "vital_signs(hypotension_with_chest_pain)": [("hypotension",), ("hypotensive",)],
}
PRESSURE_WORDS = {"pressure", "tightness", "squeezing", "heaviness", "crushing", "constricting", "constrictive", "oppressive",
                  "compressive", "pressing"}
PAIN_WORDS = {"pain", "discomfort", "sensation", "feeling", "chest"}
NOT_PRESSURE_BEFORE = {"blood", "venous", "pulse", "airway", "end", "expiratory", "positive", "intracranial", "arterial",
                       "jugular", "partial"}
ECG_NOUNS = {"ecg", "ekg", "electrocardiogram", "electrocardiography", "ecgs", "ekgs", "electrocardiograms"}
TROP = {"troponin", "troponins", "ctni", "ctnt", "ctn", "hstni", "hstnt"}
TROP_RISE = {"rose", "risen", "rising", "uptrended", "uptrending", "uptrend", "peaked", "rise"}
TROP_UP = {"elevated", "raised", "high", "positive", "increased"}
TROP_NORMAL = {"negative", "normal", "undetectable", "unremarkable"}
SERIAL = {"serial", "repeat", "repeated", "two", "both", "subsequent", "consecutive"}
EXERT = {"exertion", "exercise", "exercising", "effort", "running", "jogging"}
PREP = {"on", "with", "during", "upon", "after", "while", "by"}
CHANGE = {"worse", "worsened", "worsens", "worsening", "exacerbated", "aggravated", "increased", "increases", "intensified",
          "intensifies", "relieved", "improved", "improves", "better", "eased", "alleviated"}
POSTURE = {"lying", "supine", "leaning", "sitting", "movement", "moving", "position", "positional", "twisting", "bending"}
BREATH = {"inspiration", "breathing", "breath", "breaths", "inhalation", "respiration"}
ARM_SIDE = ("symptom_quality(radiates_left_arm)", "symptom_quality(radiates_both_arms)")


def tokens(s: str) -> list[str]:
    return [m.group(0) if m.group(0) in ("STE", "STEs") else m.group(0).lower() for m in _TOKEN.finditer(s)]


def _seq_at(toks: list[str], i: int, seq: tuple[str, ...]) -> bool:
    return tuple(toks[i:i + len(seq)]) == seq


def _neg_mask(toks: list[str]) -> list[bool]:
    """True for every token inside a negation window."""
    mask = [False] * len(toks)
    i = 0
    while i < len(toks):
        t = toks[i]
        start = None
        if t in SINGLE_TRIGGERS:
            start = i + 1
        elif i + 1 < len(toks) and (t, toks[i + 1]) in PAIR_TRIGGERS:
            start = i + 2
        if start is None:
            i += 1
            continue
        while start < len(toks) and toks[start] in SKIP_AFTER_TRIGGER:
            start += 1
        j = start
        while j < len(toks) and j - start < WINDOW:
            tj = toks[j]
            if tj in CLOSE and not (tj in REOPEN and j > start):
                break
            if tj in REOPEN and j > start:
                # an item tail ("chest pain on exertion", "ST elevation in leads") stays inside
                j += 1
                continue
            if tj in ("and", "or") and j + 1 < len(toks) and toks[j + 1] in CLAUSE_AFTER_AND:
                break
            mask[j] = True
            j += 1
        i = j
    return mask


def negated_char_ranges(s: str) -> list[tuple[int, int]]:
    """Character ranges of the tokens B reads as negated.

    ``mine.py`` uses this to cross-check A's *unmapped* denials ("denied fever"): B has no
    concept for fever, but it can still say whether the word sits inside a negation window.
    """
    ms = list(_TOKEN.finditer(s))
    mask = _neg_mask(tokens(s))
    return [(m.start(), m.end()) for m, neg in zip(ms, mask, strict=True) if neg]


def predicates(s: str) -> set[tuple[str, str]]:
    """Classifier B: the set of (predicate, polarity) a sentence states (unmapped facts ignored)."""
    toks = tokens(s)
    neg = _neg_mask(toks)
    out: set[tuple[str, str]] = set()
    n = len(toks)

    def add(pred: str, i: int, *, flip_to_present: bool = False) -> None:
        if neg[i] and not flip_to_present:
            out.add((pred, "negated"))
        else:
            out.add((pred, "present"))

    low = " ".join(toks)
    for pred, seqs in SIMPLE.items():
        for i in range(n):
            if any(_seq_at(toks, i, q) for q in seqs):
                if pred == "associated_symptom(diaphoresis)" and i > 0 and toks[i - 1] == "night":
                    continue
                if pred == "vital_signs(hypotension_with_chest_pain)" and i > 0 and toks[i - 1] in ("orthostatic",):
                    continue
                if pred == "pmh(diabetes)" and i > 0 and toks[i - 1] == "non":
                    out.add((pred, "negated"))
                    continue
                add(pred, i)
    for i, t in enumerate(toks):
        if t in ("STE", "STEs"):
            add("ecg(new_st_elevation)", i)
    # tachycardia (an arrhythmia name is not a heart rate)
    for i, t in enumerate(toks):
        if t in ("tachycardia", "tachycardic") and not (i > 0 and toks[i - 1] in ("ventricular", "atrial", "junctional",
                                                                              "reentrant", "nodal", "supraventricular")):
            add("vital_signs(tachycardia)", i)
    # numbers: heart rate >= 100, systolic < 90
    for i, t in enumerate(toks):
        if t in ("rate", "pulse", "hr") and (t != "rate" or (i > 0 and toks[i - 1] in ("heart", "pulse"))):
            for j in range(i + 1, min(n, i + 5)):
                if re.fullmatch(r"\d{2,3}", toks[j]):
                    if int(toks[j]) >= 100:
                        out.add(("vital_signs(tachycardia)", "present"))
                    break
                if toks[j] in (".", ";", ","):
                    break
        if t in ("pressure", "bp") and (t != "pressure" or (i > 0 and toks[i - 1] == "blood")):
            for j in range(i + 1, min(n, i + 5)):
                if re.fullmatch(r"\d{2,3}/\d{2,3}", toks[j]):
                    if int(toks[j].split("/")[0]) < 90:
                        out.add(("vital_signs(hypotension_with_chest_pain)", "present"))
                    break
    # normal vital signs
    if re.search(r"\bvital signs? (?:\w+ ){0,4}(?:were|was|are|remained) (?:\w+ )?(?:normal|stable|unremarkable|within)\b", low) \
            or re.search(r"\bha?emodynamically stable\b|\b(?:normal|stable) vital signs\b|\bvital signs within normal\b", low):
        out.add(("vital_signs(within_normal_limits)", "present"))
    # pressure-like quality
    for i, t in enumerate(toks):
        if t in PRESSURE_WORDS and not (i > 0 and toks[i - 1] in NOT_PRESSURE_BEFORE):
            if t == "pressure" and not (any(x in PAIN_WORDS for x in toks[max(0, i - 2):i + 4]) or
                                        (i + 1 < n and toks[i + 1] == "like") or
                                        (i > 0 and toks[i - 1] in ("substernal", "retrosternal", "chest"))):
                continue
            add("symptom_quality(pressure_like)", i)
        if t in ("heavy", "tight") and any(x in ("pain", "discomfort") for x in toks[max(0, i - 3):i + 4]) and \
                not (i + 1 < n and toks[i + 1] in ("smoker", "lifting")):
            add("symptom_quality(pressure_like)", i)
    # pleuritic
    for i, t in enumerate(toks):
        if t == "pleuritic":
            add("symptom_quality(pleuritic)", i)
        if t in BREATH and any(x in CHANGE for x in toks[max(0, i - 5):i]) and not (i > 0 and toks[i - 1] == "difficulty") \
                and toks[max(0, i - 2):i] not in (["shortness", "of"], ["short", "of"]) and \
                any(x in ("deep", "with", "on", "by", "during", "upon") for x in toks[max(0, i - 3):i]):
            add("symptom_quality(pleuritic)", i)
        if t in ("not", "non") and i + 1 < n and toks[i + 1] == "pleuritic":
            out.discard(("symptom_quality(pleuritic)", "present"))
            out.add(("symptom_quality(pleuritic)", "negated"))
    # radiation
    for i, t in enumerate(toks):
        if not t.startswith("radiat"):
            continue
        ahead = toks[i + 1:i + 10]
        ahead_s = " ".join(ahead)
        lexneg = i > 0 and toks[i - 1] in ("non", "nonradiating") or (i > 1 and toks[i - 2:i] == ["did", "not"])
        if re.search(r"\b(?:both (?:upper )?(?:arms|upper extremities)|bilateral (?:upper )?arms|left and right (?:upper )?arms|"
                     r"right and left (?:upper )?arms)\b", ahead_s):
            add(ARM_SIDE[1], i)
        elif re.search(r"\bleft (?:upper )?(?:arm|upper extremity)\b", ahead_s):
            if neg[i] or lexneg:
                out.add((ARM_SIDE[0], "negated"))
            else:
                add(ARM_SIDE[0], i)
        elif neg[i] or lexneg:
            sites = re.search(r"\b(?:jaw|neck|back|throat|shoulders?|epigastri\w*|abdomen|scapula|interscapular)\b", ahead_s)
            if not sites or re.search(r"\barms?\b", ahead_s):
                out.add((ARM_SIDE[0], "negated"))
                out.add((ARM_SIDE[1], "negated"))
    for i, t in enumerate(toks):
        if t == "nonradiating" or (t == "non" and i + 1 < n and toks[i + 1] == "radiating"):
            out.add((ARM_SIDE[0], "negated"))
            out.add((ARM_SIDE[1], "negated"))
    # exertional / rest / positional
    for i, t in enumerate(toks):
        if t == "exertional" and any(x in ("pain", "discomfort", "chest", "tightness", "pressure") for x in toks[i + 1:i + 3]):
            add("precipitator(exertional)", i)
        if t in EXERT or (t == "activity" and i > 0 and toks[i - 1] == "physical") or \
                (t == "stairs" and i > 0 and toks[i - 1] == "climbing") or (t == "lifting" and i > 0 and toks[i - 1] == "heavy"):
            if any(x in PREP for x in toks[max(0, i - 4):i]):
                add("precipitator(exertional)", i)
            elif neg[i]:
                add("precipitator(exertional)", i)
        if t in ("not", "non") and i + 1 < n and toks[i + 1] == "exertional":
            out.discard(("precipitator(exertional)", "present"))
            out.add(("precipitator(exertional)", "negated"))
        if t == "rest" and i > 0 and toks[i - 1] == "at":
            add("precipitator(rest)", i)
        if t in ("resting", "sleeping", "asleep") and i > 0 and toks[i - 1] == "while":
            add("precipitator(rest)", i)
        if t == "sleep" and i > 0 and toks[i - 1] in ("during", "from", "his", "her"):
            add("precipitator(rest)", i)
        if t in ("positional", "postural") and not (i > 0 and toks[i - 1] in ("not", "non")):
            add("precipitator(positional)", i)
        if t in ("positional",) and i > 0 and toks[i - 1] in ("not", "non"):
            out.add(("precipitator(positional)", "negated"))
        if t in POSTURE and t not in ("positional",) and any(x in CHANGE for x in toks[max(0, i - 6):i]):
            add("precipitator(positional)", i)
        if t == "palpation" and any(x.startswith(("tender", "reproduc", "elicit", "provok")) for x in toks[max(0, i - 5):i]):
            add("precipitator(positional)", i)
        if t.startswith("tender") and i > 0 and toks[i - 1] in ("wall", "costochondral", "sternal", "parasternal"):
            add("precipitator(positional)", i)
    # history: smoking
    for i, t in enumerate(toks):
        if t in ("smoker", "smokes", "smoking", "tobacco", "cigarette", "cigarettes") or (t == "pack" and i + 1 < n and
                                                                                       toks[i + 1].startswith("year")):
            before = toks[max(0, i - 3):i]
            if any(x in ("former", "ex", "quit", "stopped", "previous", "past", "prior") for x in toks[max(0, i - 7):i]):
                continue
            if any(x in ("non", "never") for x in before[-2:]) or (t == "smoke" and "not" in before):
                out.add(("pmh(smoker)", "negated"))
                continue
            add("pmh(smoker)", i)
        if t in ("nonsmoker",):
            out.add(("pmh(smoker)", "negated"))
        if t == "smoke" and i > 0 and toks[i - 1] == "not":
            out.add(("pmh(smoker)", "negated"))
        if t == "smoked" and i > 0 and toks[i - 1] == "never":
            out.add(("pmh(smoker)", "negated"))
    # history: myocardial infarction and family history
    for i, t in enumerate(toks):
        mi = _seq_at(toks, i, ("myocardial", "infarction")) or t in ("mi", "mis") or _seq_at(toks, i, ("heart", "attack"))
        if not mi:
            continue
        before = toks[max(0, i - 6):i]
        if "family" in before or any(x in ("father", "mother", "brother", "sister", "parents", "parent") for x in before):
            add("pmh(family_history_cad)", i)
        elif any(x in ("prior", "previous", "old", "past", "remote", "history", "known") for x in toks[max(0, i - 4):i]):
            add("pmh(prior_mi)", i)
    for i in range(n - 1):
        if toks[i] == "family" and toks[i + 1] == "history":
            ahead = " ".join(toks[i + 2:i + 10])
            if re.match(r"(?:was |is )?(?:\w+ )?(?:unremarkable|non contributory|noncontributory|negative)\b", ahead):
                out.add(("pmh(family_history_cad)", "negated"))
            elif re.search(r"\b(?:coronary|heart disease|cardiac disease|cardiovascular disease|ischa?emic heart|sudden cardiac|"
                           r"cad|chd|ihd|cvd|cv disease)\b",
                           ahead) and not re.search(r"\b(?:tumou?r|cancer|cardiomyopath\w*|arrhythmi\w*)\b", ahead):
                add("pmh(family_history_cad)", i)
            elif neg[i] and not re.match(r"of\b", ahead):
                out.add(("pmh(family_history_cad)", "negated"))
    # troponin
    for i, t in enumerate(toks):
        if t not in TROP and not (t.startswith("hs") and t[2:] in TROP):
            continue
        before = toks[max(0, i - 4):i]
        after = []
        for x in toks[i + 1:i + 12]:
            if x in (".", ";"):
                break
            after.append(x)
        if any(x in TROP_RISE for x in before + after) or "increased from" in " ".join(after) or \
                any(x == "rise" for x in before):
            out.add(("biomarker(troponin_dynamic_rise)", "present"))
        elif any(x in TROP_NORMAL for x in after) or "within normal" in " ".join(after) or "not elevated" in " ".join(after) \
                or any(x in ("normal", "negative", "undetectable") for x in before[-1:]):
            if any(x in SERIAL for x in before):
                out.add(("biomarker(troponin_undetectable_serial)", "present"))
            else:
                out.add(("biomarker(troponin_elevated_static)", "negated"))
        elif any(x in TROP_UP for x in after + before):
            out.add(("biomarker(troponin_elevated_static)", "present"))
    # ECG: normal / no acute ST changes
    for i, t in enumerate(toks):
        if t in ("changes", "change", "abnormalities") and neg[i]:
            window = toks[max(0, i - 5):i]
            if "st" in window or "ischemic" in window or "ischaemic" in window:
                out.add(("denied(ecg_acute_st_changes)", "present"))
                for p in ("ecg(new_st_elevation)", "ecg(new_st_depression)"):
                    out.discard((p, "negated"))
    if re.search(r"\b(?:ecg|ekg|electrocardiogra\w*) (?:\w+ ){0,4}(?:was|were|is|showed|revealed|demonstrated) (?:\w+ )?"
                 r"(?:normal|unremarkable)\b(?! (?:sinus|rhythm|axis|interval|intervals|results|rate|with))", low) or \
            re.search(r"\b(?:normal|unremarkable) (?:\d+ lead )?(?:ecg|ekg|electrocardiogram)\b", low):
        out.add(("denied(ecg_acute_st_changes)", "present"))
    # age
    m = re.search(r"\b(\d{1,3}) (?:years?|yrs?) old\b|\b(\d{1,3}) years? of age\b|\baged (\d{1,3})\b", low)
    if m:
        age = int(next(g for g in m.groups() if g))
        if age > 55:
            out.add(("demographic(age_over_55)", "present"))
        elif age < 40:
            out.add(("demographic(age_under_40)", "present"))
    return out
