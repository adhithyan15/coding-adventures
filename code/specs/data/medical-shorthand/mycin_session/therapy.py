"""Emit the existing draft formulary as a CPU coverage problem.

Python selects no drug. Each drug is a boolean variable; a native integer
optimizer satisfies coverage, exclusions and combination constraints. The dose
window is the legacy *illustrative* feasibility model, never a dose order.
All inputs are injected decoded assets; this module has no host authority.
"""
from __future__ import annotations

import math

import core

ORG_MAPPING = {"s_pneumoniae": "s_pneumoniae_resistant", "n_meningitidis": "n_meningitidis",
               "listeria": "listeria", "h_influenzae": "h_influenzae",
               "gram_negative_bacilli": "gram_negative", "s_aureus": "mrsa"}
PROFILE_KEYS = {"age_band", "exclusions_complete", "exclusions", "risks_complete", "risks",
                "resistance_complete", "resistance"}


def validate_formulary(formulary):
    drugs = formulary.get("drugs")
    combinations = formulary.get("combinations", [])
    if not isinstance(drugs, dict) or not 1 <= len(drugs) <= 32:
        raise core.Invalid("formulary drug budget exceeded")
    tokens(list(drugs))
    if not isinstance(combinations, list) or len(combinations) > 64:
        raise core.Invalid("formulary combination budget exceeded")
    for row in drugs.values():
        tokens(row["covers"])
        tokens(row["contraindications"])
        if type(row["tier"]) is not int or not 1 <= row["tier"] <= 100:
            raise core.Invalid("invalid formulary preference coefficient")
        dose_program(row, [])
    for combo in combinations:
        tokens(combo["drugs"])
        tokens([combo["covers"]])
        if not 2 <= len(combo["drugs"]) <= 8 or any(d not in drugs for d in combo["drugs"]):
            raise core.Invalid("invalid combination members")


def tokens(values):
    if (not isinstance(values, list) or len(values) > 64 or len(set(values)) != len(values)
            or any(not isinstance(x, str) or not core.ATOM.fullmatch(x) for x in values)):
        raise core.Invalid("invalid closed token list")
    return values


def profile_check(profile, formulary):
    if not isinstance(profile, dict) or set(profile) != PROFILE_KEYS:
        raise core.Invalid("therapy profile must explicitly declare every context field")
    if profile["age_band"] not in {"adult", "older_adult", "neonate", "infant_child"}:
        raise core.Invalid("invalid explicit age band")
    for field in ("exclusions_complete", "risks_complete", "resistance_complete"):
        if type(profile[field]) is not bool:
            raise core.Invalid("completeness must be stated explicitly")
    exclusions, risks = tokens(profile["exclusions"]), tokens(profile["risks"])
    known_exclusions = {v for d in formulary["drugs"].values() for v in d["contraindications"]}
    known_risks = {v for d in formulary["drugs"].values()
                  for v in (d.get("dose") or {}).get("ceiling_penalty_mg_per_kg", {})}
    if set(exclusions) - known_exclusions or set(risks) - known_risks:
        raise core.Invalid("unmodeled therapy context cannot be treated as absent")
    edges = profile["resistance"]
    if not isinstance(edges, list) or len(edges) > 128:
        raise core.Invalid("invalid resistance edge budget")
    seen = set()
    for edge in edges:
        if not isinstance(edge, list) or len(edge) != 2:
            raise core.Invalid("resistance requires a drug and organism")
        drug, organism = edge
        if (drug not in formulary["drugs"] or not isinstance(organism, str)
                or not core.ATOM.fullmatch(organism) or (drug, organism) in seen):
            raise core.Invalid("invalid or duplicate resistance edge")
        known = set(formulary["drugs"][drug]["covers"])
        known.update(c["covers"] for c in formulary.get("combinations", []) if drug in c["drugs"])
        if organism not in known:
            raise core.Invalid("resistance edge not present in this formulary")
        seen.add((drug, organism))


