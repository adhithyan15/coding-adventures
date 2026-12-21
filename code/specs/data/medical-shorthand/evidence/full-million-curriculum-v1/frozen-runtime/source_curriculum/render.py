"""Meaning-first hard examples; bytes are evidence, intended labels are not gold.

Each clause carries its own person/time qualifiers. Repeating a concept with a
different question/assertion state or person makes dropping the second clause
costly. New held-out layouts are fixed here before final evaluation is read.
The medical catalog supplies concepts; this module invents no clinical rules.
"""
import random

import core
from pointer.contract import checked_record

LAYOUTS = {
    "train": ("{s} {t}: {p}", "{p} -- documented for {s}, {t}",
              "{s} ({t}): {p}", "HPI {s}, {t}: {p}", "{t} / {s} / {p}",
              "For {s}, {t}: {p}", "{p} [{s}; {t}]", "{s}: {p} ({t})"),
    "dev": ("{s} | time={t} | {p}", "Chart of {s}: {p}; timing: {t}"),
    "test": ("At {t}, for {s} -> {p}", "{p} / person: {s} / time: {t}"),
}
SUBJECTS = {"patient": ("pt", "patient", "self"), "mother": ("mom", "mother"), "father": ("dad", "father")}
TIMES = {"current": ("now", "today", "currently"), "historical": ("prior", "previously", "last year")}
AXES = ("question", "uncertainty", "negative_result", "scope_time", "multi_clause", "canonical")


def intended(concept, rng, axis, *, subject=None):
    value = concept["value"]
    person = subject or rng.choice(("patient", "patient", "mother", "father"))
    when = rng.choice(("current", "historical"))
    if "age_band" in value:
        # Newborn/infant parents were mechanically possible in the old corpus.
        # Keep age statements out of this error curriculum's ambiguity surface.
        person, when, axis = "patient", "current", "canonical"
    if value.endswith("_requested") or axis == "question":
        kind, polarity, certainty = "query", "unknown", "unknown"
    elif value.endswith("_unavailable"):
        kind, polarity, certainty = "fact", "affirmed", "certain"
    elif axis == "uncertainty":
        kind, polarity, certainty = "uncertainty", "affirmed", "possible"
    else:
        kind, polarity, certainty = "fact", "affirmed", "certain"
        negative_value = value.endswith(("_negative", "_absent", "_none_seen", "_normal"))
        if axis == "negative_result" and not negative_value:
            polarity = "denied"
    return {"kind": kind, "subject": person, "predicate": concept["predicate"], "value": value,
            "polarity": polarity, "certainty": certainty, "time": when}


def phrase(alias, item, rng):
    if item["kind"] == "query":
        return rng.choice((alias + "?", "Any " + alias + "?", "Is " + alias + " reported?", "Was " + alias + " found?"))
    if item["kind"] == "uncertainty":
        return rng.choice(("suggestive of ", "possible ", "suspicious for ", "uncertain ", "r/o ", "cannot exclude ")) + alias
    if item["polarity"] == "denied":
        return rng.choice(("no evidence of ", "negative for ", "without ", "no ")) + alias
    return rng.choice(("", "observed: ", "reported: ", "finding: ")) + alias


def record(catalog, split, index, seed):
    if split not in LAYOUTS or type(index) is not int or index < 0 or type(seed) is not int or not 0 <= seed < 2**31:
        raise core.Invalid("invalid curriculum rendering request")
    rng = random.Random(f"target-curriculum-v1:{seed}:{split}:{index}")
    axis = AXES[index % len(AXES)]
    concepts = [c for c in catalog["concepts"] if "age_band" not in c["value"]]
    if not concepts:
        raise core.Invalid("curriculum needs non-age concepts")
    concept = rng.choice(concepts)
    first = intended(concept, rng, axis)
    chosen = [(concept, first)]
    # Half the notes attempt a contrast with the SAME concept. Others rehearse
    # different concepts. A whole clause either fits or stays out; no clipping.
    for n in range(1, rng.choice((2, 2, 3))):
        other = concept if index % 2 == 0 else rng.choice(concepts)
        state = rng.choice(AXES[:4])
        item = intended(other, rng, state)
        if index % 2 == 0:
            if axis == "scope_time":
                item = {**first, "subject": "mother" if first["subject"] == "patient" else "patient",
                        "time": "historical" if first["time"] == "current" else "current"}
            elif n == 1:
                item = intended(other, rng, "uncertainty" if first["kind"] == "query" else "question")
        chosen.append((other, item))
    text, items, families = "", [], []
    for concept, item in chosen:
        alias = rng.choice(concept["aliases"])
        family = rng.randrange(len(LAYOUTS[split]))
        clause = LAYOUTS[split][family].format(s=rng.choice(SUBJECTS[item["subject"]]),
                    t=rng.choice(TIMES[item["time"]]), p=phrase(alias, item, rng))
        separator = rng.choice(("; ", "\n", " | ", "\t")) if text else ""
        start = len((text + separator).encode())
        if start + len(clause.encode()) > 128:
            continue
        text += separator + clause
        items.append({**item, "start": start, "end": len(text.encode())})
        families.append(f"target_{split}_{family}")
    if not items:
        raise core.Invalid("no targeted clause fits")
    row = {"id": f"target-{split}-{seed}-{index}", "text": text, "items": items, "split": split,
           "tier": "assistant_synthetic_unreviewed", "generator": "target_curriculum_v1", "axis": axis,
           "families": families, "clinical_validation": False}
    checked_record(row)
    return row
