"""First medical schema: structured concepts plus a conservative lexical screen.

This screen only rejects obvious teacher/spec mismatches. Passing it produces
exploratory SILVER labels, never human-reviewed gold. The reader and data format
do not depend on this specialty-specific collection adapter.
"""
from __future__ import annotations

import re

import core
from .dataset import family_split

CATALOG = (
    ("allergy", "penicillin", r"\b(penicillin|pcn)\b"),
    ("condition", "pregnancy", r"\bpregnan"),
    ("condition", "qt_prolongation", r"\bqt\b"),
    ("condition", "renal_severe", r"\b(renal|kidney|esrd)\b"),
    ("condition", "hepatic_severe", r"\b(hepatic|liver)\b"),
    ("symptom", "chest_pain", r"\b(cp|chest pain)\b"),
    ("condition", "pneumonia", r"\b(pna|pneumonia)\b"),
    ("medication", "ceftriaxone", r"\b(ceftriaxone|ctx|rocephin)\b"),
)
STATES = (("fact", "affirmed", "certain"), ("fact", "denied", "certain"),
          ("uncertainty", "affirmed", "possible"), ("query", "unknown", "unknown"))
NEGATIVE = r"\b(no|denies|denied|without|negative|neg|absent|not)\b|\bnon[- ]"
POSSIBLE = r"\b(poss|possible|possibly|suspect|suspected|uncertain|maybe|probable|potential)\b|\br/o\b"
PAST = r"\b(hx|history|prior|previous|past|historical|historically|formerly|resolved)\b|\bh/o\b"
CURRENT = r"\b(current|currently|now|today|active|present)\b"
FAMILY = r"\b(mother|mom|maternal|mum)\b"


def specification(index: int, seed: int) -> dict:
    # Enumerate all 128 semantic combinations before repeating with a new style.
    slot = (index * 37 + seed) % (len(CATALOG) * len(STATES) * 4)
    predicate, value, _ = CATALOG[slot % len(CATALOG)]
    slot //= len(CATALOG)
    kind, polarity, certainty = STATES[slot % len(STATES)]
    slot //= len(STATES)
    item = {"kind": kind, "subject": ("patient", "mother")[slot % 2], "predicate": predicate,
            "value": value, "polarity": polarity, "certainty": certainty,
            "time": ("current", "historical")[(slot // 2) % 2]}
    family = core.digest(core.canonical(item))
    return {"id": f"clause-{seed}-{index}", "family": family, "split": family_split(family),
            "style": ("medical_shorthand", "patient_message", "dictated_note")[(index // 128) % 3],
            "items": [item]}


def screen(text: str, item: dict) -> list[str]:
    s = text.casefold()
    reasons = []
    pattern = next(pattern for pred, value, pattern in CATALOG if (pred, value) == (item["predicate"], item["value"]))
    if not re.search(pattern, s):
        reasons.append("concept alias absent")
    if item["value"] in ("renal_severe", "hepatic_severe") and not re.search(r"\b(severe|significant|esrd)\b", s):
        reasons.append("severity qualifier absent")
    if item["value"] == "qt_prolongation" and not re.search(r"prolong|long", s):
        reasons.append("QT prolongation qualifier absent")
    if item["predicate"] == "allergy" and not re.search(r"allerg|hypersensitiv", s):
        reasons.append("allergy qualifier absent")
    if (item["subject"] == "mother") != bool(re.search(FAMILY, s)):
        reasons.append("experiencer mismatch")
    if item["time"] == "historical" and not re.search(PAST, s):
        reasons.append("historical qualifier absent")
    if item["time"] == "current" and (re.search(PAST, s) or not re.search(CURRENT, s)):
        reasons.append("current qualifier absent or contradicted")
    if item["kind"] == "query":
        if "?" not in s:
            reasons.append("explicit question marker absent")
    elif "?" in s:
        reasons.append("unexpected question marker")
    if item["kind"] == "uncertainty":
        if not re.search(POSSIBLE, s) or re.search(NEGATIVE, s):
            reasons.append("possible affirmative finding not explicit")
    elif item["kind"] == "fact":
        if bool(re.search(NEGATIVE, s)) != (item["polarity"] == "denied") or re.search(POSSIBLE, s):
            reasons.append("assertion polarity/certainty mismatch")
    return reasons
