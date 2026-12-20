"""Ask the same local teacher to repair rejected renderings, without rewriting history.

Accepted parent clauses are copied with their original raw completion. Rejected
clauses receive explicit screen feedback. All outputs remain exploratory silver;
this is data-generation feedback, not clinical adjudication or gold approval.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import core
from model import LocalModel
from runtime import read, write_files
from .clinical_specs import screen
from .collect import PROMPT
from .contract import checked_record
from .experiment import load_bank

FILES = ("repair.py", "clinical_specs.py", "contract.py", "experiment.py", "network.py", "dataset.py", "warmstart.py")


def implementation():
    return {name: core.digest(read(Path(__file__).with_name(name))) for name in FILES}


LOADED_CODE = implementation()


def repair(parent: Path, output: Path, weights: Path, threads=4, producer_factory=LocalModel):
    if implementation() != LOADED_CODE:
        raise core.Invalid("repair implementation changed")
    _, original_identity = load_bank(parent)
    header_raw = read(parent / "collection.json")
    previous_header = json.loads(header_raw)
    model = producer_factory(weights, "B", threads)
    if implementation() != LOADED_CODE:
        raise core.Invalid("repair implementation changed during model loading")
    header = {**previous_header, "producer": model.metadata,
              "repair": {"parent_collection_sha256": core.digest(header_raw), "parent_cases": original_identity["files"],
                         "implementation": LOADED_CODE, "prompt_sha256": core.digest(PROMPT.encode())}}
    if output.exists():
        if read(output / "collection.json") != core.canonical(header):
            raise core.Invalid("repair resume identity differs")
    else:
        output.mkdir(parents=True, mode=0o700)
        copies = {"collection.json": core.canonical(header), "parent/collection.json": header_raw}
        for name, digest in original_identity["files"].items():
            raw = read(parent / name)
            if core.digest(raw) != digest:
                raise core.Invalid("parent ledger changed")
            copies["parent/" + name] = raw
        copies.update({"software/" + name: read(Path(__file__).with_name(name)) for name in FILES})
        write_files(output, copies)
    current_collection = core.digest(core.canonical(header))
    counts = {"accepted_silver": 0, "rejected": 0, "new_calls": 0}
    for name in sorted(original_identity["files"]):
        path = output / name
        if path.exists():
            saved = json.loads(read(path))
        else:
            original = json.loads(read(output / "parent" / name))
            spec = original["specification"]
            raw = original["raw_completion"]
            text = json.loads(raw)["text"]
            reasons = screen(text, spec["items"][0])
            attempts = [{"raw_completion": raw, "rejection_reasons": reasons,
                         "producer_collection": core.digest(header_raw)}]
            request_errors = []
            for _ in range(2):
                if not reasons:
                    break
                if implementation() != LOADED_CODE:
                    raise core.Invalid("repair implementation changed during run")
                payload = {**spec, "previous_rendering": text, "validation_errors": reasons,
                           "request": "Return a new clause that explicitly preserves every requested qualifier."}
                try:
                    response = model.complete(PROMPT, json.dumps(payload, sort_keys=True),
                                               {"type": "object", "properties": {"text": {"type": "string"}},
                                                "required": ["text"], "additionalProperties": False}, 180)
                    counts["new_calls"] += 1
                except (core.Invalid, ValueError) as error:
                    request_errors.append({"reason": str(error), "raw_completion_returned": False})
                    break
                try:
                    candidate = core.text(json.loads(response)["text"], "repaired clause", 1024)
                except (core.Invalid, ValueError, KeyError, TypeError) as error:
                    request_errors.append({"reason": str(error), "raw_completion_returned": True, "raw": response})
                    break
                raw, text = response, candidate
                reasons = screen(text, spec["items"][0])
                attempts.append({"raw_completion": raw, "rejection_reasons": reasons,
                                 "producer_collection": current_collection})
            row = {"id": spec["id"], "text": text,
                   "items": [{**spec["items"][0], "start": 0, "end": len(text.encode())}],
                   "split": spec["split"], "tier": "exploratory_silver",
                   "origins": [{"id": spec["id"], "family": spec["family"]}]}
            checked_record(row)
            if implementation() != LOADED_CODE:
                raise core.Invalid("repair implementation changed before publication")
            saved = {"specification": spec, "raw_completion": raw, "rejection_reasons": reasons,
                     "status": "rejected" if reasons else "accepted_silver", "record": row,
                     "attempts": attempts, "request_errors": request_errors,
                     "parent_sha256": original_identity["files"][name]}
            write_files(output, {name: core.canonical(saved)})
        counts[saved["status"]] += 1
        if sum(counts[k] for k in ("accepted_silver", "rejected")) % 16 == 0:
            print(json.dumps(counts), flush=True)
    load_bank(output)
    return counts


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("parent", "output", "weights"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--threads", type=int, default=4)
    args = parser.parse_args()
    print(json.dumps(repair(args.parent, args.output, args.weights, args.threads)))