def blockers(profile, projection, events, formulary, stage_result, *, bacterial_supported=True):
    reasons = []
    if profile is None:
        reasons.append("explicit complete therapy context missing")
    else:
        profile_check(profile, formulary)
        if profile["age_band"] not in {"adult", "older_adult"}:
            reasons.append("pediatric scope unsupported")
        age = projection["accepted"].get("age_band", {}).get("value")
        if age and age != profile["age_band"]:
            reasons.append("age evidence differs from explicit therapy context")
        if not all(profile[f] for f in ("exclusions_complete", "risks_complete", "resistance_complete")):
            reasons.append("therapy context explicitly incomplete")
    if projection["conflicts"]:
        reasons.append("source contradictions unresolved")
    if any(e["interpretation"]["uninterpreted"] for e in events):
        reasons.append("uninterpreted source bytes require review")
    if any(w["reason"] in {"uncertain interpretation", "denied categorical assertion; opposite not established"}
           for w in projection["withheld"]):
        reasons.append("uncertain or denied categorical evidence requires review")
    ranked = stage_result.get("ranked", [])
    if not ranked or not any(s.get("kind") in {"contribution", "interaction", "predicate"}
                             for r in ranked for s in r.get("proof", [])):
        reasons.append("prior-only organism model")
    if not bacterial_supported:
        reasons.append("bacterial meningitis not supported by the draft differential")
    return reasons


def targets(result, *, meningitis):
    """Retain the old leader-plus-0.12-share heuristic, explicitly uncalibrated."""
    ranked = result.get("ranked", [])
    selected = [r["hypothesis"] for i, r in enumerate(ranked) if i == 0 or r["normalized_share"] >= .12]
    mapping = ORG_MAPPING if meningitis else {name: name for name in selected}
    unmapped = [name for name in selected if name not in mapping]
    return sorted({mapping[n] for n in selected if n in mapping}), unmapped, selected


def dose_program(row, risks):
    dose = row.get("dose")
    if dose is None:
        return None
    floor, ceiling = dose["floor_mg_per_kg"], dose["ceiling_base_mg_per_kg"]
    penalties = dose.get("ceiling_penalty_mg_per_kg", {})
    values = [floor, ceiling, *penalties.values()]
    if any(type(v) not in {int, float} or not math.isfinite(v) or not 0 <= v <= 10000 for v in values):
        raise core.Invalid("invalid illustrative dose coefficient")
    ceiling -= sum(penalties.get(risk, 0) for risk in risks)
    return (f"symbol dpk : scalar\nobserve floor({floor})\nobserve ceiling({ceiling})\n"
            "constrain dpk >= floor\nconstrain dpk <= ceiling\ncheck\n").encode()


def cover_program(formulary, organisms, profile, dose_infeasible):
    drugs = formulary["drugs"]
    if not isinstance(drugs, dict) or not 1 <= len(drugs) <= 32:
        raise core.Invalid("formulary drug budget exceeded")
    tokens(list(drugs))
    tokens(organisms)
    lines, ledger, variables = [], [], {}
    defeated = {tuple(e) for e in profile["resistance"]}
    for name, row in sorted(drugs.items()):
        tokens(row["covers"])
        tokens(row["contraindications"])
        if type(row["tier"]) is not int or not 1 <= row["tier"] <= 100:
            raise core.Invalid("invalid formulary preference coefficient")
        var = "x_" + name
        variables[var] = name
        lines.append(f"symbol {var} : bool")
        reasons = sorted(set(row["contraindications"]) & set(profile["exclusions"]))
        if row.get("csf_penetrant") is False:
            reasons.append("does_not_reach_csf")
        if name in dose_infeasible:
            reasons.append("illustrative_dose_window_infeasible")
        if reasons:
            lines.append(f"constrain {var} <= 0")
        ledger.append({"drug": name, "variable": var, "exclusion_reasons": reasons, "formulary_row": row})
    combos = {}
    for i, combo in enumerate(formulary.get("combinations", [])):
        members, organism = combo["drugs"], combo["covers"]
        tokens(members)
        tokens([organism])
        if not 2 <= len(members) <= 8 or any(d not in drugs for d in members):
            raise core.Invalid("invalid combination members")
        if any((d, organism) in defeated for d in members):
            continue
        y = f"y_combo_{i}"
        lines.append(f"symbol {y} : bool")
        lines += [f"constrain {y} <= x_{d}" for d in members]
        lines.append(f"constrain {y} - ({' + '.join('x_' + d for d in members)}) >= {1 - len(members)}")
        combos.setdefault(organism, []).append(y)
    for organism in organisms:
        terms = [var for var, d in variables.items() if organism in drugs[d]["covers"] and (d, organism) not in defeated]
        terms += combos.get(organism, [])
        lines.append(f"constrain {' + '.join(terms) if terms else '0'} >= 1")
    lines.append("minimize " + " + ".join(f"{drugs[d]['tier']} * {var}" for var, d in variables.items()))
    return ("\n".join(lines) + "\n").encode(), {"variables": variables, "rows": ledger,
             "coverage": organisms, "resistance_defeats": profile["resistance"],
             "objective": "legacy draft preference tier; not a validated utility"}
