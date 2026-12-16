"""synth.py -- fact-first synthetic chest-pain notes with exact labels.

"Fact-first" means the order of creation is the reverse of the usual one:

    1. sample a *fact set* from the closed vocabulary (schema.json);
    2. render it to prose;
    3. recover each fact's byte range from the rendering.

The label therefore exists before the text does; no model ever *reads* the text
to produce it.  There are two rendering tiers:

tier "template"
    a deterministic grammar (templates.py + the layouts below).  Same seed, same
    bytes.  Labels are exact by construction.
tier "paraphrase"
    the local Apache-2.0 teacher (Qwen3-8B) rewrites a fact set in its own words
    and must mark each fact's span in its output as ``[[k|words]]``.  We verify
    the markers, strip them, recompute byte ranges, and then ask the *other*
    family (Phi-4-mini, MIT) to re-extract from the stripped text.  A paraphrase
    that loses, adds or alters a fact is dropped.

Fact-set coverage (by design)
-----------------------------
* realistic co-occurrence: each archetype carries its own per-predicate
  probabilities, from STEMI through to benign chest-wall pain, so the
  rulebook's naive posterior spans the whole range (see ``stratum``);
* mimics: pleuritic, positional, reproducible chest-wall tenderness (the last follows
  ADJ48's gold mapping to ``precipitator(positional)``; owner decision pending, see DATASET.md);
* negations ("denies diaphoresis"), including one sentence that negates both
  arm-radiation predicates;
* contradictions: a triage note against a physician note; BOTH claims are
  labelled, neither is resolved (ADJ-CPU-FIRST 5.1);
* missing / pending items ("troponin pending"), labelled ``unmapped``/``pending``.

CLI::

    python3 synth.py template --n 3000 --out templates.jsonl
    python3 synth.py paraphrase --src templates.jsonl --n 20 --out para.jsonl
"""

from __future__ import annotations

import argparse
import hashlib
import json
import random
import re
import sys
import time
from pathlib import Path

import templates as T
from common import (
    CANONICALIZER_ID,
    MARK,
    PREDICATES,
    SCHEMA,
    canonicalize,
    clean_facts,
    overlap,
    parse_markers,
    sha256_hex,
    verify_span,
)
from llm import JUDGE_PROMPT_SHA256

GEN_VERSION = "adj105-synth-v2"  # v2: chest-wall tenderness -> precipitator(positional)
GLOSS_OF = {p["id"]: p["gloss"] for p in SCHEMA["predicates"]}
VOCAB_SHA = SCHEMA["vocabulary_source_sha256"]

# ---------------------------------------------------------------------------
# Archetypes.  p = probability that the predicate is present.  Exclusive groups
# (precipitator, vitals, ECG, troponin, radiation) are resolved afterwards, so
# the numbers here are *preferences*, not independent coin flips.
# ---------------------------------------------------------------------------
def _a(weight, age, p, neg=0.2, unm=(), unm_p=0.0, pend=0.2):
    return {"weight": weight, "age": age, "p": p, "neg": neg, "unm": list(unm),
            "unm_p": unm_p, "pend": pend}


