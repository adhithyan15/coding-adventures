"""A separate DEV stress set, never a final estimate of generalization.

Each synthetic author supplies different wording for a current observation,
a denial, an uncertain observation and an unrelated mention. A case may
include a companion clinical field from a small TRAIN-like inventory. Gold
evidence excludes the administrative speaker prefix and filing suffix.
"""

import json
from pathlib import Path
from random import Random

SEED = 557223
FIELDS = ("confusion", "dyspnea", "sweating")
VALUES = ("present", "absent", "uncertain", None)

# Each block has independent surface forms rather than a shared adjective
# dictionary. The last slot carries no finding for this patient.
AUTHORS = (
    (
        (
            "newly confused at reception",
            "no confusion today",
            "confused, perhaps",
            "his sister is confused",
        ),
        (
            "now short of breath",
            "no dyspnea here",
            "question of dyspnea",
            "old episode of dyspnea in college",
        ),
        (
            "sweat pooling at temples",
            "no sweat at present",
            "sweating not verified",
            "uncle had sweating last week",
        ),
    ),
    (
        (
            "acute disorientation at intake",
            "not disoriented",
            "possible confusion",
            "old note describes acute confusion",
        ),
        (
            "struggling for breath",
            "not short of breath",
            "not sure about shortness of breath",
            "relative describes own breathing trouble",
        ),
        (
            "marked diaphoresis",
            "denies sweating today",
            "possibly diaphoretic",
            "archive mentions marked diaphoresis",
        ),
    ),
    (
        (
            "confusion just began",
            "denies feeling confused",
            "uncertain mental status",
            "mother’s prior confusion",
        ),
        (
            "dyspneic at rest",
            "denies difficulty breathing",
            "breathing status unknown",
            "father has chronic dyspnea",
        ),
        (
            "diaphoretic at check-in",
            "not sweaty",
            "cannot confirm sweating",
            "wet sweatshirt in the bag",
        ),
    ),
    (
        (
            "new alteration in mental status",
            "negative for confusion",
            "unable to assess orientation",
            "family history of disorientation",
        ),
        (
            "breathless standing still",
            "breathing is easy",
            "SOB not confirmed today",
            "a form asking about SOB",
        ),
        (
            "breaking into cold sweats",
            "without diaphoresis",
            "unclear if perspiring",
            "prior visit for cold sweats",
        ),
    ),
    (
        (
            "patient seems confused now",
            "oriented and clear",
            "confusion status unknown",
            "historical confusion since resolved",
        ),
        (
            "dyspnea when walking",
            "no trouble breathing",
            "possible respiratory distress",
            "training exercise on respiratory distress",
        ),
        (
            "perspiring visibly",
            "perspiration absent",
            "sweats unconfirmed",
            "his companion is perspiring",
        ),
    ),
    (
        (
            "disoriented this morning",
            "no change in mental status",
            "orientation questionable",
            "visitor says she is confused",
        ),
        (
            "hard to catch a breath",
            "no breathlessness",
            "uncertain whether breathless",
            "her brother has shortness of breath",
        ),
        (
            "skin covered with sweat",
            "negative for sweating",
            "question of diaphoresis",
            "sweat from an old workout recorded in diary",
        ),
    ),
    (
        (
            "new muddled thinking",
            "without any confusion",
            "may be disoriented",
            "childhood confusion recorded in old chart",
        ),
        (
            "reports air hunger",
            "shortness of breath denied",
            "breathing complaint unverified",
            "past complaints of air hunger",
        ),
        (
            "now drenched in perspiration",
            "not perspiring",
            "sweating is questionable",
            "a poster warns about sweating",
        ),
    ),
    (
        (
            "abrupt mental status change",
            "confusion specifically denied",
            "possible disorientation",
            "sibling confused about directions",
        ),
        (
            "breathlessness today",
            "denies any dyspnea",
            "dyspnea status in doubt",
            "another patient with dyspnea",
        ),
        (
            "sweating quite a bit",
            "no signs of diaphoresis",
            "perspiration uncertain",
            "a history of diaphoresis years ago",
        ),
    ),
)
# Opaque note layouts, independent of field, polarity and label.
LAYOUTS = (
    ("", ""),
    ("Pt> ", ""),
    ("At desk: ", ""),
    ("", " [current entry]"),
    ("Handoff → ", ""),
    ("", " (intake)"),
)
SUPPORT = (
    ("capillary glucose marked low", "glucose", "low"),
    ("chest pressure right now", "chest_pressure", "present"),
    ("new weakness on one side", "unilateral_weakness", "present"),
    ("paperwork complete", None, None),
)


def generate_stress():
    rng = Random(SEED)
    for author, phrases in enumerate(AUTHORS):
        for group, field in enumerate(FIELDS):
            for assertion, value in enumerate(VALUES):
                phrase = phrases[group][assertion]
                for variant, (left, right) in enumerate(LAYOUTS):
                    raw = bytearray(
                        rng.choice(("🧾 Intake: ", "", "ED arrival → ")).encode()
                    )
                    facts = []
                    support, key, status = rng.choice(SUPPORT)
                    pieces = [
                        (left, phrase, right, field, value),
                        ("", support, "", key, status),
                    ]
                    rng.shuffle(pieces)
                    for j, (prefix, content, suffix, f, v) in enumerate(pieces):
                        if j:
                            raw.extend(rng.choice((" | ", " · ", "\n• ")).encode())
                        raw.extend(prefix.encode())
                        i = len(raw)
                        raw.extend(content.encode())
                        if v:
                            facts.append(
                                {"field": f, "value": v, "span": [i, len(raw)]}
                            )
                        raw.extend(suffix.encode())
                    yield {
                        "id": f"dev-stress-{author}-{group}-{assertion}-{variant}",
                        "family": f"author-{author}",
                        "input": raw.decode(),
                        "facts": sorted(facts, key=lambda f: f["field"]),
                    }


if __name__ == "__main__":
    import sys

    Path(sys.argv[1]).write_bytes(
        b"".join(
            (json.dumps(r, ensure_ascii=False, sort_keys=True) + "\n").encode()
            for r in generate_stress()
        )
    )
