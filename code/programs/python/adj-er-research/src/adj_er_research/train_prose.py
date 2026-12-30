"""Fit independent span MLPs with overlapping null windows."""

import argparse
import json
import shutil
import time
from collections import Counter
from pathlib import Path

from .prose import DIM, vector, windows
from .schema import GROUPS, VALUES


def main(argv=None, *, window_source=windows, epochs=10):
    import numpy as np

    p = argparse.ArgumentParser()
    for name in ("train", "base", "out"):
        p.add_argument("--" + name, type=Path, required=True)
    p.add_argument("--require-cue", action="store_true")
    args = p.parse_args(argv)
    args.out.mkdir(parents=True)
    model = args.out / "model"
    model.mkdir()
    shutil.copyfile(args.base / "router.json", model / "router.json")
    (model / "prose.json").write_text(
        json.dumps({"threshold": 0.5, "require_cue": args.require_cue})
    )
    started = time.perf_counter()
    samples = Counter()
    total = represented = 0
    for line in args.train.open("rb"):
        row = json.loads(line)
        if not row["id"].startswith(("long-train-", "long-curriculum-")):
            raise ValueError("Unexpected source")
        raw = row["input"].encode()
        gold = {tuple(f["span"]): f["field"] + ":" + f["value"] for f in row["facts"]}
        total += len(gold)
        for i, j, buf, ctx in window_source(raw):
            label = gold.get((i, j))
            represented += int(label is not None)
            samples[buf, ctx, label] += 1
    rows = list(samples)
    X = np.zeros((len(rows), DIM), np.float32)
    for n, (buf, ctx, _label) in enumerate(rows):
        for i, x in vector(buf, ctx):
            X[n, i] = x
    metadata = {
        "training_gold": total,
        "represented": represented,
        "windows": sum(samples.values()),
        "distinct": len(samples),
        "models": {},
    }
    print(metadata, flush=True)
    for index, (group, fields) in enumerate(GROUPS.items()):
        t = time.perf_counter()
        labels = [field + ":" + v for field in fields for v in VALUES[field]]
        rng = np.random.default_rng(29516 + index)
        ids = np.array(
            [labels.index(label) + 1 if label in labels else 0 for _, _, label in rows]
        )
        Y = np.eye(len(labels) + 1, dtype=np.float32)[ids]
        weights = np.where(
            ids == 0, 1.0, np.minimum(25.0, len(ids) / max(1, ids.astype(bool).sum()))
        ).astype(np.float32)
        params = [
            rng.normal(0, 0.08, (DIM, 40)).astype(np.float32),
            np.zeros(40, np.float32),
            rng.normal(0, 0.08, (40, Y.shape[1])).astype(np.float32),
            np.zeros(Y.shape[1], np.float32),
        ]
        moment = [np.zeros_like(a) for a in params]
        var = [np.zeros_like(a) for a in params]
        steps = 0
        for _epoch in range(epochs):
            order = rng.permutation(len(X))
            for offset in range(0, len(order), 512):
                ix = order[offset : offset + 512]
                x = X[ix]
                y = Y[ix]
                u, b, v, c = params
                h = np.maximum(x @ u + b, 0)
                logits = h @ v + c
                prob = np.exp(logits - logits.max(axis=1, keepdims=True))
                prob /= prob.sum(axis=1, keepdims=True)
                d = (prob - y) * weights[ix, None] / len(ix)
                dh = (d @ v.T) * (h > 0)
                grads = (x.T @ dh, dh.sum(axis=0), h.T @ d, d.sum(axis=0))
                steps += 1
                for param, g, m, r in zip(params, grads, moment, var, strict=True):
                    m *= 0.9
                    m += 0.1 * g
                    r *= 0.999
                    r += 0.001 * g * g
                    param -= (
                        0.004
                        * m
                        / (1 - 0.9**steps)
                        / (np.sqrt(r / (1 - 0.999**steps)) + 1e-8)
                    )
        page = {
            name: value.tolist()
            for name, value in zip(("w1", "b1", "w2", "b2"), params, strict=True)
        }
        page["labels"] = labels
        (model / (group + ".json")).write_text(
            json.dumps({"_span_reader": page}, sort_keys=True, allow_nan=False)
        )
        metadata["models"][group] = {
            "steps": steps,
            "seconds": time.perf_counter() - t,
            "params": sum(a.size for a in params),
            "positives": int((ids > 0).sum()),
        }
        print(group, metadata["models"][group], flush=True)
    metadata["seconds"] = time.perf_counter() - started
    (args.out / "fit.json").write_text(json.dumps(metadata, indent=2) + "\n")


if __name__ == "__main__":
    main()