ARCHETYPES = {
    "stemi": _a(8, (45, 85), {
        "symptom_quality(pressure_like)": .9, "associated_symptom(diaphoresis)": .7,
        "associated_symptom(nausea_vomiting)": .5, "associated_symptom(dyspnea)": .4,
        "symptom_quality(radiates_left_arm)": .5, "symptom_quality(radiates_both_arms)": .3,
        "precipitator(rest)": .35, "precipitator(exertional)": .2,
        "ecg(new_st_elevation)": 1.0, "ecg(new_q_waves)": .35,
        "biomarker(troponin_elevated_static)": .5, "biomarker(troponin_dynamic_rise)": .25,
        "vital_signs(tachycardia)": .25, "vital_signs(hypotension_with_chest_pain)": .12,
        "vital_signs(within_normal_limits)": .3, "pmh(hypertension)": .5, "pmh(smoker)": .4,
        "pmh(diabetes)": .3, "pmh(prior_mi)": .2, "pmh(family_history_cad)": .25}),
    "nstemi": _a(10, (50, 88), {
        "symptom_quality(pressure_like)": .8, "precipitator(exertional)": .3,
        "precipitator(rest)": .35, "associated_symptom(diaphoresis)": .45,
        "associated_symptom(dyspnea)": .5, "symptom_quality(radiates_left_arm)": .35, "symptom_quality(radiates_both_arms)": .2,
        "associated_symptom(nausea_vomiting)": .35, "ecg(new_q_waves)": .1,
        "vital_signs(hypotension_with_chest_pain)": .08, "ecg(new_st_depression)": .5, "ecg(new_t_wave_inversion)": .45,
        "denied(ecg_acute_st_changes)": .15, "biomarker(troponin_dynamic_rise)": .6,
        "biomarker(troponin_elevated_static)": .3, "vital_signs(within_normal_limits)": .4,
        "vital_signs(tachycardia)": .2, "pmh(hypertension)": .6, "pmh(smoker)": .35,
        "pmh(diabetes)": .35, "pmh(prior_mi)": .3, "pmh(family_history_cad)": .2}),
    "stable_angina": _a(10, (50, 85), {
        "symptom_quality(pressure_like)": .85, "precipitator(exertional)": .8,
        "symptom_quality(radiates_left_arm)": .3, "symptom_quality(radiates_both_arms)": .1,
        "associated_symptom(nausea_vomiting)": .15, "associated_symptom(dyspnea)": .3,
        "denied(ecg_acute_st_changes)": .65, "biomarker(troponin_undetectable_serial)": .35,
        "vital_signs(within_normal_limits)": .6, "pmh(hypertension)": .55, "pmh(diabetes)": .3,
        "pmh(smoker)": .3, "pmh(prior_mi)": .25, "pmh(family_history_cad)": .3}),
    "low_risk_undiff": _a(14, (22, 75), {
        "symptom_quality(pressure_like)": .3, "symptom_quality(sharp)": .25,
        "associated_symptom(dyspnea)": .2, "denied(ecg_acute_st_changes)": .8,
        "biomarker(troponin_undetectable_serial)": .5, "vital_signs(within_normal_limits)": .8,
        "pmh(hypertension)": .3, "pmh(smoker)": .25, "pmh(diabetes)": .12,
        "precipitator(rest)": .25, "precipitator(exertional)": .15}, neg=.3,
        unm=["context", "history"], unm_p=.4),
    "pleuritic_mss": _a(12, (18, 39), {
        "symptom_quality(sharp)": .8, "symptom_quality(pleuritic)": .85,
        "precipitator(positional)": .6, "vital_signs(within_normal_limits)": .9,
        "denied(ecg_acute_st_changes)": .9, "biomarker(troponin_undetectable_serial)": .3},
        neg=.4, unm=["chest_wall", "context"], unm_p=.8),
    "chest_wall_msk": _a(8, (25, 60), {
        "symptom_quality(sharp)": .5, "precipitator(positional)": .7,
        "vital_signs(within_normal_limits)": .85, "denied(ecg_acute_st_changes)": .85,
        "pmh(hypertension)": .2}, neg=.35, unm=["chest_wall", "context"], unm_p=1.0),
    "gerd": _a(7, (28, 70), {
        "symptom_quality(pressure_like)": .25, "associated_symptom(nausea_vomiting)": .25,
        "denied(ecg_acute_st_changes)": .8, "vital_signs(within_normal_limits)": .8,
        "pmh(hypertension)": .25, "pmh(smoker)": .2}, neg=.3, unm=["gi"], unm_p=1.0),
    "pe_mimic": _a(6, (25, 72), {
        "symptom_quality(pleuritic)": .75, "symptom_quality(sharp)": .5,
        "associated_symptom(dyspnea)": .9, "vital_signs(tachycardia)": .8,
        "denied(ecg_acute_st_changes)": .5}, neg=.25, unm=["pe_risk", "resp"], unm_p=.9),
    "anxiety": _a(5, (18, 45), {
        "symptom_quality(sharp)": .4, "associated_symptom(dyspnea)": .5,
        "vital_signs(tachycardia)": .4, "denied(ecg_acute_st_changes)": .8,
        "vital_signs(within_normal_limits)": .4}, neg=.3, unm=["history", "context"], unm_p=.9),
    "sparse_pending": _a(8, (30, 85), {
        "symptom_quality(pressure_like)": .4, "precipitator(exertional)": .2,
        "associated_symptom(dyspnea)": .2, "pmh(hypertension)": .2}, neg=.1, pend=1.0),
    "shock": _a(6, (50, 85), {
        "vital_signs(hypotension_with_chest_pain)": .9, "associated_symptom(diaphoresis)": .8,
        "associated_symptom(nausea_vomiting)": .35, "ecg(new_q_waves)": .1,
        "symptom_quality(pressure_like)": .6, "associated_symptom(dyspnea)": .6,
        "ecg(new_st_elevation)": .4, "ecg(new_st_depression)": .25,
        "vital_signs(tachycardia)": .5, "biomarker(troponin_elevated_static)": .4}),
    "high_risk_neg_workup": _a(6, (58, 90), {
        "symptom_quality(pressure_like)": .5, "precipitator(exertional)": .3,
        "pmh(hypertension)": .8, "pmh(diabetes)": .6, "pmh(smoker)": .5, "pmh(prior_mi)": .4,
        "pmh(family_history_cad)": .4, "denied(ecg_acute_st_changes)": .95,
        "biomarker(troponin_undetectable_serial)": .9, "vital_signs(within_normal_limits)": .8}),
}

