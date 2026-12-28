"""schema.py -- ADJ110's graph vocabulary and relation schema (README 5.1, 5.2, 5.3).

The verifier (pgraph/verify.py, check V5) rejects any graph that uses a type or a relation
outside these tables, or links two types the schema does not allow. The rulebook can
therefore rely on, for example, a ``result_of`` edge always running from a result value
to a test.
"""

from __future__ import annotations

import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "pgraph"))

import pg as P  # noqa: E402

SYMPTOMS = ("chest_pain", "chest_pressure", "dyspnea", "pleuritic_pain", "palpitations", "syncope")
CHILD_SYMPTOMS = ("irritability", "vomiting", "poor_feeding", "tachypnea", "lethargy")
TESTS = ("troponin_test", "ecg", "echo", "cardiac_mri", "biopsy", "crp", "esr", "bnp")
ECG_FINDINGS = ("st_elevation", "st_t_abnormality", "pr_depression", "arrhythmia", "conduction_delay")
OTHER_FINDINGS = ("reduced_function", "wall_motion_abnormality", "pericardial_effusion", "pericardial_rub",
                  "mri_consistent", "lge", "myocardial_edema", "histology_myocarditis", "autopsy", "normal_result")
EVENTS = ("vaccine_dose", "symptom_onset", "admission")
STATEMENTS = ("dx_myocarditis", "dx_pericarditis", "dx_myopericarditis", "elevated_word")
ALTERNATIVES = ("covid_infection", "other_viral", "coronary_disease", "ischemia", "autoimmune", "drug_cause",
                "other_cause")
FINDINGS = ECG_FINDINGS + OTHER_FINDINGS
MENTIONS = SYMPTOMS + CHILD_SYMPTOMS + TESTS + FINDINGS + EVENTS + STATEMENTS + ALTERNATIVES
VALUES = ("result_value", "reference_limit")
TIMES = ("date", "relative_time")
SUBJECTS = ("patient", "other_person")
#: The four free-text fields of a VAERS report, one ``Section`` each (README 5.3,
#: PG-1.1). A Section's type is its field name in snake case.
SECTIONS = ("symptom_text", "lab_data", "history", "cur_ill")


def _pairs(srcs, dsts) -> frozenset[tuple[str, str]]:
    return frozenset((a, b) for a in srcs for b in dsts)


SCHEMA = P.Schema(
    name="adj110",
    types={"Document": frozenset({"document"}), "Section": frozenset(SECTIONS), "Sentence": frozenset({"sentence"}),
           "Fact": frozenset(MENTIONS), "Quantity": frozenset(VALUES), "TimeRef": frozenset(TIMES),
           "Entity": frozenset(SUBJECTS), "Uncertainty": frozenset({"untyped"}),
           "Discarded": frozenset({"boilerplate"})},
    rels={
        "result_of": _pairs(("result_value",), TESTS),
        "limit_of": _pairs(("reference_limit",), ("result_value",)),
        "finding_of": _pairs(FINDINGS + ("untyped",), TESTS),
        "at_time": _pairs(TESTS + FINDINGS + SYMPTOMS + CHILD_SYMPTOMS + EVENTS, TIMES),
        "dose_of": _pairs(TIMES + ("vaccine_dose",), ("vaccine_dose",)),
        "about_subject": _pairs(MENTIONS, SUBJECTS),
        "excludes": _pairs(TESTS + ("normal_result",), ALTERNATIVES),
        "qualifies": _pairs(("elevated_word",), TESTS),
    },
    functional=(frozenset({"about_subject"}), frozenset({"result_of"}), frozenset({"limit_of"})),
)
