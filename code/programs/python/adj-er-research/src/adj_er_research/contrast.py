"""Second training curriculum for three failure families of the symptom reader.

Generate one clause for each target field and one unrelated clause. Reuse
a cue under different assertions so the noun alone cannot reveal polarity.
These synthetic examples never include held-out records as inputs.
"""

from random import Random

SEED = 619137
SIZE = 36_000
TARGETS = ("confusion:present", "dyspnea:uncertain", "sweating:present")
_CONFUSION = (
    "acute confusion",
    "recent disorientation",
    "new confusion",
    "sudden disorientation",
    "an acute change in orientation",
    "new loss of orientation",
    "mental confusion",
    "confusion of recent onset",
    "newly apparent disorientation",
    "a confused state",
)
_BREATH = (
    "respiratory distress",
    "breathlessness",
    "discomfort with breathing",
    "a breathing problem",
    "dyspnea",
    "respiratory difficulty",
    "trouble breathing",
    "a complaint of breathlessness",
    "shortness of breath",
    "difficulty taking a breath",
)
_SWEAT = (
    "breaking out in a sweat",
    "sweating through clothing",
    "heavy perspiration",
    "a sudden sweat",
    "breaking out in cold sweats",
    "an episode of sweating",
    "visible sweating",
    "beads of perspiration",
    "a burst of perspiration",
    "a drenching sweat",
)
_POSITIVE = (
    "Reports {}",
    "Witness describes {}",
    "Observed {} at check-in",
    "{} noted by companion",
    "{} per witness",
    "On arrival there is {}",
    "Staff observed {}",
    "Visitor confirms {} in patient",
)
_NEGATIVE = (
    "No report of {}",
    "Explicitly denies {}",
    "No evidence for {}",
    "Exam negative for {}",
    "{} ruled out",
    "Without any sign of {}",
)
_UNCERTAIN = (
    "Uncertain about {}",
    "Still uncertain regarding {}",
    "Possible {}, not yet confirmed",
    "{} could not be confirmed",
    "Unable to verify {}",
    "Questionable {}",
    "{} remains unconfirmed",
    "No clear history regarding {}",
)
_NOISE = (
    "Archived encounter lists {}",
    "Visitor describes their own {}",
    "Prior admission only: {}",
    "Remote history: {} last winter",
    "Family history: sibling with {}",
    "Printed screening prompt about {}",
)
_WRAPPERS = ("Report: ", "🗒 Intake → ", "Current note — ", "Triage: ", "Desk: ", "")
_SEPARATORS = (" | ", " · ", " / ", "\n• ", "\n", ";\n", " ; ")


def generate_contrasts(size=SIZE):
    """Two thirds of examples for each field target its previously weak assertion."""
    for index in range(size):
        rng = Random(SEED * 2**32 + index)
        clauses = []
        for label, cues in zip(TARGETS, (_CONFUSION, _BREATH, _SWEAT), strict=True):
            field, target = label.split(":")
            value = rng.choice(
                (target, target, "present", "absent", "uncertain", target)
            )
            frames = {
                "present": _POSITIVE,
                "absent": _NEGATIVE,
                "uncertain": _UNCERTAIN,
            }
            phrase = rng.choice(frames[value]).format(rng.choice(cues))
            clauses.append((phrase, (field, value)))
        clauses.append(
            (
                rng.choice(_NOISE).format(
                    rng.choice(rng.choice((_CONFUSION, _BREATH, _SWEAT)))
                ),
                None,
            )
        )
        rng.shuffle(clauses)
        raw = bytearray(rng.choice(_WRAPPERS).encode())
        facts = []
        for slot, (phrase, label) in enumerate(clauses):
            if slot:
                raw.extend(rng.choice(_SEPARATORS).encode())
            start = len(raw)
            raw.extend(phrase.encode())
            if label:
                facts.append(
                    {"field": label[0], "value": label[1], "span": [start, len(raw)]}
                )
        yield {
            "id": f"contrast-{index:06d}",
            "input": raw.decode(),
            "family": "symptom_contrast",
            "facts": sorted(facts, key=lambda fact: fact["field"]),
        }
