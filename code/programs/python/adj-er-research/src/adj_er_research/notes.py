"""Deterministic synthetic emergency-room triage notes for span extraction.

The module generates records lazily; importing it never writes a dataset.
Gold spans are half-open UTF-8 byte offsets into ``input``.
Notes are short clause segments separated by `` / ``, `` | ``, ``;\n``,
`` ; ``, newline bullets/arrows, or middle dots. Prefixes are fixed wrappers
at the beginning of the note. A gold span covers one complete evidence phrase
inside one segment and excludes its separator and any wrapper/prefix.
"""

from __future__ import annotations

import random
from collections.abc import Iterable

DEFAULT_SIZES = {"train": 48_000, "dev": 4_000, "test": 8_000}
FIELD_GROUPS = {
    "symptom": ("chest_pressure", "dyspnea", "confusion", "sweating"),
    "neuro": ("unilateral_weakness", "speech_change"),
    "measurement": ("glucose", "ecg"),
    "timeline": ("sudden_onset", "last_known_well"),
}

# Each scenario describes one coherent, deliberately synthetic triage track.
# Wording is partitioned by split so held-out sets exercise unseen layouts.
_FIELDS = {
    "chest_pressure": {
        "present": (
            "pressure across chest",
            "chest feels tight",
            "central chest heaviness",
        ),
        "absent": (
            "denies chest pressure",
            "no chest tightness",
            "chest pain/pressure absent",
        ),
        "uncertain": (
            "chest pressure unclear",
            "? chest heaviness",
            "unable to confirm chest pressure",
        ),
    },
    "dyspnea": {
        "present": ("short of breath", "breathing feels difficult", "dyspnea reported"),
        "absent": ("denies shortness of breath", "breathing comfortable", "no dyspnea"),
        "uncertain": ("SOB status unclear", "? dyspnea", "unable to assess breathing"),
    },
    "confusion": {
        "present": (
            "new confusion",
            "confused at triage",
            "mental status newly altered",
        ),
        "absent": (
            "oriented, no confusion",
            "denies confusion",
            "mental status at baseline",
        ),
        "uncertain": (
            "confusion uncertain",
            "? mental status change",
            "baseline unclear for confusion",
        ),
    },
    "sweating": {
        "present": ("clammy and sweating", "diaphoretic on arrival", "sweating noted"),
        "absent": ("skin dry, no sweating", "denies diaphoresis", "not diaphoretic"),
        "uncertain": (
            "sweating status unclear",
            "? diaphoresis",
            "unable to verify sweating",
        ),
    },
    "unilateral_weakness": {
        "present": (
            "right arm weak",
            "one-sided weakness on left",
            "unilateral leg weakness",
        ),
        "absent": (
            "no one-sided weakness",
            "strength symmetric",
            "denies unilateral weakness",
        ),
        "uncertain": (
            "side of weakness unclear",
            "? unilateral weakness",
            "unable to assess one-sided strength",
        ),
    },
    "speech_change": {
        "present": (
            "speech newly slurred",
            "word-finding change reported",
            "speech sounds different today",
        ),
        "absent": (
            "speech clear, unchanged",
            "denies speech change",
            "no new language difficulty",
        ),
        "uncertain": (
            "speech change uncertain",
            "? speech",
            "unable to establish speech baseline",
        ),
    },
    "glucose": {
        "low": (
            "glucose 52 mg/dL, low",
            "fingerstick 48 mg/dL (below range)",
            "BGL 55 mg/dL flagged low",
        ),
        "not_low": (
            "glucose 118 mg/dL, not low",
            "fingerstick 104 mg/dL (not low)",
            "BGL 132 mg/dL, within range",
        ),
        "uncertain": (
            "glucose result pending",
            "? BGL; no reading available",
            "glucose value unavailable and uncertain",
        ),
    },
    "ecg": {
        "concerning": (
            "ECG with concerning ST changes",
            "12-lead concerning for ischemia",
            "ECG flagged abnormal and concerning",
        ),
        "nonconcerning": (
            "ECG without acute concern",
            "12-lead nonconcerning",
            "ECG reviewed, no concerning change",
        ),
        "uncertain": (
            "ECG interpretation pending",
            "? ECG; tracing unclear",
            "ECG not yet readable",
        ),
    },
    "sudden_onset": {
        "present": (
            "symptoms began suddenly",
            "abrupt onset witnessed",
            "sudden change started today",
        ),
        "absent": ("no sudden onset", "gradual onset over days", "symptoms not abrupt"),
        "uncertain": (
            "onset timing uncertain",
            "? sudden onset",
            "unable to clarify onset pattern",
        ),
    },
    "last_known_well": {
        "present": (
            "last known well 14:20",
            "LKW at 09:10 today",
            "last at baseline around 18:45",
        ),
        "absent": (
            "last known well time unknown",
            "no reliable LKW available",
            "LKW not established",
        ),
        "uncertain": (
            "possible LKW near 07:30",
            "LKW approx 11:00, uncertain",
            "family unsure of last known well time",
        ),
    },
}