# ---------------------------------------------------------------------------
# Rulebook-naive posterior, used only to *stratify* the dataset by ACS-likelihood.
# LRs and the three interaction terms are transcribed from rulebook.adj.  It is
# NOT ground truth and NOT the engine's answer (the engine also handles
# uncertainty blocks); a stratum label to show the full yes/no range is covered.
# ---------------------------------------------------------------------------
LR = {
    "pmh(hypertension)": 1.5, "pmh(smoker)": 1.8, "pmh(diabetes)": 1.7, "pmh(prior_mi)": 2.0,
    "pmh(family_history_cad)": 1.4, "demographic(age_over_55)": 1.5, "demographic(age_under_40)": 0.8,
    "symptom_quality(pressure_like)": 2.5, "symptom_quality(radiates_left_arm)": 1.6,
    "symptom_quality(radiates_both_arms)": 2.0, "symptom_quality(sharp)": 0.8,
    "symptom_quality(pleuritic)": 0.3, "associated_symptom(diaphoresis)": 2.0,
    "associated_symptom(nausea_vomiting)": 1.6, "associated_symptom(dyspnea)": 1.3,
    "precipitator(exertional)": 2.5, "precipitator(rest)": 0.6, "precipitator(positional)": 0.8,
    "vital_signs(within_normal_limits)": 0.5, "vital_signs(tachycardia)": 1.5,
    "vital_signs(hypotension_with_chest_pain)": 1.7, "denied(ecg_acute_st_changes)": 0.4,
    "ecg(new_st_elevation)": 5.0, "ecg(new_st_depression)": 3.5, "ecg(new_t_wave_inversion)": 3.0,
    "ecg(new_q_waves)": 4.0, "biomarker(troponin_dynamic_rise)": 8.0,
    "biomarker(troponin_elevated_static)": 4.0, "biomarker(troponin_undetectable_serial)": 0.2,
}
INTERACT = [
    (("symptom_quality(pressure_like)", "associated_symptom(diaphoresis)"), 1.3),
    (("ecg(new_st_depression)", "biomarker(troponin_dynamic_rise)"), 1.5),
    (("symptom_quality(pleuritic)", "vital_signs(within_normal_limits)"), 0.5),
]


def naive_posterior(present: set[str]) -> float:
    odds = 0.10 / 0.90
    for p in present:
        odds *= LR.get(p, 1.0)
    for pair, lr in INTERACT:
        if all(x in present for x in pair):
            odds *= lr
    return odds / (1 + odds)


def stratum(post: float) -> str:
    for hi, name in ((0.05, "<0.05"), (0.15, "0.05-0.15"), (0.40, "0.15-0.40"), (0.80, "0.40-0.80")):
        if post < hi:
            return name
    return ">=0.80"


# ---------------------------------------------------------------------------
# Step 1: sample a fact set.
# ---------------------------------------------------------------------------
GROUP_OF = {
    "demographic": "demo", "symptom_quality": "hpi", "precipitator": "hpi",
    "associated_symptom": "hpi", "pmh": "pmh", "vital_signs": "vitals", "denied": "ecg",
    "ecg": "ecg", "biomarker": "labs",
}
ARM = ("symptom_quality(radiates_left_arm)", "symptom_quality(radiates_both_arms)")
PRECIP = ["precipitator(exertional)", "precipitator(rest)", "precipitator(positional)"]
VITALS = ["vital_signs(within_normal_limits)", "vital_signs(tachycardia)",
          "vital_signs(hypotension_with_chest_pain)"]
ECG_ABN = ["ecg(new_st_elevation)", "ecg(new_st_depression)", "ecg(new_t_wave_inversion)",
           "ecg(new_q_waves)"]
TROP = ["biomarker(troponin_dynamic_rise)", "biomarker(troponin_elevated_static)",
        "biomarker(troponin_undetectable_serial)"]


def _fact(p, n="present", **kw):
    group = GROUP_OF.get(p.split("(")[0], "other")
    return {"p": p, "n": n, "group": group, **kw}


