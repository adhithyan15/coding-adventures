"""Explicit synthetic MYCIN supervision; no physician labels or model endpoint.

This uses the existing reader's structured-state-first renderer and checkpoint
format. The domain catalog, generation source and unchanged renderer are pinned;
clinical reasoning libraries are not used as language-label oracles.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import core
from runtime import read, write_files
from synthetic_reader import data
from synthetic_reader.app import check_loaded_code
from .domain import validate_catalog_bindings


def identity():
    root = Path(__file__).parent
    return {"mycin": {name: core.digest(read(root / name)) for name in
                      ("data.py", "build_catalog.py", "domain.py", "catalog.json")},
            "reader": check_loaded_code()}


LOADED = identity()


def generate(output: Path, count=30000, eval_count=256, seed=6173):
    if identity() != LOADED:
        raise core.Invalid("loaded MYCIN generator changed")
    if (type(count) is not int or not 128 <= count <= 100000
            or type(eval_count) is not int or not 16 <= eval_count <= 2048
            or type(seed) is not int or not 0 <= seed < 2**31):
        raise core.Invalid("invalid MYCIN generation settings")
    raw_catalog = read(Path(__file__).with_name("catalog.json"))
    catalog = json.loads(raw_catalog)
    validate_catalog_bindings(catalog)
    rows, payloads = [], {}
    for split, target in (("train", count), ("dev", eval_count), ("test", eval_count)):
        chosen, seen, index = [], set(), 0
        while len(chosen) < target:
            if index > target * 20:
                raise core.Invalid("MYCIN distinct composition budget exhausted")
            row = data.record(catalog, split, index, seed, 128)
            index += 1
            key = data.normalized(row["text"])
            if key not in seen:
                seen.add(key)
                chosen.append(row)
        payloads[split + ".jsonl"] = b"".join(core.canonical(row) for row in chosen)
        rows.extend(chosen)
    audit = data.audit(rows, catalog)
    manifest = {"version": 1, "tier": data.TIER, "seed": seed, "context": 128,
                "author": catalog["author"], "authorization": catalog["authorization"],
                "clinical_validation": False, "independent_review": False,
                "catalog_sha256": core.digest(raw_catalog), "code": LOADED, "audit": audit,
                "files": {name: {"sha256": core.digest(raw), "bytes": len(raw)} for name, raw in payloads.items()},
                "scope": "two existing MYCIN infection domains; assistant synthetic realization-family holdout"}
    if identity() != LOADED:
        raise core.Invalid("MYCIN generator changed before publication")
    output.mkdir(parents=True, exist_ok=False, mode=0o700)
    write_files(output, {**payloads, "catalog.json": raw_catalog, "manifest.json": core.canonical(manifest)})
    print(json.dumps(audit), flush=True)
    return manifest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--count", type=int, default=30000)
    parser.add_argument("--eval-count", type=int, default=256)
    parser.add_argument("--seed", type=int, default=6173)
    generate(**vars(parser.parse_args()))
