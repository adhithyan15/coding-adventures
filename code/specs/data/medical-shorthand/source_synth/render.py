"""Meaning-first rendering with explicit source roles and split ancestry.

Licensed sources supply linguistic cues and record shapes. They never certify
the invented patient's findings. Each rendered clause owns an intended frame
and an exact byte interval. A clinical contradiction is retained as two frames.
"""
from __future__ import annotations

import json
import random
import re

import core
from pointer.contract import ATTRIBUTES, checked_record
from synthetic_reader import data as legacy
from mycin_session.domain import validate_catalog_bindings

FAMILIES = {
    "train": ["{s} {t}: {p}", "{t}, {s}: {p}", "HPI: {s} {t}, {p}", "ROS for {s}, {t}: {p}",
              "{s} ({t}) - {p}", "Findings in {s} {t}: {p}", "Note for {s}: {p} ({t})",
              "Reported in {s}, {t}: {p}", "{s}, {t}, has the following: {p}",
              "On review for {s}, {t}: {p}", "{s} reports {t}: {p}", "{s}'s chart ({t}): {p}"],
    "dev": ["Reviewing {s} [{t}]: {p}", "{t} findings for {s} -> {p}",
            "In {s} the recorded finding is {p} ({t})"],
    "test": ["Clinical entry ({s}, {t}): {p}", "Regarding {s} at {t}: {p}",
             "{p} -- documented for {s}, {t}"],
}
STATES = legacy.STATES


def profile(read_basis):
    registry = json.loads(read_basis("registry.json"))
    if registry.get("format") != "source_synth_basis_v1" or len(registry.get("sources", [])) != 14:
        raise core.Invalid("unsupported source basis")
    ids = set()
    for source in registry["sources"]:
        if source["id"] in ids:
            raise core.Invalid("duplicate language source")
        ids.add(source["id"])
        for key in ("snapshot", "license_snapshot"):
            if key not in source:
                continue
            record = source[key]
            raw = read_basis(record["file"])
            if len(raw) != record["bytes"] or core.digest(raw) != record["sha256"]:
                raise core.Invalid("language source snapshot changed")
        if source["id"].startswith("PMC"):
            authority = source["attribution_and_license"]["source"]
            if (source["original_split"] != "train" or authority["original_split"] != "train"
                    or source["snapshot"]["sha256"] != authority["canonical_text_sha256"]
                    or not re.fullmatch(r"https?://creativecommons\.org/licenses/by/(?:2\.0|2\.5|3\.0|4\.0)/?", source["license_url"])):
                raise core.Invalid("article is not approved licensed training material")
        elif (source["id"], source.get("license")) not in {("medspacy", "MIT"), ("synthea", "Apache-2.0")}:
            raise core.Invalid("unsupported language source/license")
    for anchor in registry["observed_style_anchors"]:
        source = next(s for s in registry["sources"] if s["id"] == anchor["source"])
        raw = read_basis(source["snapshot"]["file"])
        if raw[anchor["start"]:anchor["end"]].decode() != anchor["quote"] or core.digest(raw) != anchor["snapshot"]:
            raise core.Invalid("observed style quote does not round trip")
    rules = json.loads(read_basis("medspacy.txt"))["context_rules"]
    required = {"no": "NEGATED_EXISTENCE", "negative for": "NEGATED_EXISTENCE", "without": "NEGATED_EXISTENCE",
                "absence of": "NEGATED_EXISTENCE", "possible": "POSSIBLE_EXISTENCE",
                "suspicious for": "POSSIBLE_EXISTENCE", "suggestive of": "POSSIBLE_EXISTENCE",
                "worrisome for": "POSSIBLE_EXISTENCE", "h/o": "HISTORICAL"}
    for cue, category in required.items():
        if not any(r["literal"] == cue and r["category"] == category and r["direction"] == "FORWARD" for r in rules):
            raise core.Invalid("selected context cue absent from source")
    return {"basis_sha256": core.digest(read_basis("registry.json")),
            "negations": ["no", "negative for", "without", "absence of", "denies", "no evidence of"],
            "possibilities": ["possible", "suspicious for", "suggestive of", "worrisome for", "maybe", "uncertain"],
            "source_roles": "context cues and formatting, never verification of synthetic patient facts"}