# Independently authored held-out phrase sets: no training phrase is reused.
_HELDOUT_FIELDS = {
    "dev": {
        "chest_pressure": {
            "present": (
                "substernal squeezing endorsed",
                "tight sensation behind sternum",
            ),
            "absent": (
                "denies substernal discomfort",
                "no squeezing sensation in chest",
            ),
            "uncertain": (
                "chest sensation poorly characterized",
                "unclear whether pressure is present",
            ),
        },
        "dyspnea": {
            "present": ("breathlessness reported", "difficulty catching breath"),
            "absent": (
                "breathing easy per patient",
                "no breathing difficulty endorsed",
            ),
            "uncertain": (
                "breathing complaint not confirmed",
                "uncertain respiratory discomfort",
            ),
        },
        "confusion": {
            "present": ("new disorientation observed", "acute confusion per companion"),
            "absent": ("oriented at usual baseline", "no acute disorientation noted"),
            "uncertain": (
                "baseline mentation unclear",
                "possible confusion not verified",
            ),
        },
        "sweating": {
            "present": (
                "perspiration visible on arrival",
                "reports breaking into a sweat",
            ),
            "absent": ("skin dry without perspiration", "denies becoming sweaty"),
            "uncertain": ("sweating history unclear", "unable to assess perspiration"),
        },
        "unilateral_weakness": {
            "present": ("right-sided power reduced", "left arm weaker than right"),
            "absent": (
                "limb strength equal bilaterally",
                "no focal motor deficit reported",
            ),
            "uncertain": (
                "laterality of weakness unknown",
                "focal strength change not established",
            ),
        },
        "speech_change": {
            "present": ("new dysarthria reported", "difficulty forming words today"),
            "absent": (
                "articulation unchanged",
                "no new language difficulty per patient",
            ),
            "uncertain": (
                "speech baseline unavailable",
                "possible language change unconfirmed",
            ),
        },
        "glucose": {
            "low": (
                "capillary glucose 49 mg/dL, below range",
                "POC sugar 57 mg/dL flagged low",
            ),
            "not_low": (
                "serum glucose 121 mg/dL within range",
                "fingerstick 109 mg/dL, not low",
            ),
            "uncertain": (
                "POC glucose result pending",
                "no confirmed blood sugar reading",
            ),
        },
        "ecg": {
            "concerning": (
                "tracing raises concern for ischemia",
                "ECG shows new ST elevation",
            ),
            "nonconcerning": (
                "12-lead without acute ischemic pattern",
                "ECG read as stable without acute change",
            ),
            "uncertain": (
                "electrocardiogram awaits interpretation",
                "tracing quality limits ECG review",
            ),
        },
        "sudden_onset": {
            "present": (
                "change came on all at once",
                "abrupt symptoms witnessed by family",
            ),
            "absent": (
                "symptoms developed gradually over days",
                "no abrupt beginning described",
            ),
            "uncertain": (
                "start time cannot be clarified",
                "abrupt versus gradual onset unknown",
            ),
        },
        "last_known_well": {
            "present": (
                "known normal through 13:05",
                "last baseline interaction at 08:40",
            ),
            "absent": (
                "no confirmed time last normal",
                "unable to obtain baseline time",
            ),
            "uncertain": (
                "relative estimates last normal near noon",
                "family unsure, perhaps baseline at 21:00",
            ),
        },
    },
    "test": {
        "chest_pressure": {
            "present": (
                "c/o substernal tightness",
                "reports squeezing chest sensation",
            ),
            "absent": ("denies chest heaviness", "no pressure-like discomfort per pt"),
            "uncertain": (
                "? chest discomfort, details unclear",
                "unable to clarify chest tightness",
            ),
        },
        "dyspnea": {
            "present": ("SOB began this afternoon", "c/o air hunger"),
            "absent": ("denies SOB at rest", "breathing easy, no DOE reported"),
            "uncertain": ("SOB status ?", "cannot confirm breathing difficulty"),
        },
        "confusion": {
            "present": ("newly disoriented per family", "acute AMS with confusion"),
            "absent": ("A&O at baseline", "no acute confusion per caregiver"),
            "uncertain": ("AMS baseline unclear", "? confusion, history limited"),
        },
        "sweating": {
            "present": (
                "clammy with marked perspiration",
                "sweat visible across forehead",
            ),
            "absent": ("skin dry, denies diaphoresis", "no sweat noted by EMS"),
            "uncertain": ("diaphoresis not confirmed", "sweating hx unavailable"),
        },
        "unilateral_weakness": {
            "present": ("R leg weaker than L", "L-sided weakness reported"),
            "absent": ("no lateralizing weakness", "strength equal both sides"),
            "uncertain": (
                "? focal weakness, side unknown",
                "unable to assess unilateral deficit",
            ),
        },
        "speech_change": {
            "present": ("speech newly garbled", "family notes word-finding trouble"),
            "absent": ("speech clear, per baseline", "denies new slurring"),
            "uncertain": ("speech change ?", "baseline speech not known"),
        },
        "glucose": {
            "low": ("BGL 46 mg/dL, low", "FSBS 53 mg/dL below range"),
            "not_low": ("BGL 116 mg/dL in range", "FSBS 127 mg/dL not low"),
            "uncertain": ("BG check pending", "no verified glucose result"),
        },
        "ecg": {
            "concerning": (
                "EKG w/ new ST depression",
                "12L concerning for acute ischemia",
            ),
            "nonconcerning": ("EKG no acute ischemic change", "12L read nonacute"),
            "uncertain": ("EKG read pending", "12L tracing uninterpretable currently"),
        },
        "sudden_onset": {
            "present": ("abrupt change while walking", "sx started all at once"),
            "absent": (
                "slowly progressive since yesterday",
                "gradual onset, no sudden change",
            ),
            "uncertain": ("onset time ?", "unclear if abrupt or gradual"),
        },
        "last_known_well": {
            "present": ("LKW documented 12:35", "last seen at baseline 07:50"),
            "absent": ("LKW unobtainable", "no witness can give last-normal time"),
            "uncertain": (
                "LKW approx 15:40 per spouse",
                "possibly last normal near 06:15",
            ),
        },
    },
}

