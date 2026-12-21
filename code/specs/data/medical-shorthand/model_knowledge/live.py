"""Pinned local reader integration, separated from CPU-only rulebook checks."""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import core
from runtime import Native, read, write_files
from pointer import assets
from . import build

LOADED_SHA256 = core.digest(read(Path(__file__)))


def constrained_schema(base, vocabulary):
    schema = json.loads(core.canonical(base))
    variants = schema.get("properties", {}).get("items", {}).get("items", {}).get("oneOf")
    if not isinstance(variants, list) or len(variants) != 3:
        raise core.Invalid("reader schema needs an array of three assertion alternatives")
    for variant in variants:
        for field in ("subject", "predicate", "value"):
            variant["properties"][field] = {"type": "string", "enum": vocabulary[field]}
    return schema


def live(root: Path, case: Path, weights: Path, native: Native):
    from .app import HERE, LOADED_CODE, guard
    guard()
    store = assets.Store(root / "cas")
    identities = json.loads(read(root / "assets.json"))
    case.mkdir(parents=True, exist_ok=False, mode=0o700)
    source = b"adult; on MTX qwk; Bactrim?"
    prompt = read(HERE / "reader.prompt.md")
    from model import LocalModel, extraction_schema
    vocabulary = store.load(identities["interactions"])[0]["spec"]["vocabulary"]
    schema = constrained_schema(extraction_schema(), vocabulary)
    write_files(case, {"source.bin": source, "prompt.txt": prompt, "schema.json": core.canonical(schema)})
    model = LocalModel(weights, threads=4)
    write_files(case, {"reader.json": core.canonical(model.metadata)})
    raw = model.complete(prompt.decode(), json.dumps({"medical_note": source.decode()}), schema, 1200).encode()
    write_files(case, {"raw-completion.json": raw})
    guard()
    if core.digest(read(Path(__file__))) != LOADED_SHA256:
        raise core.Invalid("loaded live-reader wiring changed")
    interpreted = core.validate(source, json.loads(raw))
    reference = {"items": [
        {**build.finding("demographic", "adult"), "quote": "adult", "occurrence": 0},
        {**build.finding("medication", "methotrexate"), "quote": "on MTX qwk", "occurrence": 0},
        {**build.finding("medication", "trimethoprim_sulfamethoxazole", "unspecified", kind="query", polarity="unknown", certainty="unknown"), "quote": "Bactrim?", "occurrence": 0}], "discards": []}
    from pointer.contract import scores
    expected = core.validate(source, reference)
    score = scores(source, expected["items"], json.loads(raw))
    write_files(case, {"reference.json": core.canonical(reference), "score.json": core.canonical(score)})
    result = assets.create_case(case / "decision", store, list(identities.values()), source, raw, native,
                                {"kind": "live_local_reader_on_test_only_fixture", "reader": model.metadata,
                                 "training_eligible": False, "fixture_not_a_patient_record": True,
                                 "application_code": LOADED_CODE, "live_adapter_sha256": LOADED_SHA256}, allow_candidate=True)
    replay = assets.replay_case(case / "decision", store, native)
    write_files(case, {"report.json": core.canonical({"score": score, "case": result, "replay": replay,
                                                    "complete": interpreted["complete"], "clinical_validation": "not_established"})})
    return {"score": score, "replay": replay}


if __name__ == "__main__":
    from pointer.limits import disable_core_dumps
    disable_core_dumps()
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("root", "case", "weights"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--verify", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(live(args.root, args.case, args.weights, Native(args.cli, args.verify)), indent=2))
