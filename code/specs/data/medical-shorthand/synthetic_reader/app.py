"""Explicit local filesystem boundary for synthetic corpora and inference.

There is no teacher endpoint: the saved catalog is the author. The source tier
and positive training opt-in deliberately distinguish these records from the
historical local-open-weights ledger and human-reviewed clinical exports.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import core
from runtime import read, write_files
from . import data


def code_identity():
    here = Path(__file__).parent
    own = {name: core.digest(read(here / name)) for name in
           ("__init__.py", "data.py", "app.py", "train.py", "demo.py", "catalog.json", "normalization.py", "evaluate.py")}
    # Hash selected pointer sources without importing the numeric adapter.
    pointer_names = ("contract.py", "dataset.py", "clinical_specs.py", "network.py", "experiment.py",
                     "warmstart.py", "repair.py", "model_assets.py")
    pointer = {name: core.digest(read(here.parent / "pointer" / name)) for name in pointer_names}
    return {"synthetic_reader": own, "pointer": pointer,
            "core.py": core.digest(read(here.parent / "core.py"))}


LOADED_CODE = code_identity()


def check_loaded_code():
    if code_identity() != LOADED_CODE:
        raise core.Invalid("loaded synthetic reader implementation changed")
    return json.loads(json.dumps(LOADED_CODE))


def generate(output: Path, *, count=20000, eval_count=256, seed=4919, context=128):
    code = check_loaded_code()
    if (type(count) is not int or not 128 <= count <= 100000
            or type(eval_count) is not int or not 16 <= eval_count <= 2048
            or type(seed) is not int or not 0 <= seed < 2**31):
        raise core.Invalid("dataset counts/seed exceed bounded bootstrap settings")
    catalog_raw = read(Path(__file__).with_name("catalog.json"))
    catalog = json.loads(catalog_raw)
    data.validate_catalog(catalog)
    rows = []
    payloads = {}
    for split, target in (("train", count), ("dev", eval_count), ("test", eval_count)):
        selected, seen, index = [], set(), 0
        while len(selected) < target:
            if index >= target * 20:
                raise core.Invalid("distinct realization budget exhausted")
            row = data.record(catalog, split, index, seed, context)
            index += 1
            key = data.normalized(row["text"])
            if key not in seen:
                selected.append(row)
                seen.add(key)
        payloads[split + ".jsonl"] = b"".join(core.canonical(row) for row in selected)
        rows.extend(selected)
    audit = data.audit(rows, catalog)
    manifest = {"version": 1, "tier": data.TIER, "seed": seed, "context": context,
                "author": catalog["author"], "authorization": catalog["authorization"],
                "independent_review": False, "clinical_validation": False,
                "code": code, "audit": audit,
                "files": {name: {"sha256": core.digest(raw), "bytes": len(raw)} for name, raw in payloads.items()},
                "catalog_sha256": core.digest(catalog_raw),
                "assumptions": ["Unmarked asserted shorthand is current; unmarked questions have unspecified time.",
                                "Unmarked subject is patient within these synthetic notes.",
                                "Aliases are declared training supervision, not uniquely interpretable in arbitrary clinical text.",
                                "Medication questions establish neither use nor a particular clinical purpose."]}
    if check_loaded_code() != code:
        raise core.Invalid("generation implementation changed")
    output.mkdir(parents=True, exist_ok=False, mode=0o700)
    write_files(output, {**payloads, "catalog.json": catalog_raw, "manifest.json": core.canonical(manifest)})
    return manifest


def bounded_read(path: Path, maximum: int) -> bytes:
    # Caller-selected corpus roots are trusted local paths, not remote uploads.
    # Check both the pre-read size and bounded result to reject accidental
    # oversized input; this is not a filesystem capability confinement boundary.
    if path.stat().st_size > maximum:
        raise core.Invalid("synthetic corpus file exceeds allocation limit")
    with path.open("rb") as stream:
        raw = stream.read(maximum + 1)
    if len(raw) > maximum:
        raise core.Invalid("synthetic corpus grew beyond allocation limit")
    return raw


def load_dataset(root: Path):
    check_loaded_code()
    manifest_raw = bounded_read(root / "manifest.json", 65536)
    manifest = json.loads(manifest_raw)
    if (manifest.get("version") != 1 or manifest.get("tier") != data.TIER
            or set(manifest.get("files", {})) != {"train.jsonl", "dev.jsonl", "test.jsonl"}):
        raise core.Invalid("unsupported synthetic dataset manifest")
    catalog_raw = bounded_read(root / "catalog.json", 65536)
    if core.digest(catalog_raw) != manifest["catalog_sha256"]:
        raise core.Invalid("synthetic catalog hash differs")
    catalog = json.loads(catalog_raw)
    data.validate_catalog(catalog)
    rows = []
    grouped = {}
    for split in ("train", "dev", "test"):
        name = split + ".jsonl"
        raw = bounded_read(root / name, 256 * 1024 * 1024)
        if (core.digest(raw) != manifest["files"][name]["sha256"]
                or len(raw) != manifest["files"][name]["bytes"]):
            raise core.Invalid("synthetic dataset hash/size differs")
        selected = []
        for line in raw.splitlines():
            if len(line) > 32768 or len(selected) >= (100000 if split == "train" else 2048):
                raise core.Invalid("synthetic dataset row count/size exceeds limit")
            row = json.loads(line)
            index = int(row["id"].rsplit("-", 1)[1])
            if (index > 2000000 or row["split"] != split
                    or row != data.record(catalog, split, index, manifest["seed"], manifest["context"])):
                raise core.Invalid("stored labels differ from declared deterministic authoring")
            selected.append(row)
        grouped[split] = selected
        rows.extend(selected)
    audit = data.audit(rows, catalog)
    if audit != manifest["audit"] or any(not grouped[s] for s in grouped):
        raise core.Invalid("synthetic corpus audit differs")
    check_loaded_code()
    return grouped, {"manifest_sha256": core.digest(manifest_raw), "files": manifest["files"], "context": manifest["context"],
                     "catalog_sha256": manifest["catalog_sha256"], "audit": audit}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    gen = commands.add_parser("generate")
    gen.add_argument("output", type=Path)
    gen.add_argument("--count", type=int, default=20000)
    gen.add_argument("--eval-count", type=int, default=256)
    gen.add_argument("--seed", type=int, default=4919)
    gen.add_argument("--context", type=int, default=128)
    check = commands.add_parser("audit")
    check.add_argument("root", type=Path)
    extract = commands.add_parser("extract")
    extract.add_argument("student", type=Path)
    extract.add_argument("note", type=Path)
    extract.add_argument("output", type=Path)
    extract.add_argument("--alias-catalog", type=Path)
    args = vars(parser.parse_args())
    command = args.pop("command")
    if command == "generate":
        result = generate(**args)
    elif command == "audit":
        result = load_dataset(**args)[1]
    else:
        from pointer.experiment import extract as predict, load_student
        p, config, vocabulary, manifest = load_student(args["student"])
        source = bounded_read(args["note"], config.context)
        completion, withheld = predict(p, config, vocabulary, source, manifest["training"]["selected_threshold"])
        raw_completion = completion
        extra = {}
        if args["alias_catalog"] is not None:
            from .normalization import make_table, normalize
            table = make_table(json.loads(bounded_read(args["alias_catalog"], 65536)))
            completion, grounding = normalize(source, raw_completion, table)
            extra = {"alias-table.json": core.canonical(table), "normalization.json": core.canonical(grounding)}
        check_loaded_code()
        args["output"].mkdir(parents=True, exist_ok=False, mode=0o700)
        result = {"weights_sha256": manifest["weights_sha256"], "withheld": withheld,
                  "validated": core.validate(source, completion)}
        write_files(args["output"], {"note.txt": source, "completion.json": core.canonical(completion),
                                    "raw-completion.json": core.canonical(raw_completion),
                                    "report.json": core.canonical(result), **extra})
    print(json.dumps(result), flush=True)


if __name__ == "__main__":
    main()
