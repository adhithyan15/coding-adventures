"""Training-only synthetic encounters targeted at aggregate DEV failure counts.

Every block includes a matched three-way contrast. The same two cue phrases
appear with affirmative, negative and uncertain wording, amid identical
distractors. Other strata exercise mixed fields and unannotated lookalikes.
The schedule and vocabulary are fixed independently of reader scores.
"""

from __future__ import annotations

from collections.abc import Iterator
from random import Random

SEED = 731_941
DEFAULT_SIZE = 36_000

# Noun phrases can follow all three kinds of assertion. Qualifiers referring
# to the present visit stay inside the annotated evidence clause.
_CUES = {
    "confusion": (
        "acute change in mental status",
        "confusion",
        "disorientation",
        "new trouble with orientation",
        "altered mentation",
        "new confused behavior",
        "a change from usual mental status",
    ),
    "dyspnea": (
        "shortness of breath",
        "breathlessness",
        "dyspnea",
        "labored breathing",
        "trouble catching breath",
        "difficulty breathing",
        "SOB",
    ),
    "chest_pressure": (
        "pressure behind the breastbone",
        "a squeezing feeling in the chest",
        "chest heaviness",
        "tightness in the chest",
        "substernal pressure",
        "mid-chest constriction",
        "a heavy sensation in the chest",
    ),
    "sweating": (
        "sweating",
        "visible perspiration",
        "diaphoresis",
        "cold sweats",
        "heavy sweating",
        "a clammy sweat",
        "excess perspiration",
    ),
    "speech_change": (
        "a change in speech",
        "new trouble finding words",
        "altered articulation",
        "new slurring of speech",
        "a change in language fluency",
        "new dysarthria",
    ),
    "unilateral_weakness": (
        "unilateral arm weakness",
        "reduced power on one side",
        "left-sided weakness",
        "isolated right leg weakness",
        "loss of strength on the right",
    ),
    "sudden_onset": (
        "a sudden start to symptoms",
        "an abrupt onset",
        "a rapid all-at-once change",
        "a sudden beginning",
        "instantaneous onset",
    ),
}
_ASSERTIONS = (
    (
        "Observed {}",
        "Current finding of {}",
        "{} is present",
        "Arrival report notes {}",
        "Witness describes {}",
        "Positive for {}",
        "Confirmed {}",
        "Exam shows {}",
    ),
    (
        "No evidence of {}",
        "Negative for {}",
        "{} is absent",
        "Patient denies {}",
        "Without {}",
        "No sign of {}",
        "History negative for {}",
        "Specifically denies {}",
    ),
    (
        "Possible {}",
        "Not clear whether there is {}",
        "{} remains uncertain",
        "Cannot confirm {}",
        "Question of {}",
        "Unable to assess for {}",
        "{} not established",
        "Unsure about {}",
    ),
)
# These fields require individual predicates. In particular, unknown time
# and a tentative time are distinct, and "not low" is a glucose value.
_MEASURE = {
    "glucose": (
        (
            "blood glucose",
            "capillary sugar",
            "fingerstick glucose",
            "POC glucose",
            "BGL",
        ),
        (
            (
                "{} flagged below range",
                "low {} on the meter",
                "{} 54 mg/dL, low",
                "{} confirmed low",
            ),
            (
                "{} in normal range",
                "{} 112 mg/dL, not low",
                "{} not below range",
                "normal {} reading",
            ),
            (
                "{} still pending",
                "unable to verify {} value",
                "no usable {} result",
                "uncertain {} reading",
                "awaiting {} report",
            ),
        ),
    ),
    "ecg": (
        ("ECG", "12-lead tracing", "EKG", "electrocardiogram"),
        (
            (
                "{} flagged as concerning",
                "worrisome changes on {}",
                "{} read as concerning",
            ),
            (
                "{} read as reassuring",
                "no concerning changes on {}",
                "{} reported as nonconcerning",
            ),
            (
                "{} review still pending",
                "unclear {} interpretation",
                "{} too noisy to interpret",
            ),
        ),
    ),
    "last_known_well": (
        ("LKW", "last known well", "last time at baseline", "last seen well"),
        (
            (
                "{} confirmed at 10:24",
                "witness confirms {} at 14:08",
                "{} recorded as 17:32",
            ),
            (
                "no time established for {}",
                "{} could not be determined",
                "no record of {}",
                "{} time unavailable",
            ),
            (
                "{} tentatively placed at 19:15",
                "uncertain estimate for {} near 07:55",
                "{} perhaps around 12:30",
            ),
        ),
    ),
}
_VALUES = {
    "glucose": ("low", "not_low", "uncertain"),
    "ecg": ("concerning", "nonconcerning", "uncertain"),
}
_FIELDS = (*_CUES, *_MEASURE)
_FOCUS = (
    "confusion",
    "dyspnea",
    "chest_pressure",
    "sweating",
    "speech_change",
    "last_known_well",
    "glucose",
)
_CONTEXT = ("", "", "", "At arrival, ", "Today, ", "Current episode, ", "Per intake, ")
_HISTORY = (
    "Family history: mother’s record says {}",
    "Prior admission only — {}",
    "Old chart: {} (resolved last year)",
    "Visitor's own symptoms: {}",
    "Remote history: {} during a previous illness",
    "Sibling's record lists {}",
)
_NOISE = (
    "Bag left with visitor",
    "Contact details updated",
    "Interpreter present",
    "Arrived with neighbor",
    "Registration complete",
    "Transfer sheet attached",
    "Wearing a blue jacket",
    "Companion at bedside",
)
_HEADERS = (
    "",
    "Intake desk: ",
    "✎ Initial note → ",
    "🚪 Reception: ",
    "ED arrival — ",
    "Handover (arrival): ",
    "📝 Current visit: ",
    "Triage summary → ",
)
_SEPARATORS = (" | ", " / ", " ; ", " · ", ";\n", "\n— ", "\n→ ", "\n• ", "\r\n")
_FAMILIES = (
    "paired_positive",
    "paired_negative",
    "paired_uncertain",
    "negative_review",
    "ambiguous_multisignal",
    "chest_cluster",
    "mixed_pathways",
    "language_and_time",
    "glucose_and_mentation",
    "attribution",
    "distractor_only",
    "cross_task",
)