def sample_fact_set(rng: random.Random) -> dict:
    names = list(ARCHETYPES)
    arch = rng.choices(names, weights=[ARCHETYPES[a]["weight"] for a in names])[0]
    A = ARCHETYPES[arch]
    P = A["p"]
    sex = rng.choice("MF")
    lo, hi = A["age"]
    age = rng.randint(lo, hi)
    facts: list[dict] = []

    # demographics: the predicate is a function of the number; ages 40..55 have no
    # predicate and are labelled unmapped (the rulebook is silent there).
    if rng.random() < 0.9:
        if age > 55:
            facts.append(_fact("demographic(age_over_55)"))
        elif age < 40:
            facts.append(_fact("demographic(age_under_40)"))
        else:
            facts.append({"p": "unmapped", "n": "present", "group": "demo", "kind": "age_mid"})

    chosen: set[str] = set()

    def take(p):
        chosen.add(p)
        facts.append(_fact(p))

    def roll(p):
        return rng.random() < P.get(p, 0.0)

    for p in PREDICATES:
        fam = p.split("(")[0]
        if fam in ("pmh", "symptom_quality", "associated_symptom") and p not in ARM and roll(p):
            if p == "symptom_quality(sharp)" and "symptom_quality(pressure_like)" in chosen:
                continue
            if p == "symptom_quality(pressure_like)" and "symptom_quality(sharp)" in chosen:
                continue
            take(p)
    # one arm-radiation claim at most
    arm = [p for p in ARM if roll(p)]
    if arm:
        take(rng.choice(arm))
    # at most one precipitator (they compete); weighted by the archetype's preference
    pre = [p for p in PRECIP if roll(p)]
    if pre:
        take(rng.choice(pre))
    # one vitals claim
    vit = [p for p in VITALS if roll(p)]
    if vit:
        take(rng.choice(vit))
    # ECG: abnormal findings may co-occur; "no acute ST changes" excludes them
    abn = [p for p in ECG_ABN if roll(p)]
    for p in abn:
        take(p)
    if not abn and roll("denied(ecg_acute_st_changes)"):
        take("denied(ecg_acute_st_changes)")
    # one troponin pattern
    tro = [p for p in TROP if roll(p)]
    if tro:
        take(rng.choice(tro))

    # negations: explicit denials of things that are absent
    for p, tpls in T.NEGATED.items():
        if p in chosen or not tpls:
            continue
        if p in ARM and any(a in chosen for a in ARM):
            continue
        if p.startswith("ecg(") and "denied(ecg_acute_st_changes)" not in chosen:
            continue  # only deny a specific ECG finding if an ECG was reported
        if p.startswith("biomarker(") and not any(t in chosen for t in TROP):
            continue
        if p.startswith(("vital_signs", "ecg(", "biomarker(")):
            rate = A["neg"] * 0.3
        else:
            rate = A["neg"] * 0.6
        if rng.random() < rate and p not in PRECIP:
            facts.append(_fact(p, "negated"))
        elif p in PRECIP and rng.random() < rate * 0.5:
            facts.append(_fact(p, "negated"))
    # the combined "denies radiation" sentence replaces two single denials
    neg_arms = [f for f in facts if f["p"] in ARM and f["n"] == "negated"]
    if not any(a in chosen for a in ARM) and not neg_arms and rng.random() < A["neg"] * 0.4:
        facts.append(_fact(ARM[0], "negated", pair="arms"))
        facts.append(_fact(ARM[1], "negated", pair="arms"))

    # unmapped statements: archetype-specific, then generic
    for grp in A["unm"]:
        if grp == "chest_wall":
            # ADJ48 gold mapping: chest-wall tenderness / reproducible by palpation is
            # precipitator(positional).  Precipitators compete, so only add it when no
            # exertional/rest claim was drawn.
            if rng.random() < A["unm_p"] and not any(p in chosen for p in PRECIP[:2]) \
                    and not any(f["p"] == PRECIP[2] and f["n"] == "negated" for f in facts):
                facts.append(_fact("precipitator(positional)", chest_wall=True))
            continue
        if rng.random() < A["unm_p"]:
            facts.append({"p": "unmapped", "n": "present", "group": "other", "kind": grp})
    if rng.random() < 0.18:
        facts.append({"p": "unmapped", "n": "present", "group": "other",
                      "kind": rng.choice(["history", "context"])})
    if rng.random() < 0.12:
        facts.append({"p": "unmapped", "n": "negated", "group": "other", "kind": "neg"})
    # pending / missing items
    if rng.random() < A["pend"]:
        for _ in range(rng.choice([1, 1, 2])):
            facts.append({"p": "unmapped", "n": "pending", "group": "pending", "kind": "pending"})

    # contradictions: a triage claim against a physician claim
    contradiction = None
    if len(facts) >= 3 and rng.random() < 0.14:
        contradiction = _make_contradiction(rng, facts)

    if not any(f["n"] != "pending" for f in facts):
        facts.append(_fact("symptom_quality(pressure_like)"))
    present = {f["p"] for f in facts if f["n"] == "present" and f["p"] != "unmapped"}
    post = naive_posterior(present)
    return {"archetype": arch, "sex": sex, "age": age, "facts": facts,
            "contradiction": contradiction, "naive_posterior": round(post, 4),
            "stratum": stratum(post)}


def _make_contradiction(rng, facts):
    """Turn one fact into a triage-vs-physician disagreement.  Returns a tag."""
    cands = [f for f in facts if f["n"] == "present"
             and f["p"] in ("associated_symptom(diaphoresis)", "associated_symptom(nausea_vomiting)",
                            "associated_symptom(dyspnea)", "symptom_quality(pressure_like)",
                            "symptom_quality(radiates_left_arm)", "pmh(smoker)", "pmh(diabetes)",
                            "pmh(hypertension)", "pmh(prior_mi)")]
    precip = [f for f in facts if f["p"] in PRECIP and f["n"] == "present"]
    kinds = []
    if cands:
        kinds.append("flip")
    if precip and precip[0]["p"] != "precipitator(exertional)":
        kinds.append("precip")
    if any(f["p"] == "vital_signs(within_normal_limits)" for f in facts):
        kinds.append("vitals")
    if not kinds:
        return None
    kind = rng.choice(kinds)
    gid = rng.randint(1, 9)
    if kind == "flip":
        f = rng.choice(cands)
        if f["p"] not in T.NEGATED:
            return None
        f.update(source="physician", cgroup=gid)
        facts.append(_fact(f["p"], "negated", source="triage", cgroup=gid))
        if rng.random() < 0.5:  # which side says what is random
            f["source"], facts[-1]["source"] = "triage", "physician"
    elif kind == "precip":
        f = precip[0]
        f.update(source="triage", cgroup=gid)
        facts.append(_fact("precipitator(exertional)", "present", source="physician", cgroup=gid))
    else:
        f = next(x for x in facts if x["p"] == "vital_signs(within_normal_limits)")
        f.update(source="triage", cgroup=gid)
        facts.append(_fact("vital_signs(tachycardia)", "present", source="physician", cgroup=gid))
    return kind