# Scenarios intentionally combine tracks and include no-evidence controls.
_SCENARIOS = (
    ("glucose_neuroglycopenic", {"glucose": "low", "confusion": "present"}),
    ("glucose_autonomic", {"glucose": "low", "sweating": "present"}),
    (
        "glucose_mixed",
        {"glucose": "low", "confusion": "uncertain", "sweating": "absent"},
    ),
    (
        "stroke_focal",
        {
            "sudden_onset": "present",
            "unilateral_weakness": "present",
            "last_known_well": "present",
        },
    ),
    (
        "stroke_language",
        {
            "sudden_onset": "present",
            "speech_change": "present",
            "last_known_well": "uncertain",
        },
    ),
    (
        "stroke_mimic_uncertain",
        {
            "sudden_onset": "uncertain",
            "unilateral_weakness": "uncertain",
            "glucose": "not_low",
        },
    ),
    (
        "acs_classic",
        {
            "chest_pressure": "present",
            "dyspnea": "present",
            "sweating": "present",
            "ecg": "concerning",
        },
    ),
    (
        "acs_partial",
        {"chest_pressure": "present", "dyspnea": "absent", "ecg": "uncertain"},
    ),
    (
        "cardiac_negative",
        {"chest_pressure": "absent", "dyspnea": "absent", "ecg": "nonconcerning"},
    ),
    (
        "mixed_tracks",
        {
            "chest_pressure": "present",
            "sweating": "present",
            "glucose": "low",
            "confusion": "present",
        },
    ),
    (
        "multisignal_ambiguous",
        {
            "dyspnea": "uncertain",
            "speech_change": "uncertain",
            "ecg": "uncertain",
            "glucose": "uncertain",
        },
    ),
    (
        "no_evidence_control",
        {
            "chest_pressure": "absent",
            "dyspnea": "absent",
            "confusion": "absent",
            "sweating": "absent",
            "unilateral_weakness": "absent",
            "speech_change": "absent",
            "glucose": "not_low",
            "ecg": "nonconcerning",
            "sudden_onset": "absent",
            "last_known_well": "absent",
        },
    ),
    (
        "ambiguous_chest",
        {"chest_pressure": "uncertain", "dyspnea": "uncertain", "ecg": "uncertain"},
    ),
    (
        "ambiguous_sweating",
        {"sweating": "uncertain", "glucose": "uncertain", "confusion": "uncertain"},
    ),
    ("pure_noise_control", {}),
)

_WRAPPERS = {
    "train": ("Triage: ", "RN note — ", "ED intake / ", "Arrived: ", "Hx now: "),
    "dev": ("🩺 Intake · ", "At desk → ", "Triage update: ", "ED note / "),
    "test": (
        "🧭 Front desk: ",
        "Quick note → ",
        "Arrival log · ",
        "Triage (late entry): ",
    ),
}
_DELIMS = {
    "train": (" / ", " | ", ";\n", "\n— "),
    "dev": (" | ", "\n• ", " ; "),
    "test": ("\n→ ", " · ", " / "),
}
_NOISE = {
    "train": (
        "walked in with neighbor",
        "med list reviewed",
        "family history: uncle had stroke years ago",
        "prior visit mentioned nausea",
        "belongings with companion",
    ),
    "dev": (
        "arrived with cousin",
        "remote history: aunt had diabetes",
        "old chart: prior dizziness",
        "coat and bag at desk",
    ),
    "test": (
        "friend at bedside",
        "family history includes heart disease",
        "previous visit noted headache",
        "phone secured with belongings",
    ),
}
_PREFIX = {
    "train": ("", "", "", "Pt> "),
    "dev": ("", "Pt> ", "", ""),
    "test": ("", "", "Pt> ", ""),
}