def _claim(rng, field, polarity):
    if field in _MEASURE:
        nouns, patterns = _MEASURE[field]
    else:
        nouns, patterns = _CUES[field], _ASSERTIONS
    # One draw for the cue and one for the frame, even when pattern counts
    # differ. Thus polarity cannot perturb subsequent paired layout choices.
    cue = rng.choice(nouns)
    frames = patterns[polarity]
    phrase = frames[int(rng.random() * len(frames))].format(cue)
    value = _VALUES.get(field, ("present", "absent", "uncertain"))[polarity]
    return phrase, (field, value)


def _plan(rng, slot):
    if slot < 3:
        return [(field, slot) for field in rng.sample(_FOCUS, 2)]
    if slot == 3:
        return [(field, 1) for field in rng.sample(_FIELDS, rng.choice((4, 5, 10)))]
    if slot == 4:
        return [(field, 2) for field in rng.sample(_FOCUS, 5)]
    if slot == 5:
        return [
            ("chest_pressure", 0),
            ("dyspnea", rng.choice((0, 1, 2))),
            ("sweating", 0),
            ("ecg", rng.randrange(3)),
        ]
    if slot == 6:
        return [
            ("chest_pressure", 0),
            ("confusion", 0),
            ("sweating", 0),
            ("glucose", rng.randrange(3)),
            ("dyspnea", rng.choice((1, 2))),
        ]
    if slot == 7:
        return [
            ("speech_change", rng.choice((0, 2, 2))),
            ("last_known_well", 1),
            ("unilateral_weakness", rng.randrange(3)),
            ("sudden_onset", rng.randrange(3)),
        ]
    if slot == 8:
        return [
            ("glucose", rng.choice((0, 2))),
            ("confusion", rng.choice((0, 0, 2))),
            ("sweating", rng.randrange(3)),
        ]
    if slot == 9:
        return [(rng.choice(_FOCUS), rng.choice((1, 2)))]
    if slot == 10:
        return []
    return [(field, rng.randrange(3)) for field in rng.sample(_FIELDS, 4)]


def _record(index):
    block, slot = divmod(index, len(_FAMILIES))
    # The first three rows share the same RNG stream; other rows are independent.
    rng = Random((SEED << 32) + block * len(_FAMILIES) + (0 if slot < 3 else slot))
    plan = _plan(rng, slot)
    clauses = []
    for field, polarity in plan:
        phrase, label = _claim(rng, field, polarity)
        clauses.append((rng.choice(_CONTEXT) + phrase, label))

    # Put identical lexical material outside the current encounter. In the
    # attribution task the out-of-scope claim concerns the same field.
    if slot == 9:
        fields = [plan[0][0]]
    elif slot == 10:
        fields = rng.sample(_FIELDS, 3)
    elif slot < 3 or rng.random() < 0.4:
        fields = [rng.choice(_FIELDS)]
    else:
        fields = []
    for field in fields:
        history, _ = _claim(rng, field, 0)
        clauses.append((rng.choice(_HISTORY).format(history), None))
    if rng.random() < 0.3:
        clauses.append((rng.choice(_NOISE), None))

    rng.shuffle(clauses)
    raw = bytearray(rng.choice(_HEADERS).encode())
    separator = rng.choice(_SEPARATORS).encode()
    facts = []
    for i, (phrase, label) in enumerate(clauses):
        if i:
            raw.extend(separator)
        if rng.random() < 0.15:
            raw.extend(b"Pt> ")
        start = len(raw)
        raw.extend(phrase.encode())
        if label:
            field, value = label
            facts.append({"field": field, "value": value, "span": [start, len(raw)]})
    return {
        "id": f"curriculum-{index:06d}",
        "family": "curriculum_" + _FAMILIES[slot],
        "input": raw.decode(),
        "facts": sorted(facts, key=lambda fact: fact["field"]),
    }


def generate_training(size: int = DEFAULT_SIZE) -> Iterator[dict]:
    """Return only additional TRAIN rows. The size never changes earlier rows."""
    if isinstance(size, bool) or not isinstance(size, int) or size < 0:
        raise ValueError("size must be a nonnegative integer")
    return (_record(index) for index in range(size))