# ---------------------------------------------------------------------------
# Step 2: render.  Every fragment carries exactly one [[...]] span.
# ---------------------------------------------------------------------------
def _slots(rng, fs):
    male = fs["sex"] == "M"
    return {
        "age": fs["age"], "sexword": "man" if male else "woman", "sex1": fs["sex"],
        "he": "he" if male else "she", "He_cap": "He" if male else "She",
        "his": "his" if male else "her", "His_cap": "His" if male else "Her",
        "him": "him" if male else "her",
        "hr": rng.randint(104, 148), "hrn": rng.randint(58, 96),
        "sbpn": rng.randint(108, 142), "dbpn": rng.randint(62, 88),
        "sbph": rng.randint(68, 88), "dbph": rng.randint(38, 56),
        "t1": rng.randint(8, 30), "t2": rng.randint(52, 640),
        "packyears": rng.choice([10, 15, 20, 30, 40]), "famage": rng.randint(41, 62),
        "miyear": rng.randint(2008, 2023), "miyears": rng.randint(2, 12),
    }


def _fragment(rng, fact, slots):
    """Pick a template for one fact; returns the fragment text with its span."""
    p, n = fact["p"], fact["n"]
    if p == "unmapped":
        kind = fact["kind"]
        pool = (T.UNMAPPED_PENDING if n == "pending" else T.UNMAPPED_NEGATED if n == "negated"
                else T.UNMAPPED_PRESENT[kind])
    elif n == "negated":
        pool = T.NEGATED[p]
    else:
        pool = T.PRESENT[p]
    return rng.choice(pool).format(**slots)


def _cap(s: str) -> str:
    """Capitalise the first letter of a sentence, skipping any ``[[k|`` marker
    prefix.  A leading digit ("62-year-old") is left alone."""
    m = re.match(r"(\[\[\d+\|)?", s)
    i = m.end()
    return s[:i] + s[i:i + 1].upper() + s[i + 1:] if s[i:i + 1].isalpha() else s


def _number_fragment(frag: str, idx: int) -> str:
    assert frag.count("[[") == 1 and frag.count("]]") == 1, frag
    return frag.replace("[[", f"[[{idx}|", 1)


OPENERS = [" presenting to the ED with chest pain.", " who presents with chest pain.",
           " seen for chest pain.", " brought in with chest discomfort.", "."]
BARE_OPENERS = ["Patient presents with chest pain.", "{He_cap} presents to the ED with chest pain.",
                "Seen in the ED for chest discomfort.", "Chief complaint: chest pain."]
STYLES = ["narrative", "soap", "terse", "bullets"]


def render(rng, fs) -> dict:
    """Render a fact set; returns marked prose + the fragment->facts mapping."""
    slots = _slots(rng, fs)
    facts = fs["facts"]
    frags: list[dict] = []  # {"text": str(with [[k|..]]), "facts": [fact idx], "group": str, "source": str}
    done: set[int] = set()
    for i, f in enumerate(facts):
        if i in done:
            continue
        group = f["group"]
        ids = [i]
        if f.get("pair") == "arms":
            j = next(k for k, g in enumerate(facts) if k != i and g.get("pair") == "arms")
            ids = [i, j]
            done.add(j)
            text = rng.choice(T.NEGATED_BOTH_ARMS).format(**slots)
        else:
            text = _fragment(rng, f, slots)
        k = len(frags)
        numbered = _number_fragment(text, k)
        frags.append({"key": k, "quote": MARK.search(numbered).group(2), "text": numbered,
                      "facts": ids, "group": group,
                      "source": f.get("source", "physician" if group != "demo" else "triage"),
                      "item": False, "pmh": f["p"].startswith("pmh(") and f["n"] == "present"})
        done.add(i)

    # shuffle within group to vary order
    order = ["demo", "hpi", "other", "pmh", "vitals", "ecg", "labs", "pending"]
    rng.shuffle(frags)
    frags.sort(key=lambda fr: order.index(fr["group"]) if fr["group"] in order else 2)

    style = rng.choice(STYLES)
    if fs["contradiction"]:
        style = "contradiction"
    body = _layout(rng, style, frags, slots, fs)
    return {"marked": body, "style": style, "frags": frags, "slots": slots}


def _sentence(frag):
    s = _cap(frag["text"]).rstrip(".")
    return s + "."


