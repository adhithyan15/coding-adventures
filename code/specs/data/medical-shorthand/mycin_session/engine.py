"""Deterministic consultation orchestration over injected native execution.

The callback accepts (name, ADJ bytes, require_literal_verification). It returns
decoded native output plus identities. No model or host resource is reachable
from this layer. Counterfactual branches are separate programs, never evidence.
"""
from __future__ import annotations

import core
from . import domain, knowledge, therapy


def consultation(config, events, registry, catalog, formulary, profile, run, put):
    knowledge.validate_registry(registry)
    therapy.validate_formulary(formulary)
    if profile is not None:
        therapy.profile_check(profile, formulary)
    projection = domain.project(events, catalog)
    workflow = core.emit({"items": [i for e in events for i in e["interpretation"]["items"]],
                          "uninterpreted": [g for e in events for g in e["interpretation"]["uninterpreted"]]})
    put(core.POLICY)
    stages = ["meningitis", "organisms"] if config["domain"] == "meningitis" else ["bacteremia"]
    outputs, questions = {}, []
    for stage in stages:
        result = run(stage, knowledge.clinical_program(registry, stage, projection, workflow=workflow), True)
        outputs[stage] = result
        trials = {}
        definitions = registry["domains"][stage]
        for field, values in sorted(definitions.items()):
            if field in projection["accepted"] or projection["statuses"].get(field) == "unavailable":
                continue
            for value in values:
                source = f"Counterfactual only: {field}({value})".encode()
                put(source)
                span = core.anchor(source, source.decode(), 0)
                program = knowledge.clinical_program(registry, stage, projection, hypothetical=(field, value, span))
                trials[(field, value)] = run(f"trial_{stage}_{field}_{value}", program, False)
        questions.extend(domain.questions(projection, definitions, result, trials, registry["roots"]))
    # Age is an explicit applicability question, even in the bloodstream library
    # which lacks an age finding. It is never silently supplied as 'adult'.
    if ("age_band" not in projection["accepted"] and "age_band" not in projection["statuses"]
            and not any(q["field"] == "age_band" for q in questions) and profile is None):
        key = core.digest(core.canonical({"field": "age_band", "roots": registry["roots"],
                                          "observations": projection["accepted"]}))
        questions.append({"id": key, "field": "age_band", "allowed_values": ["neonate", "infant_child", "adult", "older_adult"],
                          "text": "What is the patient's age band?", "reason": "explicit applicability required",
                          "outcomes": [], "maximum_margin_change": 0.0, "can_change_model_leader": False,
                          "policy": "applicability, not a clinical test order"})
    questions.sort(key=lambda q: (q["field"] not in projection["conflicts"], q["field"] != "age_band",
                                  not q["can_change_model_leader"], -q["maximum_margin_change"], q["field"]))
    stage = "organisms" if config["domain"] == "meningitis" else "bacteremia"
    bacterial = domain.effect(outputs.get("meningitis", {}))
    supported = config["domain"] != "meningitis" or (bacterial["leader"] == "bacterial_meningitis" and bacterial["evidence"] > 0)
    reasons = therapy.blockers(profile, projection, events, formulary, outputs[stage], bacterial_supported=supported)
    targets, unmapped, hypotheses = therapy.targets(outputs[stage], meningitis=config["domain"] == "meningitis")
    if unmapped:
        reasons.append("unmapped significant organisms: " + ",".join(unmapped))
    candidate = {"status": "withheld", "reasons": reasons, "targets": targets, "hypotheses": hypotheses,
                 "selection_policy": "leader plus normalized share >= 0.12; uncalibrated legacy heuristic",
                 "clinical_validation": False, "is_prescription": False}
    if not reasons:
        infeasible, doses = [], {}
        for drug, row in sorted(formulary["drugs"].items()):
            program = therapy.dose_program(row, profile["risks"])
            if program is None:
                doses[drug] = {"status": "not modeled"}
                continue
            result = run("dose_" + drug, program, False)
            outcome = result.get("check", {}).get("outcome")
            if outcome not in {"sat", "sat_real", "unsat"}:
                raise core.Invalid("indeterminate illustrative dose window")
            if outcome == "unsat":
                infeasible.append(drug)
            doses[drug] = {"status": outcome, "program_sha256": result["program_sha256"],
                           "check": result["check"], "meaning": "illustrative feasibility only; not a dose order"}
        program, ledger = therapy.cover_program(formulary, targets, profile, infeasible)
        ledger["formulary_asset"] = config["formulary"]
        ledger["profile_asset"] = config["profile"]
        # Exact row snapshots supplement the original JSON, with the explicit
        # decoding/canonicalization transformation retained in the ledger.
        for row in ledger["rows"]:
            raw = core.canonical(row["formulary_row"])
            row["row_snapshot"] = put(raw)
            row["row_span"] = core.anchor(raw, raw.decode(), 0)
        result = run("coverage", program, False)
        opt = result.get("optimize", {})
        if opt.get("outcome") not in {"optimal", "infeasible", "unsat"}:
            raise core.Invalid("indeterminate native coverage optimization")
        selected = sorted(ledger["variables"][a["name"]] for a in opt.get("assignments", [])
                          if a["name"] in ledger["variables"] and abs(a["value"] - 1) < 1e-9)
        candidate.update({"status": "unconfirmed_research_candidate" if opt["outcome"] == "optimal" else "infeasible",
                          "selected": selected, "native": opt, "ledger": ledger, "dose_feasibility": doses,
                          "verification_scope": "deterministic native re-execution; no independent optimality or medical-safety certificate"})
    return {"status": "research_unconfirmed", "projection": projection, "models": outputs, "questions": questions,
            "therapy": candidate, "clinical_probabilities_calibrated": False,
            "interpretation_requires_review": any(e["interpretation"]["uninterpreted"] for e in events)
            or bool(projection["conflicts"] or projection["withheld"])}
