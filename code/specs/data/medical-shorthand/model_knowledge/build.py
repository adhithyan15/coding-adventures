"""Pure lowering of saved model knowledge into typed, executable review assets.

Medical content is data in draft.jsonl. This module supplies no pharmacology
branches: it preserves each draft card, expands explicit time domains and builds
test controls before any engine is run. The oracle describes intended candidate
behavior, not an independent clinical gold standard.
"""
from __future__ import annotations

import itertools
import json

import core

GROUPS = {"interactions", "precautions"}
FIELDS = {"id", "group", "title", "drug", "risks", "claim", "review_focus", "exceptions", "source_status"}


def cards(raw: bytes) -> list[tuple[dict, str]]:
    if not 1 <= len(raw) <= core.MAX_NOTE:
        raise core.Invalid("bounded model-knowledge draft required")
    output, ids = [], set()
    for line in raw.decode().splitlines():
        if not line.strip():
            continue
        card = json.loads(line)
        if not isinstance(card, dict) or set(card) != FIELDS:
            raise core.Invalid("unsupported model card")
        for name in ("id", "drug"):
            if not isinstance(card[name], str) or not core.ATOM.fullmatch(card[name]):
                raise core.Invalid("invalid card identifier or drug atom")
        if card["id"] in ids or card["group"] not in GROUPS or card["source_status"] != "model_draft_unverified":
            raise core.Invalid("duplicate or clinically promoted model card")
        ids.add(card["id"])
        for key in ("title", "claim", "review_focus", "exceptions"):
            core.text(card[key], key, 4096)
        risks = card["risks"]
        if not isinstance(risks, list) or not 1 <= len(risks) <= 2:
            raise core.Invalid("one or two explicit clinical risk inputs required")
        for risk in risks:
            if (not isinstance(risk, dict) or set(risk) != {"predicate", "value", "times"}
                    or risk["predicate"] not in {"medication", "condition", "allergy"}
                    or not isinstance(risk["value"], str) or not core.ATOM.fullmatch(risk["value"])
                    or not isinstance(risk["times"], list) or not risk["times"]
                    or risk["times"] != sorted(set(risk["times"])) or not set(risk["times"]) <= {"current", "historical"}):
                raise core.Invalid("invalid typed risk or time domain")
        output.append((card, line))
    if not 1 <= len(output) <= 12:
        raise core.Invalid("initial model card budget is twelve")
    return output


def finding(predicate, value, time="current", **overrides):
    return {"kind": "fact", "subject": "patient", "predicate": predicate, "value": value,
            "polarity": "affirmed", "certainty": "certain", "time": time, **overrides}


def inputs(card, *, allergy_history=False, question=False):
    rows = [finding("demographic", "adult"), finding("medication", card["drug"], "planned")]
    rows += [finding(r["predicate"], r["value"], "historical" if allergy_history and "historical" in r["times"] else r["times"][0])
             for r in card["risks"]]
    if question:
        rows[1] = {**rows[1], "kind": "query", "polarity": "unknown", "certainty": "unknown", "time": "unspecified"}
    return rows


def relation(row):
    if row["kind"] == "query":
        return {"predicate": "asked", "args": [row[k] for k in ("subject", "predicate", "value", "time")]}
    return {"predicate": "finding", "args": [row[k] for k in ("subject", "predicate", "value", "polarity", "certainty", "time")]}


def expected(card, hypothetical=False):
    return [{"predicate": "hypothetical_review_flag" if hypothetical else "review_flag", "args": [card["id"], card["drug"]]}]


