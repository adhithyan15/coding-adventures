"""CPU training for the three-target MLP; only TRAIN paths are accepted."""

import argparse
import hashlib
import json
import platform
import shutil
import time
from collections import Counter
from pathlib import Path

from .assertion_mlp import DIM, TARGETS, predict, vector
from .schema import candidates


def main(argv=None):
    import numpy as np

    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("train", "contrast", "base", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--balanced", action="store_true")
    args = parser.parse_args(argv)
    args.output.mkdir(parents=True)
    START = time.perf_counter()
    SEED = 12541
    HIDDEN = 64
    EPOCHS = 16
    BATCH = 256
    rng = np.random.default_rng(SEED)
    examples = Counter()
    sources = {}
    for path in (args.train, args.contrast):
        digest = hashlib.sha256()
        _count = 0
        with path.open("rb") as stream:
            for _count, line in enumerate(stream, 1):
                digest.update(line)
                case = json.loads(line)
                if not case["id"].startswith(("train-", "curriculum-", "contrast-")):
                    raise ValueError("Only training rows are permitted")
                raw = case["input"].encode()
                gold = {
                    tuple(f["span"]): f["field"] + ":" + f["value"]
                    for f in case["facts"]
                }
                for s in candidates(raw):
                    label = gold.get(s)
                    code = 1 + TARGETS.index(label) if label in TARGETS else 0
                    examples[raw[slice(*s)], code] += 1
        if not _count:
            raise ValueError("Expected nonempty TRAIN input")
        sources[path.name] = {"sha256": digest.hexdigest(), "notes": _count}

    # Generate additional background and negative examples from TRAIN text only.
    # Each original target produces one out-of-scope copy with its cue preserved.
    frames = (
        "Family history: {}",
        "Previously reported {} years earlier",
        "Visitor's own symptoms: {}",
        "Training exercise regarding {}",
        "Old chart: {}",
        "Prior admission only: {}",
        "Remote history of {}",
        "Printed instructions about {}",
    )
    extra = {}
    for raw, code in list(examples):
        if code:
            phrase = (
                frames[int(rng.integers(len(frames)))].format(raw.decode()).encode()
            )
            extra[phrase, 0] = 1
    samples = sorted(examples.keys() | extra.keys())
    X = np.zeros((len(samples), DIM), dtype=np.float32)
    Y = np.zeros((len(samples), 4), dtype=np.float32)
    for num, (raw, code) in enumerate(samples):
        for i, weight in vector(raw):
            X[num, i] = weight
        Y[num, code] = 1
    params = [
        rng.normal(0, 0.05, (DIM, HIDDEN)).astype(np.float32),
        np.zeros(HIDDEN, dtype=np.float32),
        rng.normal(0, 0.1, (HIDDEN, 4)).astype(np.float32),
        np.zeros(4, dtype=np.float32),
    ]
    mom = [np.zeros_like(p) for p in params]
    var = [np.zeros_like(p) for p in params]
    step = 0
    losses = []
    begin = time.perf_counter()
    print("Prepared", X.shape, Y.sum(0), "in", begin - START, flush=True)
    for _epoch in range(EPOCHS):
        order = rng.permutation(len(Y))
        loss = 0.0
        for start in range(0, len(order), BATCH):
            batch = order[start : start + BATCH]
            x = X[batch]
            if args.balanced:
                # Whole-block dropout discourages memorizing repeated surface forms.
                x[rng.random(len(batch)) < 0.65, :512] = 0
            y = Y[batch]
            u, b, v, c = params
            h = np.maximum(x @ u + b, 0)
            logits = h @ v + c
            p = np.exp(logits - logits.max(axis=1, keepdims=True))
            p /= p.sum(axis=1, keepdims=True)
            loss -= float(np.sum(y * np.log(p + 1e-10)))
            delta = (p - y) / len(y)
            if args.balanced:
                delta *= (len(Y) / (4 * Y.sum(axis=0)))[y.argmax(axis=1), None]
            hidden = (delta @ v.T) * (h > 0)
            grads = (x.T @ hidden, hidden.sum(axis=0), h.T @ delta, delta.sum(axis=0))
            step += 1
            for parameter, grad, m, s in zip(params, grads, mom, var, strict=True):
                m *= 0.9
                m += 0.1 * grad
                s *= 0.999
                s += 0.001 * grad**2
                parameter -= (
                    0.003
                    * (m / (1 - 0.9**step))
                    / (np.sqrt(s / (1 - 0.999**step)) + 1e-8)
                )
        losses.append(loss / len(Y))
    end = time.perf_counter()
    checkpoint = dict(
        zip(("w1", "b1", "w2", "b2"), (a.tolist() for a in params), strict=True)
    )
    u, b, v, c = params
    ref = np.maximum(X @ u + b, 0) @ v + c
    p = np.exp(ref - ref.max(axis=1, keepdims=True))
    p /= p.sum(axis=1, keepdims=True)
    error = max(
        float(np.max(np.abs(p[i] - predict(checkpoint, samples[i][0]))))
        for i in range(0, len(samples), 31)
    )
    assert error < 2e-5
    base = args.base
    model = args.output / "model"
    model.mkdir()
    for name in ("router", "timeline", "measurement", "neuro"):
        shutil.copyfile(base / f"{name}.json", model / f"{name}.json")
    policy = json.loads((base / "selective.json").read_bytes())
    symptom = json.loads((base / "symptom.json").read_bytes())
    symptom["_assertion_mlp"] = checkpoint
    (model / "symptom.json").write_text(
        json.dumps(symptom, sort_keys=True, allow_nan=False) + "\n", encoding="utf-8"
    )
    policy["assertion_threshold"] = 0.90
    (model / "selective.json").write_text(
        json.dumps(policy, sort_keys=True, allow_nan=False) + "\n"
    )
    report = {
        "sources": sources,
        "balanced": args.balanced,
        "hash_dropout": 0.65 if args.balanced else 0.0,
        "architecture": [DIM, HIDDEN, 4],
        "parameters": sum(a.size for a in params),
        "seed": SEED,
        "train_clauses": sum(examples.values()),
        "distinct_pairs": len(examples),
        "new_hard_negatives": len(extra),
        "train_samples": len(samples),
        "counts": Y.sum(0).astype(int).tolist(),
        "optimizer": "NumPy float32 Adam",
        "epochs": EPOCHS,
        "updates": step,
        "batch": BATCH,
        "compile_and_features_seconds": begin - START,
        "training_seconds": end - begin,
        "wall_seconds": time.perf_counter() - START,
        "machine": platform.machine(),
        "numpy": np.__version__,
        "python": platform.python_version(),
        "train_loss": losses,
        "max_export_error": error,
    }
    (args.output / "fit.json").write_text(
        json.dumps(report, indent=2, sort_keys=True) + "\n"
    )
    print(json.dumps(report))


if __name__ == "__main__":
    main()
