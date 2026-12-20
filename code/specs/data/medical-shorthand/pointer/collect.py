"""Collect local-teacher clauses, retaining every original completion.

This adapter never approves gold or touches the existing reviewed-export gate.
It produces a separate, clearly marked silver ledger for an opt-in experiment.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import core
from model import LocalModel
from runtime import read, write_files
from .clinical_specs import screen, specification
from .contract import checked_record

PROMPT = """Render the supplied structured specification as exactly one short medical
clause in the requested style. Preserve concept, experiencer, negation, certainty
and time. Make the current or historical time explicit. For a query ask an actual
question with a question mark, without asserting its answer. For an uncertainty
make possibility explicit. Do not add findings. Return only JSON with key text.
"""


def collect(root: Path, weights: Path, count: int, seed: int, threads: int):
    if not 1 <= count <= 100000:
        raise core.Invalid("collection count must be 1..100000")
    root.mkdir(parents=True, exist_ok=True, mode=0o700)
    producer = LocalModel(weights, "B", threads)
    identity = {"producer": producer.metadata, "seed": seed, "prompt_sha256": core.digest(PROMPT.encode()),
                "collector_sha256": core.digest(read(Path(__file__))),
                "specification_sha256": core.digest(read(Path(__file__).with_name("clinical_specs.py")))}
    header = root / "collection.json"
    if header.exists():
        if read(header) != core.canonical(identity):
            raise core.Invalid("collection identity changed; use a new directory")
    else:
        write_files(root, {"collection.json": core.canonical(identity)})
    counts = {"accepted_silver": 0, "rejected": 0}
    for index in range(count):
        spec = specification(index, seed)
        name = f"case-{index:07d}.json"
        path = root / name
        if path.exists():
            saved = json.loads(read(path))
            if saved["specification"] != spec:
                raise core.Invalid("resume specification mismatch")
        else:
            raw = producer.complete(PROMPT, json.dumps(spec, sort_keys=True),
                                    {"type": "object", "properties": {"text": {"type": "string"}},
                                     "required": ["text"], "additionalProperties": False}, 180)
            obj = json.loads(raw)
            text = core.text(obj["text"], "rendered clause", 1024)
            reasons = screen(text, spec["items"][0])
            item = {**spec["items"][0], "start": 0, "end": len(text.encode())}
            row = {"id": spec["id"], "text": text, "items": [item], "split": spec["split"],
                   "tier": "exploratory_silver", "origins": [{"id": spec["id"], "family": spec["family"]}]}
            checked_record(row)
            saved = {"specification": spec, "raw_completion": raw, "rejection_reasons": reasons,
                     "status": "rejected" if reasons else "accepted_silver", "record": row}
            write_files(root, {name: core.canonical(saved)})
        counts[saved["status"]] += 1
        if (index + 1) % 16 == 0 or index + 1 == count:
            print(json.dumps({"completed": index + 1, **counts}), flush=True)
    return counts


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("weights", type=Path)
    parser.add_argument("--count", type=int, default=256)
    parser.add_argument("--seed", type=int, default=117)
    parser.add_argument("--threads", type=int, default=4)
    args = parser.parse_args()
    collect(args.root, args.weights, args.count, args.seed, args.threads)