def controls(card):
    base = inputs(card)
    result = [{"name": card["id"] + "_positive", "findings": base, "expected": expected(card)}]
    for index, row in enumerate(base):
        # Each premise is independently removed or perturbed. Changing the
        # proposed-drug fact to a question must change the OUTPUT MODE; it must
        # never silently assert that the patient takes that drug.
        alternate_time = "historical"
        if index >= 2 and "historical" in card["risks"][index - 2]["times"]:
            alternate_time = "planned"
        changes = {"missing": None, "family": {"subject": "mother"}, "denied": {"polarity": "denied"},
                   "uncertain": {"kind": "uncertainty", "certainty": "possible"},
                   "question": {"kind": "query", "polarity": "unknown", "certainty": "unknown"},
                   "wrong_time": {"time": alternate_time}}
        for name, change in changes.items():
            rows = [dict(x) for x in base]
            if change is None:
                rows.pop(index)
            else:
                rows[index] = {**row, **change}
            result.append({"name": f"{card['id']}_p{index}_{name}", "findings": rows,
                           "expected": expected(card, True) if index == 1 and name == "question" else []})
    result.append({"name": card["id"] + "_hypothetical", "findings": inputs(card, question=True), "expected": expected(card, True)})
    if any("historical" in r["times"] for r in card["risks"]):
        result.append({"name": card["id"] + "_historical", "findings": inputs(card, allergy_history=True), "expected": expected(card)})
    return result


def compile_groups(raw: bytes):
    parsed = cards(raw)
    vocabulary = {"kind": sorted(core.KINDS), "subject": ["mother", "patient"],
                  "predicate": ["allergy", "condition", "demographic", "medication"],
                  "value": sorted({"adult", *(card["drug"] for card, _ in parsed),
                                   *(r["value"] for card, _ in parsed for r in card["risks"])}),
                  "polarity": sorted(core.POLARITIES), "certainty": sorted(core.CERTAINTIES), "time": sorted(core.TIMES)}
    output = {}
    for group in sorted({c["group"] for c, _ in parsed}):
        selected = [(card, quote) for card, quote in parsed if card["group"] == group]
        ids = sorted(card["id"] for card, _ in selected)
        drugs = sorted({card["drug"] for card, _ in selected})
        spec = {"name": "abx_" + group, "specialty": "adult_antibiotic_safety_review", "revision": "model_draft_v1",
                "vocabulary": vocabulary,
                "inputs": ["asked", "finding"], "source_trust": {"model_draft": "inferred"},
                "signatures": {"review_flag": 2, "hypothetical_review_flag": 2},
                "relation_domains": {name: [ids, drugs] for name in ("review_flag", "hypothetical_review_flag")},
                "queries": [{"predicate": name, "args": ["$Rule", "$Drug"]} for name in ("review_flag", "hypothetical_review_flag")],
                "applicability": {"population": "Explicit adult patient context; proposed antibiotic or hypothetical medication-safety question only.",
                                  "jurisdiction": "Research candidate; local label/guideline and clinical review pending.",
                                  "source_date": "Pretrained model knowledge, not a current guideline claim.",
                                  "limitations": "Review flags only; not prescribing advice, diagnosis, complete safety coverage or numerical dosing. Current concomitant medicines only; two concurrent future starts are not covered. No automatic clinical approval."},
                "rules": []}
        tests = []
        for card, quote in selected:
            for times in itertools.product(*(r["times"] for r in card["risks"])):
                for mode in ("proposal", "question_planned", "question_unspecified"):
                    rows = inputs(card)
                    for index, time in enumerate(times, 2):
                        rows[index]["time"] = time
                    hypothetical = mode != "proposal"
                    if hypothetical:
                        rows[1] = {**rows[1], "kind": "query", "polarity": "unknown", "certainty": "unknown",
                                   "time": "planned" if mode == "question_planned" else "unspecified"}
                    spec["rules"].append({"head": expected(card, hypothetical)[0], "when": [relation(row) for row in rows],
                                          "support": {"source": "model_draft", "quote": quote, "occurrence": 0}})
            tests.extend(controls(card))
        family = [{**row, "subject": "mother"} for row in inputs(selected[0][0])]
        tests.append({"name": group + "_all_family", "findings": family, "expected": []})
        output[group] = {"spec": spec, "tests": tests}
    return output


def omit_historical_allergy(spec):
    """A deliberately seeded mutation, not a purported new model failure."""
    result = json.loads(core.canonical(spec))
    result["revision"] = "mutation_omits_historical_allergy"
    result["rules"] = [r for r in result["rules"] if not any(term["predicate"] == "finding" and term["args"][1] == "allergy"
                                                             and term["args"][-1] == "historical" for term in r["when"])]
    if len(result["rules"]) == len(spec["rules"]):
        raise core.Invalid("mutation has no historical-allergy rule to remove")
    return result