def _layout(rng, style, frags, slots, fs) -> str:
    demo = [f for f in frags if f["group"] == "demo"]
    rest = [f for f in frags if f["group"] != "demo"]
    filler = lambda: rng.choice(T.FILLER).format(**slots)  # noqa: E731

    def opener():
        if demo:
            return _cap(demo[0]["text"]) + rng.choice(OPENERS)
        return rng.choice(BARE_OPENERS).format(**slots)

    def fill_in(sents):
        if rng.random() < 0.5 and len(sents) > 2:
            sents.insert(rng.randint(1, len(sents) - 1), filler())
        return sents

    if style == "narrative":
        sents = [opener()] + [_sentence(f) for f in rest]
        return " ".join(fill_in(sents))
    if style == "terse":
        head = (_cap(demo[0]["text"]) + " CP") if demo else "CP"
        parts = [head] + [f["text"].rstrip(".") for f in rest]
        return rng.choice(["; ", " - ", ". "]).join(parts) + "."
    if style == "bullets":
        lines = ["ED note", f"- {_cap(demo[0]['text'])}" if demo else "- Chest pain"]
        lines += [f"- {_cap(f['text'])}" for f in rest]
        return "\n".join(lines)
    if style == "soap":
        lines = ["CC: chest pain"]
        by = {g: [f for f in rest if f["group"] == g] for g in order_groups()}
        hpi = ([demo[0]] if demo else []) + by["hpi"] + by["other"]
        if hpi:
            lines.append("HPI: " + " ".join(_sentence(f) for f in hpi))
        if by["pmh"]:
            pm = [f for f in by["pmh"] if f["pmh"]]
            ot = [f for f in by["pmh"] if not f["pmh"]]
            lines.append("PMH: " + " ".join(_sentence(f) for f in pm + ot))
        if by["vitals"]:
            lines.append("Vitals: " + " ".join(_sentence(f) for f in by["vitals"]))
        if by["ecg"]:
            lines.append("ECG: " + " ".join(_sentence(f) for f in by["ecg"]))
        if by["labs"] or by["pending"]:
            lines.append("Labs: " + " ".join(_sentence(f) for f in by["labs"] + by["pending"]))
        return "\n".join(lines)
    # contradiction: two documents about one patient; both stay in the record.
    tri = [f for f in rest if f["source"] == "triage" or f["group"] == "vitals" and
           any(g["source"] == "triage" for g in rest if g["group"] == "vitals")]
    tri_ids = {id(f) for f in tri}
    phys = [f for f in rest if id(f) not in tri_ids]
    t_head = _cap(demo[0]["text"]) + "." if demo else "Chest pain."
    out = ["TRIAGE NOTE (RN): " + " ".join([t_head] + [_sentence(f) for f in tri]),
           "PHYSICIAN NOTE: " + " ".join(_sentence(f) for f in phys)]
    return "\n".join(out)


def order_groups():
    return ["hpi", "other", "pmh", "vitals", "ecg", "labs", "pending"]


# ---------------------------------------------------------------------------
# Step 3: strip markers, recompute byte ranges, emit the training record.
# ---------------------------------------------------------------------------
def to_record(fs, rendered, seed_info) -> dict | None:
    marked = canonicalize(rendered["marked"])
    try:
        text, spans = parse_markers(marked)
    except ValueError:
        return None
    canon = text.encode()
    # Keyed by the number baked into each fragment at creation time -- NOT by list
    # position, because fragments are shuffled into reading order afterwards.
    frag_facts = {fr["key"]: fr for fr in rendered["frags"]}
    out = []
    seen = set()
    for sp in spans:
        if sp.key is None or sp.key in seen or sp.key not in frag_facts:
            return None
        seen.add(sp.key)
        if not verify_span(canon, sp.start, sp.end, sp.text):
            return None
        # (case-insensitive: sentence-initial capitalisation is applied after numbering)
        # the span the grammar produced for key k must be the very words that
        # fragment k was built around, otherwise the key->fact map has drifted
        if canonicalize(frag_facts[sp.key]["quote"]).casefold() != sp.text.casefold():
            return None
        for fi in frag_facts[sp.key]["facts"]:
            f = fs["facts"][fi]
            out.append({"predicate": f["p"], "polarity": f["n"], "quote": sp.text,
                        "byte_start": sp.start, "byte_end": sp.end,
                        "source_section": f.get("source"), "contradiction_group": f.get("cgroup")})
    if seen != set(frag_facts):
        return None
    out.sort(key=lambda x: (x["byte_start"], x["predicate"]))
    return {"text": text, "text_sha256": sha256_hex(canon), "canonicalizer": CANONICALIZER_ID,
            "facts": out,
            "meta": {"archetype": fs["archetype"], "style": rendered["style"],
                     "contradiction": fs["contradiction"], "naive_posterior": fs["naive_posterior"],
                     "stratum": fs["stratum"], "n_facts": len(out), **seed_info}}


def make_template_example(base_seed: int, index: int) -> dict | None:
    # seed material is hashed so neighbouring indices are not correlated
    seed = int.from_bytes(hashlib.sha256(f"{GEN_VERSION}/{base_seed}/{index}".encode()).digest()[:8], "big")
    rng = random.Random(seed)
    fs = sample_fact_set(rng)
    rendered = render(rng, fs)
    rec = to_record(fs, rendered, {"seed": seed, "base_seed": base_seed, "index": index})
    if rec is None:
        return None
    rec["fact_set"] = fs
    return rec


