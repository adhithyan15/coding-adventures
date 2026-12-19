"""make_schema.py -- derive the closed label vocabulary from the ADJ48 rulebook.

The rulebook is the single owner of the vocabulary.  Every predicate that a
rule can consume (``pmh(hypertension)``, ``ecg(new_st_elevation)`` ...) is a
legal extraction label; nothing else is.  Rather than copy that list by hand,
this script *parses* ``rulebook.adj`` and writes ``schema.json``, recording the
rulebook's sha256 so a reviewer can tell at a glance whether the vocabulary
is stale.

Two label kinds exist beyond the predicates:

``unmapped``
    A clinically relevant statement for which the rulebook has no predicate
    (chest-wall tenderness, hyperlipidaemia, a pending lab ...).  It is an
    abstention *and* a candidate rule (ADJ-CPU-FIRST section 5.2).

polarity
    ``present``  the report asserts the predicate holds,
    ``negated``  the report explicitly denies it ("denies radiation"),
    ``pending``  the report says the item is not yet known ("troponin
    pending"); only legal together with ``unmapped``.

The same document doubles as the JSON-schema grammar that constrains teacher
output: llama.cpp turns it into a GBNF grammar so a teacher *cannot* emit a
predicate outside the vocabulary.

Run:  python3 make_schema.py          (writes schema.json next to this file)
"""

from __future__ import annotations

import hashlib
import json
import re
from pathlib import Path

HERE = Path(__file__).resolve().parent
RULEBOOK = HERE.parents[1] / "adj48" / "rulebook.adj"

# One-line gloss per predicate: shown to teachers in the prompt so that a model
# which has never seen the rulebook still knows what each label means.
GLOSS = {
    "demographic(age_over_55)": "patient age is stated and is over 55",
    "demographic(age_under_40)": "patient age is stated and is under 40",
    "pmh(hypertension)": "history of hypertension / high blood pressure",
    "pmh(smoker)": "current or regular tobacco smoker",
    "pmh(diabetes)": "history of diabetes mellitus",
    "pmh(prior_mi)": "previous myocardial infarction / heart attack",
    "pmh(family_history_cad)": "family history of coronary artery disease or premature MI",
    "symptom_quality(pressure_like)": "chest pain described as pressure, tightness, squeezing or heaviness",
    "symptom_quality(sharp)": "chest pain described as sharp or stabbing",
    "symptom_quality(pleuritic)": "chest pain that is worse with deep breathing / inspiration",
    "symptom_quality(radiates_left_arm)": "pain radiating to the left arm",
    "symptom_quality(radiates_both_arms)": "pain radiating to both arms",
    "associated_symptom(diaphoresis)": "sweating / diaphoresis with the pain",
    "associated_symptom(nausea_vomiting)": "nausea and/or vomiting with the pain",
    "associated_symptom(dyspnea)": "shortness of breath / dyspnea",
    "precipitator(exertional)": "pain brought on by exertion",
    "precipitator(rest)": "pain that began at rest",
    "precipitator(positional)": "pain that changes with body position or movement",
    "vital_signs(within_normal_limits)": "vital signs stated as normal",
    "vital_signs(tachycardia)": "tachycardia / heart rate above 100",
    "vital_signs(hypotension_with_chest_pain)": "low blood pressure / hypotension",
    "denied(ecg_acute_st_changes)": "ECG reported with NO acute ST changes",
    "ecg(new_st_elevation)": "ECG shows new ST elevation",
    "ecg(new_st_depression)": "ECG shows new ST depression",
    "ecg(new_t_wave_inversion)": "ECG shows new T wave inversion",
    "ecg(new_q_waves)": "ECG shows new Q waves",
    "biomarker(troponin_dynamic_rise)": "troponin rising between serial measurements",
    "biomarker(troponin_elevated_static)": "a single elevated troponin value",
    "biomarker(troponin_undetectable_serial)": "serial troponins undetectable / negative",
}

POLARITIES = ["present", "negated", "pending"]
PREDICATE_RE = re.compile(r"\b(pmh|demographic|symptom_quality|associated_symptom|precipitator"
                          r"|vital_signs|denied|ecg|biomarker)\(([a-z_0-9]+)\)")


def parse_predicates(text: str) -> list[str]:
    """Return the distinct predicates of the rulebook in first-seen order."""
    seen: list[str] = []
    for m in PREDICATE_RE.finditer(text):
        pred = f"{m.group(1)}({m.group(2)})"
        if pred not in seen:
            seen.append(pred)
    return seen


def build() -> dict:
    raw = RULEBOOK.read_bytes()
    preds = parse_predicates(raw.decode("utf-8"))
    missing = [p for p in preds if p not in GLOSS]
    extra = [p for p in GLOSS if p not in preds]
    if missing or extra:
        raise SystemExit(f"GLOSS out of sync with rulebook: missing={missing} extra={extra}")
    labels = preds + ["unmapped"]
    return {
        "schema_version": "adj105-extraction-v1",
        "vocabulary_source": "code/specs/data/adj48/rulebook.adj",
        "vocabulary_source_sha256": hashlib.sha256(raw).hexdigest(),
        "predicates": [
            {"id": p, "family": p.split("(")[0], "gloss": GLOSS[p]} for p in preds
        ],
        "polarities": POLARITIES,
        "rules": [
            "A fact is {predicate, polarity, quote}; quote is copied verbatim from the text.",
            "negated = the text explicitly denies the predicate (quote includes the negation cue).",
            "pending = the text says an item is not yet known; only with predicate 'unmapped'.",
            "unmapped = clinically relevant statement with no predicate in the vocabulary.",
            "Contradictory statements are BOTH extracted; never reconcile them.",
        ],
        # The constrained-decoding grammar.  Short keys keep the output (and so the
        # CPU generation time, which is ~3 tokens/s) small.
        "output_json_schema": {
            "type": "object",
            "properties": {
                "facts": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "p": {"enum": labels},
                            "n": {"enum": POLARITIES},
                            "q": {"type": "string", "minLength": 2, "maxLength": 160},
                        },
                        "required": ["p", "n", "q"],
                        "additionalProperties": False,
                    },
                    "maxItems": 16,
                }
            },
            "required": ["facts"],
            "additionalProperties": False,
        },
    }


if __name__ == "__main__":
    schema = build()
    (HERE / "schema.json").write_text(json.dumps(schema, indent=1, sort_keys=False) + "\n")
    print(f"wrote schema.json with {len(schema['predicates'])} predicates")
