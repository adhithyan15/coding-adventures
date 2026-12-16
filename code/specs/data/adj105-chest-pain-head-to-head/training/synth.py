"""synth.py -- fact-first synthetic chest-pain notes with exact labels, built from mined real sentences.

"Fact-first" means the order of creation is the reverse of the usual one:

    1. sample a *target fact set* from the closed vocabulary (schema.json);
    2. *realise* it with real sentences from the phrase banks whose own labels are a subset of
       what is still unrealised (``phrasebank/``: mined from CC BY / CC BY-SA case reports, each
       sentence labelled by two independent classifiers that had to agree);
    3. derive each fact's byte range from the pieces the record was assembled from (``render.py``).

THE RULE (repo owner, 2026-12-16): every sentence or phrase in training data comes from licensed
real text, a permissive open-weights model run locally, or the owner.  Claude wrote this code and
no word of its output: every byte of a template record is copied from a mined bank entry, except
the glue strings listed in ``templates.GLUE`` (a space or a newline).  The phase-1 generator, whose
phrase tables and layout headings were Claude-written, is retired (``DATASET.md``).

tier "template"
    deterministic: same banks, same seed, same bytes.  Labels are exact by construction *relative
    to the mining*: a fact is in a record because the bank sentence carrying it was labelled with
    it; a fact the banks cannot carry is dropped from the record (``meta.unrealised``), never
    invented.  There are no slots: a sentence's age, sex and numbers are its authors'; the sampler
    picks sentences whose stated age falls in the archetype's range and whose pronouns agree.
tier "paraphrase"
    the local Apache-2.0 teacher (Qwen3-8B) rewrites a fact set in its own words and must mark
    each fact's span in its output as ``[[k|words]]``.  We verify the markers, strip them,
    recompute byte ranges, and ask the *other* family (Phi-4-mini, MIT) to check each fact.  The
    prompt quotes the source record's wording ("Existing wording: ..."), so a paraphrase built on
    a phase-1 template record inherited Claude-written wording; see DATASET.md.

Fact-set coverage (by design, then limited by what the banks hold)
------------------------------------------------------------------
* realistic co-occurrence: archetypes from STEMI to benign chest-wall pain, so the rulebook's naive
  posterior spans the whole range (``stratum``, recomputed from the facts actually realised);
* negations ("denied any nausea or vomiting") and denials of non-rulebook items (``unmapped``);
* contradictions: one sentence and one of opposite polarity (or a competing precipitator / vitals
  state) in two headed sections; BOTH claims are labelled, with ``source_section`` and a shared
  ``contradiction_group``; neither is resolved (ADJ-CPU-FIRST 5.1);
* distractor sentences (no label) and traps (a test named with no result: no label).

CLI::

    python3 synth.py template --n 3000 --seed 105 --out data/templates.jsonl.gz
    python3 synth.py paraphrase --src data/templates.jsonl.gz --n 20 --out para.jsonl --log log.jsonl
"""

from __future__ import annotations

import argparse
import collections
import gzip
import hashlib
import json
import random
import re
import sys
import time
from pathlib import Path