def semantic_split(items):
    # Sort and deduplicate meaning, so reordering/paraphrasing a scenario cannot
    # place its derivatives in another partition of this corpus.
    meaning = sorted({tuple(item[k] for k in ATTRIBUTES) for item in items})
    number = int(core.digest(core.canonical(meaning))[:8], 16) % 100
    return "train" if number < 80 else "dev" if number < 90 else "test"


def make_item(concept, rng):
    kind, polarity, certainty = rng.choice(STATES)
    return {"kind": kind, "subject": rng.choice(("patient", "patient", "mother", "father")),
            "predicate": concept["predicate"], "value": concept["value"], "polarity": polarity,
            "certainty": certainty, "time": rng.choice(("current", "current", "historical"))}


def record(catalog, cues, split, index, seed, context=128):
    if split not in FAMILIES or type(index) is not int or index < 0 or type(seed) is not int or context != 128:
        raise core.Invalid("invalid source-informed record selection")
    rng = random.Random(f"source-synthetic-v1:{seed}:{split}:{index}")
    if index % 4 == 0:
        # Rehearse old shorthand while preserving its original origin records.
        result = legacy.record(catalog, split, index, seed, context)
        result.update(id=f"source-{split}-{seed}-{index}", generator="legacy_rehearsal_v1",
                      basis_sha256=cues["basis_sha256"])
        return result
    concept = rng.choice(catalog["concepts"])
    items = [make_item(concept, rng)]
    contrast = index % 5 == 0
    if contrast:
        second = dict(items[0])
        axis = rng.choice(("subject", "time", "polarity"))
        if axis == "subject":
            second[axis] = "mother" if second[axis] == "patient" else "patient"
        elif axis == "time":
            second[axis] = "historical" if second[axis] == "current" else "current"
        else:
            second.update(kind="fact", certainty="certain", polarity="denied" if second["polarity"] == "affirmed" else "affirmed")
        items.append(second)
    else:
        for _ in range(rng.randrange(3)):
            items.append(make_item(rng.choice(catalog["concepts"]), rng))
    text, emitted, origins = "", [], []
    for intended in items:
        selected = next(c for c in catalog["concepts"] if c["value"] == intended["value"])
        alias = rng.choice(selected["aliases"])
        kind = intended["kind"]
        if kind == "query":
            phrase = rng.choice((alias + "?", "Is there " + alias + "?", "Any " + alias + "?"))
        elif kind == "uncertainty":
            phrase = rng.choice(cues["possibilities"]) + " " + alias
        elif intended["polarity"] == "denied":
            phrase = rng.choice(cues["negations"]) + " " + alias
        else:
            phrase = rng.choice(("", "reports ", "noted: ", "finding: ")) + alias
        subject = rng.choice({"patient": ["patient", "pt", "the patient", "self"],
                              "mother": ["mother", "the patient's mother", "mom"],
                              "father": ["father", "the patient's father", "dad"]}[intended["subject"]])
        when = rng.choice(["now", "today", "currently", "this visit"] if intended["time"] == "current"
                          else ["previously", "last year", "in the past", "prior visit"])
        family = rng.randrange(len(FAMILIES[split]))
        rendered = FAMILIES[split][family].format(s=subject, t=when, p=phrase)
        separator = rng.choice(("; ", "\n", " | ", "\t")) if text else ""
        start = len((text + separator).encode())
        if start + len(rendered.encode()) > context:
            continue
        text += separator + rendered
        emitted.append({**intended, "start": start, "end": len(text.encode())})
        origins.append({"family": f"source_{split}_{family}", "basis_sha256": cues["basis_sha256"],
                        "role": "assistant intended frame; sources inform language only"})
    if not emitted:
        raise core.Invalid("no source-informed clause fits context")
    result = {"id": f"source-{split}-{seed}-{index}", "text": text, "items": emitted,
              "split": split, "tier": legacy.TIER, "origins": origins,
              "generator": "source_grammar_v1", "basis_sha256": cues["basis_sha256"],
              "contrast_requested": contrast, "contrast_emitted": contrast and len(emitted) == 2}
    checked_record(result)
    return result


def validate_inputs(catalog, cues):
    validate_catalog_bindings(catalog)
    if not isinstance(cues.get("basis_sha256"), str) or len(cues["basis_sha256"]) != 64:
        raise core.Invalid("missing source basis identity")