def _pick(values: tuple[str, ...], rng: random.Random) -> str:
    return values[rng.randrange(len(values))]


def _make_record(split: str, index: int) -> dict:
    # Independent per-record seed makes size changes and iteration order harmless.
    rng = random.Random(
        ({"train": 17011, "dev": 29017, "test": 43019}[split] << 32) ^ index
    )
    family, labels = _SCENARIOS[index % len(_SCENARIOS)]
    clauses: list[tuple[str, tuple[str, str] | None]] = []
    for field, value in labels.items():
        catalog = _FIELDS if split == "train" else _HELDOUT_FIELDS[split]
        phrase = _pick(catalog[field][value], rng)
        clauses.append((phrase, (field, value)))
    # These clauses are explicitly out-of-scope distractors and never annotated.
    if index % 3 == 0:
        clauses.append((_pick(_NOISE[split], rng), None))
    rng.shuffle(clauses)
    wrapper = _pick(_WRAPPERS[split], rng)
    prefix = _pick(_PREFIX[split], rng)
    delimiter = _pick(_DELIMS[split], rng)
    text = wrapper + prefix  # keep prefix attached to first clause
    spans = []
    cursor = len(text.encode("utf-8"))
    for n, (phrase, annotation) in enumerate(clauses):
        if n:
            text += delimiter
            cursor += len(delimiter.encode("utf-8"))
        text += phrase
        end = cursor + len(phrase.encode("utf-8"))
        if annotation:
            spans.append(
                {"field": annotation[0], "value": annotation[1], "span": [cursor, end]}
            )
        cursor = end
    return {
        "id": f"{split}-{index:06d}",
        "input": text,
        "family": family,
        "facts": sorted(spans, key=lambda fact: (fact["field"], fact["span"][0])),
    }


def generate(split: str, size: int | None = None) -> Iterable[dict]:
    """Yield synthetic records for train/dev/test, without writing any files."""
    split = split.lower()
    if split not in DEFAULT_SIZES:
        raise ValueError(f"split must be one of {tuple(DEFAULT_SIZES)}")
    count = DEFAULT_SIZES[split] if size is None else size
    if not isinstance(count, int) or count < 0:
        raise ValueError("size must be a non-negative integer")
    return (_make_record(split, i) for i in range(count))


def fixtures() -> tuple[dict, ...]:
    """Return three stable demo records: Unicode, mixed track, and missing data."""
    specs = (
        (
            "fixture-unicode",
            "Unicode triage",
            "🩺 Triage: sudden change | right arm weak | LKW at 09:10 today",
            (
                ("sudden_onset", "present", "sudden change"),
                ("unilateral_weakness", "present", "right arm weak"),
                ("last_known_well", "present", "LKW at 09:10 today"),
            ),
        ),
        (
            "fixture-mixed",
            "mixed_tracks",
            "ED intake → glucose 52 mg/dL, low / new confusion / pressure across chest / ECG interpretation pending",
            (
                ("glucose", "low", "glucose 52 mg/dL, low"),
                ("confusion", "present", "new confusion"),
                ("chest_pressure", "present", "pressure across chest"),
                ("ecg", "uncertain", "ECG interpretation pending"),
            ),
        ),
        (
            "fixture-missing",
            "missing_measurement",
            "Arrival log · speech newly slurred ;\nno reliable LKW available ;\nBGL not obtained",
            (
                ("speech_change", "present", "speech newly slurred"),
                ("last_known_well", "absent", "no reliable LKW available"),
            ),
        ),
    )
    result = []
    for record_id, family, note, labels in specs:
        raw = note.encode("utf-8")
        facts = []
        for field, value, phrase in labels:
            start = note.index(phrase)
            byte_start = len(note[:start].encode("utf-8"))
            facts.append(
                {
                    "field": field,
                    "value": value,
                    "span": [byte_start, byte_start + len(phrase.encode("utf-8"))],
                }
            )
        assert all(raw[f["span"][0] : f["span"][1]].decode("utf-8") for f in facts)
        result.append(
            {
                "id": record_id,
                "input": note,
                "family": family,
                "facts": sorted(facts, key=lambda f: (f["field"], f["span"][0])),
            }
        )
    return tuple(result)
