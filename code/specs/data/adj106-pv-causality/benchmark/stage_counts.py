#!/usr/bin/env python3
"""stage_counts.py -- assemble STAGE_COUNTS.json from the artefacts of every pipeline stage.

The point of this file is honesty about attrition: every number in the funnel from
"Europe PMC says N records match" down to "M cases are in the frozen manifest" is
recomputed from files committed next to it, so a reader can see where cases were lost
and why.  Inputs (all in this directory):

    europepmc_counts.json   hit counts per query (``fetch_cases.py counts``)
    candidates.json         the deduplicated candidate pool (``fetch_cases.py search``)
    xml_hashes.json         what was actually downloaded (null = no full text retrievable)
    screen_all.json         deterministic screen verdict for every parsed XML (``curate.py screen``)
    decisions.json          the LLM curator's per-case include / exclude decisions
    MANIFEST.json           the frozen benchmark
    audit_report.json       leakage-audit output (flag counts)

Run:  python3 stage_counts.py   (writes STAGE_COUNTS.json)
"""

from __future__ import annotations

import json
import re
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent

# Coarse buckets for the free-text exclusion reasons in decisions.json.  The buckets are
# only a reading aid; decisions.json keeps the exact reason for every case.
BUCKETS = [
    ("not_a_case_report_or_not_a_drug_or_not_human",
     r"not a case report|veterinary|not a drug|taxonomy|review of|narrative review"),
    ("multi_patient_series_or_database",
     r"case series|two cases|two patients|two-case|multi-patient|analysis of published|database|FAERS|"
     r"retrospective, several"),
    ("several_suspect_drugs_no_single_pair",
     r"two drugs|two-drug|two co-|co-initiated|several suspected|two antineoplastic|two drug-event|"
     r"scored separately|scored jointly|topical agents|drug-drug interaction"),
    ("several_events_no_single_pair",
     r"multiple events|several events|multisystem|two events|dual toxicity|multiorgan|multi-organ|"
     r"double|indirect event|immune-related adverse events"),
    ("no_single_authors_score_or_label_unusable",
     r"authors give no|authors' own|only as literature|conditional|range|self-contradictory|"
     r"two Naranjo|authors' total|no Naranjo|Naranjo only|Naranjo not scored|depends on timing|"
     r"does not give|not stated"),
    ("primary_pair_unclear",
     r"primary|unclear|secondary observation|no pair identified|minor contributor"),
]


def bucket(reason: str) -> str:
    for name, rx in BUCKETS:
        if re.search(rx, reason, re.I):
            return name
    return "other"


def main() -> None:
    load = lambda n: json.loads((HERE / n).read_text())  # noqa: E731
    counts = load("europepmc_counts.json")
    cands = load("candidates.json")
    hashes = load("xml_hashes.json")
    screen = load("screen_all.json")
    dec = load("decisions.json")["cases"]
    man = load("MANIFEST.json")
    audit = load("audit_report.json")

    stage_of = Counter(r["stage"] for r in screen)
    screened = {r["pmcid"]: r for r in screen}
    passed = [p for p, r in screened.items() if r["stage"] == "passed_screen"]
    excl = {p: d["reason"] for p, d in dec.items() if not d["include"]}
    inc = [c for c in man["cases"]]
    cats = ["definite", "probable", "possible", "doubtful"]
    by_split = {s: Counter(c["ground_truth"]["naranjo_category"] for c in inc if c["split"] == s)
                for s in ("dev", "test")}
    out = {
        "cutoff_first_publication_date": man["cutoff_first_publication_date"],
        "europe_pmc_query_hit_counts": counts,
        "stages": [
            {"stage": "1 candidate pool: union of the Naranjo and WHO-UMC queries, open access, "
                      "FIRST_PDATE >= cutoff (deduplicated by PMCID)",
             "n": len(cands)},
            {"stage": "1b of which carry a case-report flag (PUB_TYPE 'Case Reports' or case wording "
                      "in title/abstract) -- informational, not a filter",
             "n": sum(1 for c in cands if c.get("case_report_flag"))},
            {"stage": "2 full-text XML retrieved",
             "n": sum(1 for v in hashes.values() if v)},
            {"stage": "2b full text unavailable (null hash)",
             "n": sum(1 for v in hashes.values() if v is None)},
            {"stage": "3 XML parsed by canon.py", "n": len(screen) - stage_of["unparseable"]},
            {"stage": "4 deterministic screen: body text (outside title/abstract) mentions Naranjo or WHO-UMC",
             "n": len(screen) - stage_of["unparseable"] - stage_of["no_body_mention_of_naranjo_or_who_umc"]},
            {"stage": "5 deterministic screen: a sentence states a numeric/category result near the tool name",
             "n": len(passed)},
            {"stage": "6 case-level reading by the LLM curator (decisions.json)", "n": len(dec),
             "note": "screen-passers without a decision: " + str(len(set(passed) - set(dec)))},
            {"stage": "6a excluded at case level", "n": len(excl),
             "by_reason_bucket": dict(Counter(bucket(r) for r in excl.values()).most_common())},
            {"stage": "7 INCLUDED in the frozen manifest", "n": len(inc)},
        ],
        "screen_rejections": {k: v for k, v in stage_of.items() if k != "passed_screen"},
        "leakage_audit": {
            "cases_audited": len(audit),
            "flags_total": sum(len(a["flags"]) for a in audit),
            "flags_by_category": dict(Counter(f["category"] for a in audit for f in a["flags"])),
        },
        "included_by_split_and_category": {s: {c: by_split[s].get(c, 0) for c in cats} for s in by_split},
        "included_by_licence": dict(Counter(c["license"] for c in inc)),
    }
    (HERE / "STAGE_COUNTS.json").write_text(json.dumps(out, indent=1, ensure_ascii=False) + "\n")
    print(json.dumps(out["stages"], indent=1))


if __name__ == "__main__":
    main()
