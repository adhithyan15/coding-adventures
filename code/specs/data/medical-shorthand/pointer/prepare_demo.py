"""Prepare an authoring experiment from an unchanged existing MYCIN source quote.

The typed test expectations are structural controls, not clinician-adjudicated
guidance. They never enter reader training. The source's currency is NOT assumed.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import core
from runtime import read, write_files


def prepare(root: Path, existing_asset: Path):
    raw = read(existing_asset)
    block = raw.decode().split("relate dose_capped_under(ceftriaxone, hepatorenal)", 1)[1]
    source, locator = None, None
    for line in block.split("\n"):
        value = line.strip()
        if value.startswith("source ") and source is None:
            source = json.loads(value.removeprefix("source "))
        elif value.startswith("locator ") and locator is None:
            locator = json.loads(value.removeprefix("locator "))
        if source and locator:
            break
    if not source or not locator:
        raise core.Invalid("existing MYCIN warrant is absent")
    vocabulary = {"kind": ["fact", "query", "uncertainty"], "subject": ["mother", "patient"],
                  "predicate": ["condition"], "value": ["hepatic_severe", "renal_severe"],
                  "polarity": ["affirmed", "denied", "unknown"], "certainty": ["certain", "possible", "unknown"],
                  "time": ["current", "historical", "planned", "unspecified"]}
    base = {"name": "hepatorenal", "specialty": "infectious_disease", "revision": "v1",
            "vocabulary": vocabulary, "signatures": {"dose_review": 1},
            "relation_domains": {"dose_review": [["ceftriaxone"]]},
            "inputs": ["finding"],
            "input_constraints": {"finding": [["patient"], None, None, ["affirmed"], ["certain"], ["current"]]},
            "queries": [{"predicate": "dose_review", "args": ["$Drug"]}],
            "applicability": {"population": "restricted adult evidence-screening research interface",
                              "jurisdiction": "inherited US FDA label quotation",
                              "source_date": "live source currency and current clinical applicability not verified",
                              "limitations": "Only severe hepatic/renal tokens are represented. Flag ceftriaxone for dose review when both active conditions hold. No quantity or prescribing-safety verdict; candidate requires clinical validation."}}
    def finding(value, **change):
        return {"kind": "fact", "subject": "patient", "predicate": "condition", "value": value,
                "polarity": "affirmed", "certainty": "certain", "time": "current", **change}
    hepatic, renal = finding("hepatic_severe"), finding("renal_severe")
    tests = [{"name": "both_active", "findings": [hepatic, renal],
              "expected": [{"predicate": "dose_review", "args": ["ceftriaxone"]}]},
             {"name": "hepatic_only", "findings": [hepatic], "expected": []},
             {"name": "renal_only", "findings": [renal], "expected": []}]
    for name, change in (("historical", {"time": "historical"}), ("denied", {"polarity": "denied"}),
                         ("possible", {"kind": "uncertainty", "certainty": "possible"}),
                         ("other_experiencer", {"subject": "mother"}),
                         ("question", {"kind": "query", "polarity": "unknown", "certainty": "unknown"})):
        tests.append({"name": name, "findings": [hepatic, {**renal, **change}], "expected": []})
        tests.append({"name": "both_" + name, "findings": [{**hepatic, **change}, {**renal, **change}], "expected": []})
    root.mkdir(parents=True, exist_ok=False, mode=0o700)
    provenance = {"existing_asset": "code/specs/data/mycin-2026/treatment/antibiotics/dose_caps.adj",
                  "existing_asset_sha256": core.digest(raw), "locator": locator,
                  "source_sha256": core.digest(source.encode()),
                  "basis": "verbatim inherited quotation; live source not refetched",
                  "tests": "caller-supplied structural fixtures; not reader training or clinical adjudication"}
    write_files(root, {"source.txt": source.encode(), "interface.json": core.canonical(base),
                       "tests.json": core.canonical(tests), "provenance.json": core.canonical(provenance)})
    return provenance


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("existing_asset", type=Path)
    args = parser.parse_args()
    print(json.dumps(prepare(args.output, args.existing_asset), indent=2))