def build_templates(n: int, base_seed: int) -> tuple[list[dict], dict]:
    out, seen, rejected, dup, i = [], set(), 0, 0, 0
    while len(out) < n and i < n * 3:
        rec = make_template_example(base_seed, i)
        i += 1
        if rec is None:
            rejected += 1
            continue
        if rec["text_sha256"] in seen:
            dup += 1
            continue
        seen.add(rec["text_sha256"])
        rec["id"] = f"synth-t-{len(out):05d}"
        rec["tier"] = "template"
        rec["provenance"] = {"kind": "synthetic", "generator": GEN_VERSION,
                             "seed": rec["meta"]["seed"], "vocabulary_sha256": VOCAB_SHA,
                             "license": "generated by this repo's deterministic grammar; no model used"}
        out.append(rec)
    return out, {"attempted": i, "kept": len(out), "span_check_rejected": rejected, "duplicates": dup}


# ---------------------------------------------------------------------------
# Tier (ii): paraphrase by the local teacher + independent re-extraction.
# ---------------------------------------------------------------------------
PARA_STYLES = [
    "a terse ED triage note in clinical shorthand", "a formal attending physician dictation",
    "a resident's note with common abbreviations", "a flowing narrative paragraph",
    "a structured note with short labelled lines", "a nursing triage entry in plain language",
]


def statement_for(f: dict) -> str:
    """The yes/no question put to the independent checker for one labelled fact."""
    if f["predicate"] == "unmapped":
        if f["polarity"] == "pending":
            return "The note says that some test result or item is not yet available (pending or not done)."
        pre = "The note explicitly denies something: " if f["polarity"] == "negated" else "The note states, in some wording: "
        return f'{pre}"{f["quote"]}"'
    g = GLOSS_OF[f["predicate"]]
    if f["polarity"] == "negated":
        return f"The note explicitly says this is absent or denied: {g}."
    return f"The note says: {g}."


def paraphrase_one(teacher_a, teacher_b, rec, rng) -> dict:
    """Paraphrase one template example; returns {record | None, log}."""
    items = {}  # key -> list of fact dicts sharing one quote
    for f in rec["facts"]:
        items.setdefault((f["byte_start"], f["byte_end"]), []).append(f)
    keyed = sorted(items.items())
    lines = []
    for k, (_, fs_) in enumerate(keyed):
        f0 = fs_[0]
        if f0["predicate"] == "unmapped":
            meaning = "other clinical statement"
        elif len(fs_) > 1:
            meaning = "; ".join(GLOSS_OF[f["predicate"]] for f in fs_)
        else:
            meaning = GLOSS_OF[f0["predicate"]]
        tag = {"negated": "[DENIED]", "pending": "[NOT YET KNOWN]"}.get(f0["polarity"], "[present]")
        src = f" [source: {f0['source_section']}]" if f0.get("source_section") and rec["meta"]["contradiction"] else ""
        lines.append(f'{k}. {tag} {meaning}{src}. Existing wording: "{f0["quote"]}"')
    style = rng.choice(PARA_STYLES)
    log = {"style_hint": style, "source_id": rec["id"]}
    pr = teacher_a.paraphrase("\n".join(lines), style)
    log["paraphrase"] = {"raw": pr["raw"], "usage": pr["usage"], "provenance": pr["provenance"]}
    raw = re.sub(r"<think>.*?</think>", "", pr["raw"], flags=re.S).strip()
    try:
        text, spans = parse_markers(canonicalize(raw))
    except ValueError:
        log["drop"] = "marker_error"
        return {"record": None, "log": log}
    keys = [s.key for s in spans]
    if sorted(k for k in keys if k is not None) != list(range(len(keyed))) or None in keys:
        log["drop"] = "fact_ids_not_exactly_once"
        return {"record": None, "log": log}
    canon = text.encode()
    new_facts = []
    for sp in spans:
        if not verify_span(canon, sp.start, sp.end, sp.text):
            log["drop"] = "span_bytes"
            return {"record": None, "log": log}
        for f in keyed[sp.key][1]:
            new_facts.append({**f, "quote": sp.text, "byte_start": sp.start, "byte_end": sp.end})
    # (1) ALTERED / LOST: ask the other family a yes/no question per labelled fact.
    # Free re-extraction by a 3.8B model proved too noisy to demand set equality
    # (see DATASET.md), so equality is replaced by this targeted check ...
    verdicts = []
    for f in new_facts:
        stmt = statement_for(f)
        v = teacher_b.judge(text, stmt)
        verdicts.append({"predicate": f["predicate"], "polarity": f["polarity"], "statement": stmt, **v})
    log["judge"] = verdicts
    log["judge_prompt_sha256"] = JUDGE_PROMPT_SHA256
    if any(v["answer"] != "yes" for v in verdicts):
        log["drop"] = "judge_rejected_fact"
        return {"record": None, "log": log}
    # negative control: the same note with ONE fact's polarity flipped must be refused
    # (skipped for contradictory notes, where the "flipped" claim is also true)
    f0 = next((f for f in new_facts if f["predicate"] != "unmapped" and f["polarity"] != "pending"), None)
    if f0 is not None and not rec["meta"]["contradiction"]:
        flipped = {**f0, "polarity": "negated" if f0["polarity"] == "present" else "present"}
        ctl = teacher_b.judge(text, statement_for(flipped))
        log["control_flipped"] = {"statement": statement_for(flipped), **ctl}
        if ctl["answer"] != "no":
            log["drop"] = "judge_failed_negative_control"
            return {"record": None, "log": log}
    # (2) ADDED: free re-extraction; anything it finds OUTSIDE every labelled span
    # that is a mapped fact, a negation or a pending item is an unlabelled fact.
    ex = teacher_b.extract(text)
    log["reextract"] = {"raw": ex["raw"], "usage": ex["usage"], "provenance": ex["provenance"]}
    ok, bad = clean_facts(ex["facts"], canon)
    spans_lab = [(f["byte_start"], f["byte_end"]) for f in new_facts]
    added = [g for g in ok if not any(overlap(sp, s) for sp in spans_lab for s in g["spans"])
             and (g["p"] != "unmapped" or g["n"] in ("negated", "pending"))]
    if added:
        log["drop"] = "added_fact_outside_labelled_spans"
        log["added"] = [{"p": g["p"], "n": g["n"], "q": g["q"]} for g in added]
        return {"record": None, "log": log}
    new_facts.sort(key=lambda x: (x["byte_start"], x["predicate"]))
    out = {"text": text, "text_sha256": sha256_hex(canon), "canonicalizer": CANONICALIZER_ID,
           "facts": new_facts, "tier": "paraphrase",
           "meta": {**rec["meta"], "style_hint": style, "source_template_id": rec["id"]},
           "provenance": {"kind": "synthetic", "generator": GEN_VERSION, "seed": rec["meta"]["seed"],
                          "vocabulary_sha256": VOCAB_SHA,
                          "paraphraser": pr["provenance"], "reextractor": ex["provenance"],
                          "judge_prompt_sha256": JUDGE_PROMPT_SHA256,
                          "template_source_text_sha256": rec["text_sha256"]}}
    out["id"] = "synth-p-" + out["text_sha256"][:10]
    return {"record": out, "log": log}