from common import (
    CANONICALIZER_ID,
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
from noise import PROFILES, apply_noise
from phrasebank.bank import MIN_BANK, Bank
from render import KeyGen, RenderError, Section, assemble, header_unit, make_unit
from templates import GLUE

GEN_VERSION = "adj105-synth-v3"  # v3: mined phrase banks only (v2: chest-wall tenderness -> precipitator(positional))
GLOSS_OF = {p["id"]: p["gloss"] for p in SCHEMA["predicates"]}
VOCAB_SHA = SCHEMA["vocabulary_source_sha256"]
AGE_PREDICATES = ("demographic(age_over_55)", "demographic(age_under_40)")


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


def sample_fact_set(rng: random.Random, negatable: frozenset[str]) -> dict:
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
    for p in PREDICATES:
        if p in chosen or p not in negatable:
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
        contradiction = _make_contradiction(rng, facts, negatable)

    if not any(f["n"] != "pending" for f in facts):
        facts.append(_fact("symptom_quality(pressure_like)"))
    present = {f["p"] for f in facts if f["n"] == "present" and f["p"] != "unmapped"}
    post = naive_posterior(present)
    return {"archetype": arch, "sex": sex, "age": age, "facts": facts,
            "contradiction": contradiction, "naive_posterior": round(post, 4),
            "stratum": stratum(post)}


def _make_contradiction(rng, facts, negatable):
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
        if f["p"] not in negatable:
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
# Step 2: realise the target with mined sentences.
# ---------------------------------------------------------------------------
GROUP_ORDER = ["demo", "hpi", "other", "pmh", "vitals", "ecg", "labs", "pending"]
WORKUP = ("vitals", "ecg", "labs", "pending")


#: no mined sentence is used more than this many times in the tier: a sentence repeated hundreds of
#: times is something a model memorises, not a way of saying a fact
MAX_REUSE = 40


def negatable(bank: Bank, min_bank: int = MIN_BANK) -> frozenset[str]:
    """Predicates the banks can state as denied (at least ``min_bank`` mined sentences)."""
    return frozenset(p for (p, pol), rows in bank.by_cell.items()
                     if pol == "negated" and p != "unmapped" and len(rows) >= min_bank)


def age_bucket(fs: dict) -> str | None:
    for f in fs["facts"]:
        if f["p"] in AGE_PREDICATES:
            return f["p"]
        if f["p"] == "unmapped" and f.get("kind") == "age_mid":
            return "age_mid"
    return None


def entry_bucket(entry: dict) -> str | None:
    for f in entry["facts"]:
        if f["rule"] == "age":
            return f["predicate"] if f["predicate"] != "unmapped" else "age_mid"
    return None


def mapped_cells(entry: dict) -> collections.Counter:
    return collections.Counter((f["predicate"], f["polarity"]) for f in entry["facts"]
                               if f["predicate"] != "unmapped" and f["rule"] != "age")


def unit_group(entry: dict) -> str:
    if entry_bucket(entry):
        return "demo"
    fams = [GROUP_OF.get(f["predicate"].split("(")[0], "other") for f in entry["facts"] if f["predicate"] != "unmapped"]
    if any(f.get("kind") == "pending" for f in entry["facts"]):
        fams.append("pending")
    return min(fams, key=GROUP_ORDER.index) if fams else "other"


class Realiser:
    """Pick bank sentences for one target fact set.  Never adds a mapped fact the target lacks."""

    def __init__(self, bank: Bank, fs: dict, rng: random.Random, usage: collections.Counter, min_bank: int = MIN_BANK):
        self.bank, self.fs, self.rng, self.usage, self.min_bank = bank, fs, rng, usage, min_bank
        self.cell_n = bank.cell_counts()
        self.sex = "m" if fs["sex"] == "M" else "f"
        self.want = collections.Counter((f["p"], f["n"]) for f in fs["facts"]
                                        if f["p"] != "unmapped" and f["p"] not in AGE_PREDICATES)
        self.want_neg_unmapped = sum(f["p"] == "unmapped" and f["n"] == "negated" for f in fs["facts"])
        self.want_pending = sum(f["n"] == "pending" for f in fs["facts"])
        self.n_other = sum(f["p"] == "unmapped" and f["n"] == "present" and f.get("kind") != "age_mid" for f in fs["facts"])
        self.used: set[str] = set()
        self.chosen: list[tuple[dict, str | None]] = []  # (entry, contradiction side or None)
        self.unrealised: list[str] = []
        self.smoker = any(c == ("pmh(smoker)", "present") for c in self.want)

    def fits(self, e: dict, want: collections.Counter, allow_age: bool = False) -> bool:
        if e["id"] in self.used or e.get("gender") not in (None, self.sex) or self.usage[e["id"]] >= MAX_REUSE:
            return False
        # a cell with fewer than min_bank mined sentences is not generated (ADJ106's rule): every record
        # using it would be a near-copy of one or two sentences
        if any(self.cell_n.get(c, 0) < self.min_bank for c in mapped_cells(e)):
            return False
        if entry_bucket(e) and not allow_age:
            return False
        for c, n in mapped_cells(e).items():
            if want[c] < n:
                return False
        for f in e["facts"]:
            if f.get("kind") == "former_smoker" and self.smoker:
                return False
            if f.get("kind") == "pending" and self.want_pending <= 0:
                return False
        return True

    def take(self, e: dict, side: str | None = None) -> None:
        self.used.add(e["id"])
        self.usage[e["id"]] += 1
        self.chosen.append((e, side))
        self.want.subtract(mapped_cells(e))
        k = sum(f["predicate"] == "unmapped" and f["polarity"] == "negated" for f in e["facts"])
        self.want_neg_unmapped = max(0, self.want_neg_unmapped - k)
        self.want_pending -= sum(f.get("kind") == "pending" for f in e["facts"])

    def pick(self, pool: list[dict], **kw) -> dict | None:
        cands = [e for e in pool if self.fits(e, self.want, **kw)]
        return self.rng.choice(cands) if cands else None

    def run(self) -> None:
        # 1. contradictions first: both sides must be realisable, or the contradiction is cancelled
        groups: dict[int, list[dict]] = collections.defaultdict(list)
        for f in self.fs["facts"]:
            if f.get("cgroup"):
                groups[f["cgroup"]].append(f)
        for gid, pair in sorted(groups.items()):
            picks = []
            for f in pair:
                e = self.pick(self.bank.by_cell.get((f["p"], f["n"]), []))
                if e is None:
                    break
                self.used.add(e["id"])
                picks.append((e, f))
            for e, _ in picks:
                self.used.discard(e["id"])
            if len(picks) == len(pair) and len({e["id"] for e, _ in picks}) == len(pair):
                for e, f in picks:
                    self.take(e, side=f"{f['source']}:{gid}:{f['p']}:{f['n']}")
            else:  # drop the second claim (the one the contradiction added); keep the first as a plain fact
                self.want[(pair[-1]["p"], pair[-1]["n"])] -= 1
                self.unrealised.append(f"contradiction:{pair[-1]['p']}|{pair[-1]['n']}")
                self.fs["contradiction"] = None
        # 2. the age sentence (opens the note)
        bucket = age_bucket(self.fs)
        if bucket:
            pool = [e for e in self.bank.facts if entry_bucket(e) == bucket]
            e = self.pick(pool, allow_age=True)
            if e is None:
                self.unrealised.append(f"age:{bucket}")
            else:
                self.take(e)
        # 3. every other target fact, in random order
        cells = sorted(c for c, n in self.want.items() for _ in range(max(n, 0)))
        self.rng.shuffle(cells)
        for c in cells:
            if self.want[c] <= 0:
                continue
            e = self.pick(self.bank.by_cell.get(c, []))
            if e is None:
                self.want[c] -= 1
                self.unrealised.append(f"{c[0]}|{c[1]}")
                continue
            self.take(e)
        # 4. denials of non-rulebook items, pending items, other clinical statements (as distractors)
        while self.want_neg_unmapped > 0:
            pool = [e for e in self.bank.by_cell.get(("unmapped", "negated"), []) if not mapped_cells(e)]
            e = self.pick(pool)
            if e is None:
                self.unrealised.append("unmapped|negated")
                break
            self.take(e)
        while self.want_pending > 0:
            e = self.pick(self.bank.by_cell.get(("unmapped", "pending"), []))
            if e is None:
                self.unrealised += ["unmapped|pending"] * self.want_pending
                break
            self.take(e)
        for _ in range(self.n_other):
            pool = [d for d in self.bank.distractors if d.get("gender") in (None, self.sex) and d["id"] not in self.used
                    and self.usage[d["id"]] < MAX_REUSE]
            if pool:
                d = self.rng.choice(pool)
                self.used.add(d["id"])
                self.usage[d["id"]] += 1
                self.chosen.append((d, None))


HEADER_ROLE = (("investigat", "workup"), ("past medical", "pmh"))


def header_role(text: str) -> str:
    low = text.lower()
    return next((role for key, role in HEADER_ROLE if key in low), "presentation")


def layout(real: Realiser, bank: Bank, rng: random.Random, keys: KeyGen) -> tuple[str, list[Section]]:
    """Order the chosen sentences into sections.  Returns (style, sections)."""
    units = []
    for e, side in real.chosen:
        u = make_unit(e, keys)
        if side:
            src, gid, p, n = side.split(":", 3)
            for f in u.facts:
                if f.predicate == p and f.polarity == n:
                    f.source_section, f.contradiction_group = src, int(gid)
        units.append((unit_group(e), side.split(":")[0] if side else None, u))
    rng.shuffle(units)
    units.sort(key=lambda x: GROUP_ORDER.index(x[0]))
    headers = {role: [h for h in bank.headers if header_role(h["text"]) == role] for role in ("presentation", "pmh", "workup")}
    if real.fs["contradiction"]:
        h1, h2 = rng.sample(headers["presentation"], 2)
        first = [u for g, s, u in units if s == "triage" or g == "demo"]
        second = [u for g, s, u in units if not (s == "triage" or g == "demo")]
        for sec_name, us in (("section_1", first), ("section_2", second)):
            for u in us:
                for f in u.facts:
                    if f.contradiction_group:
                        f.source_section = sec_name
        return "contradiction", [Section(header_unit(h1), first), Section(header_unit(h2), second)]
    style = rng.choice(["narrative", "narrative", "lines", "sectioned"])
    if style != "sectioned":
        return style, [Section(None, [u for _, _, u in units])]
    pres = [u for g, _, u in units if g not in WORKUP and g != "pmh"]
    pmh = [u for g, _, u in units if g == "pmh"]
    work = [u for g, _, u in units if g in WORKUP]
    if pmh and headers["pmh"] and rng.random() < 0.5:
        pmh_sec = Section(header_unit(rng.choice(headers["pmh"])), pmh)
    else:
        pres, pmh_sec = pres + pmh, None
    if work and headers["workup"] and rng.random() < 0.7:
        work_sec = Section(header_unit(rng.choice(headers["workup"])), work)
    else:
        pres, work_sec = pres + work, None
    secs = [Section(header_unit(rng.choice(headers["presentation"])), pres)] if pres else []
    secs += [s for s in (pmh_sec, work_sec) if s is not None]
    return style, secs


# ---------------------------------------------------------------------------
# Step 3: assemble, verify, emit the training record.
# ---------------------------------------------------------------------------
def make_template_example(bank: Bank, base_seed: int, index: int, noise: str = "standard",
                          usage: collections.Counter | None = None, min_bank: int = MIN_BANK) -> tuple[dict | None, dict]:
    """One record.  ``usage`` (bank id -> times used so far in this tier) is shared across a build, so a
    record depends on the ones generated before it; ``build_templates`` is the unit of determinism."""
    usage = collections.Counter() if usage is None else usage
    # seed material is hashed so neighbouring indices are not correlated
    seed = int.from_bytes(hashlib.sha256(f"{GEN_VERSION}/{base_seed}/{index}".encode()).digest()[:8], "big")
    rng = random.Random(seed)
    fs = sample_fact_set(rng, negatable(bank, min_bank))
    target = sorted(f"{f['p']}|{f['n']}" for f in fs["facts"])
    real = Realiser(bank, fs, rng, usage, min_bank)
    real.run()
    info = {"unrealised": real.unrealised}
    if not any(e["facts"] for e, _ in real.chosen):
        return None, info | {"drop": "no_fact_realised"}
    keys = KeyGen()
    style, sections = layout(real, bank, rng, keys)
    ops = apply_noise(sections, bank, real.sex, real.used, rng, keys, PROFILES[noise], bool(fs["contradiction"]),
                      usage, MAX_REUSE)
    try:
        text, facts, uprov, glue, specs = assemble(sections, GLUE["line_separator"] if style == "lines" else
                                                   GLUE["sentence_separator"])
    except RenderError as ex:
        return None, info | {"drop": f"render:{ex}"}
    raw = text.encode("utf-8")
    if canonicalize(text) != text:
        return None, info | {"drop": "text_not_canonical"}
    for f in facts:
        if not verify_span(raw, f["byte_start"], f["byte_end"], f["quote"]):
            return None, info | {"drop": "span_check"}
    edited = [{"fact": i, "clean_quote": s.clean_quote} for i, s in specs.items() if s.clean_quote != facts[i]["quote"]]
    present = {f["predicate"] for f in facts if f["polarity"] == "present" and f["predicate"] != "unmapped"}
    post = naive_posterior(present)
    rec = {"text": text, "text_sha256": sha256_hex(raw), "canonicalizer": CANONICALIZER_ID, "facts": facts,
           "meta": {"archetype": fs["archetype"], "style": style, "contradiction": fs["contradiction"],
                    "naive_posterior": round(post, 4), "stratum": stratum(post), "n_facts": len(facts),
                    "seed": seed, "base_seed": base_seed, "index": index, "target": target,
                    "unrealised": real.unrealised, "noise": {"profile": noise, "ops": ops, "edited": edited}},
           "provenance": {"kind": "synthetic", "generator": GEN_VERSION, "seed": seed, "vocabulary_sha256": VOCAB_SHA,
                          "phrasebank_sha256": bank.sha256, "units": uprov, "glue": glue,
                          "license": "every sentence copied from a CC BY / CC BY-SA case report (bank entry "
                                     "sources name each one); glue: space and newline only; no model used"}}
    return rec, info


def build_templates(n: int, base_seed: int, bank: Bank | None = None, noise: str = "standard",
                    min_bank: int = MIN_BANK) -> tuple[list[dict], dict]:
    bank = bank or Bank.load()
    usage: collections.Counter = collections.Counter()
    out, seen, i = [], set(), 0
    drops: collections.Counter = collections.Counter()
    unreal: collections.Counter = collections.Counter()
    while len(out) < n and i < n * 3:
        rec, info = make_template_example(bank, base_seed, i, noise, usage, min_bank)
        i += 1
        unreal.update(u.split(":", 1)[-1] if u.startswith("age:") else u for u in info["unrealised"])
        if rec is None:
            drops[info["drop"]] += 1
            continue
        if rec["text_sha256"] in seen:
            drops["duplicate_text"] += 1
            continue
        seen.add(rec["text_sha256"])
        rec["id"] = f"synth-t-{len(out):05d}"
        rec["tier"] = "template"
        out.append(rec)
    thin = sorted(f"{p}|{pol}" for (p, pol), rows in bank.by_cell.items() if len(rows) < min_bank)
    return out, {"attempted": i, "kept": len(out), "dropped": dict(drops), "unrealised_by_cell": dict(sorted(unreal.items())),
                 "phrasebank_sha256": bank.sha256, "min_bank": min_bank, "max_reuse": MAX_REUSE,
                 "thin_cells_not_generated": thin, "max_reuse_seen": max(usage.values()) if usage else 0}


def write_records(path: Path, recs: list[dict]) -> str:
    blob = b"".join((json.dumps(r, ensure_ascii=False, sort_keys=True) + "\n").encode("utf-8") for r in recs)
    if path.suffix == ".gz":
        # mtime=0 and an empty stored filename: the gzip header would otherwise carry the
        # time and the output's name, and the compressed sha256 would depend on both.
        with open(path, "wb") as raw, gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as gz:
            gz.write(blob)
    else:
        path.write_bytes(blob)
    return sha256_hex(blob)


def read_records(path: Path) -> list[dict]:
    opener = gzip.open if path.suffix == ".gz" else open
    with opener(path, "rt", encoding="utf-8") as fh:
        return [json.loads(line) for line in fh if line.strip()]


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
    t.add_argument("--noise", default="standard", choices=sorted(PROFILES))
    t.add_argument("--min-bank", type=int, default=MIN_BANK, help="cells with fewer mined sentences are not generated")
    p = sub.add_parser("paraphrase")
    p.add_argument("--src", required=True)
    p.add_argument("--n", type=int, default=20)
    p.add_argument("--skip", type=int, default=0)
    p.add_argument("--max-facts", type=int, default=9)
    p.add_argument("--out", required=True)
    p.add_argument("--log", required=True)
    args = ap.parse_args()

    if args.cmd == "template":
        recs, st = build_templates(args.n, args.seed, noise=args.noise, min_bank=args.min_bank)
        write_records(Path(args.out), recs)
        print(json.dumps({k: v for k, v in st.items() if k != "unrealised_by_cell"}))
        if args.stats:
            Path(args.stats).write_text(json.dumps(st, indent=1))
        return

    from llm import TEACHERS, Teacher, runtime_versions

    srcs = read_records(Path(args.src))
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
