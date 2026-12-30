"""Refit three symptom heads using only TRAIN and DEV, keeping routing fixed."""

import argparse
import json
import shutil
from collections import Counter
from hashlib import sha256
from pathlib import Path

from .contrast import TARGETS, generate_contrasts
from .pool import features, load, score
from .schema import GROUPS
from .selective import isotonic_table, score_records
from .train import encode, fit, threshold, write_json


def _records(path):
    with path.open(encoding="utf-8") as stream:
        for line in stream:
            yield json.loads(line)


def refine(base, train, dev, out):
    if out.exists():
        raise FileExistsError(out)
    out.mkdir(parents=True)
    model = out / "model"
    model.mkdir()
    for name in ("router", *GROUPS):
        shutil.copyfile(base / f"{name}.json", model / f"{name}.json")
    dev_records = list(_records(dev))
    if not all(r["id"].startswith("dev-") for r in dev_records):
        raise ValueError("Expected DEV records only")
    dev_rows = [row for r in dev_records for row in encode(r)[0]]
    dev_texts = {raw.lower() for raw, _ in dev_rows}
    rows = []
    for record in _records(train):
        if not record["id"].startswith(("train-", "curriculum-")):
            raise ValueError("Expected original and first curriculum TRAIN rows")
        rows.extend(encode(record)[0])
    counts = Counter(rows)
    added = []
    digest = sha256()
    with (out / "contrast.jsonl").open("wb") as stream:
        for record in generate_contrasts():
            encoded, missing = encode(record)
            if missing or len(encoded) != 4:
                raise ValueError("Unaligned training evidence")
            if any(raw.lower() in dev_texts for raw, _ in encoded):
                raise ValueError("Repeated DEV clause")
            line = (
                json.dumps(record, ensure_ascii=False, sort_keys=True) + "\n"
            ).encode()
            digest.update(line)
            stream.write(line)
            added.extend(encoded)
    rows.extend(added)
    counts.update(added)
    models = {name: load(model / f"{name}.json") for name in GROUPS}
    router = load(model / "router.json")
    policy = load(base / "selective.json")
    steps = 0
    for target in TARGETS:
        # Keep the P3 label-specific random seeds and 16,384-update budget.
        seed = 8500 + list(_labels()).index(target)
        head = fit(rows, counts, lambda other, label=target: other == label, seed)
        head["threshold"] = threshold(
            [score(head, features(raw)) for raw, _ in dev_rows],
            [other == target for _, other in dev_rows],
        )
        steps += head["vm_steps"]
        models["symptom"][target] = head
        print("Refit", target, flush=True)
    write_json(model / "symptom.json", models["symptom"])
    _, observations = score_records(dev_records, router, models)
    for label in TARGETS:
        policy["calibration"][label] = isotonic_table(observations[label])
    write_json(model / "selective.json", policy)
    write_json(
        out / "fit.json",
        {
            "vm_steps": steps,
            "new_clauses": len(added),
            "total_clauses": len(rows),
            "new_train_sha256": digest.hexdigest(),
            "targets": TARGETS,
        },
    )


def _labels():
    from .schema import VALUES

    for field in GROUPS["symptom"]:
        for value in VALUES[field]:
            yield f"{field}:{value}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("base", "train", "dev", "out"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    refine(args.base, args.train, args.dev, args.out)


if __name__ == "__main__":
    main()