def main() -> None:
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    t = sub.add_parser("template")
    t.add_argument("--n", type=int, default=3000)
    t.add_argument("--seed", type=int, default=105)
    t.add_argument("--out", required=True)
    t.add_argument("--stats", default=None)
    p = sub.add_parser("paraphrase")
    p.add_argument("--src", required=True)
    p.add_argument("--n", type=int, default=20)
    p.add_argument("--skip", type=int, default=0)
    p.add_argument("--max-facts", type=int, default=9)
    p.add_argument("--out", required=True)
    p.add_argument("--log", required=True)
    args = ap.parse_args()

    if args.cmd == "template":
        recs, st = build_templates(args.n, args.seed)
        with open(args.out, "w") as fh:
            for r in recs:
                fh.write(json.dumps(r, ensure_ascii=False, sort_keys=True) + "\n")
        print(json.dumps(st))
        if args.stats:
            Path(args.stats).write_text(json.dumps(st, indent=1))
        return

    from llm import TEACHERS, Teacher, runtime_versions

    srcs = [json.loads(ln) for ln in open(args.src)]
    # choose compact, archetype-balanced seeds (short notes are cheaper on CPU)
    pool = [r for r in srcs if r["meta"]["n_facts"] <= args.max_facts]
    by_arch: dict[str, list] = {}
    for r in pool:
        by_arch.setdefault(r["meta"]["archetype"], []).append(r)
    order = []
    for i in range(max(map(len, by_arch.values()))):
        for a in sorted(by_arch):
            if i < len(by_arch[a]):
                order.append(by_arch[a][i])
    order = order[args.skip : args.skip + args.n]
    rng = random.Random(105)
    A = Teacher(TEACHERS["A"]).load()
    B = Teacher(TEACHERS["B"]).load()
    kept = dropped = 0
    t0 = time.time()
    with open(args.out, "a") as fo, open(args.log, "a") as fl:
        for rec in order:
            res = paraphrase_one(A, B, rec, rng)
            res["log"]["runtime"] = runtime_versions()
            fl.write(json.dumps(res["log"], ensure_ascii=False) + "\n")
            fl.flush()
            if res["record"]:
                kept += 1
                fo.write(json.dumps(res["record"], ensure_ascii=False, sort_keys=True) + "\n")
                fo.flush()
            else:
                dropped += 1
            print(f"[{kept + dropped}/{len(order)}] kept={kept} dropped={dropped} "
                  f"last={res['log'].get('drop', 'ok')} elapsed={time.time() - t0:.0f}s", flush=True)
    print(json.dumps({"A": A.tokens_per_sec(), "B": B.tokens_per_sec(), "elapsed_s": time.time() - t0}))


if __name__ == "__main__":
    sys.exit(main())
