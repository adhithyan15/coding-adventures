"""CPU-only shared ReLU layer with four independent logistic heads."""

import argparse
import json
import time
from pathlib import Path

from .prose_data import NAMES, encode, read, targets
from .prose_router import BUCKETS, features, segments


def train(count):
    import numpy as np

    rng = np.random.default_rng(718)
    keys = list(count.keys())
    Y = np.array([y for _, y in keys], np.float32)
    weights = np.array([min(4, count[k] ** 0.33) for k in keys], np.float32)
    grams = [np.asarray(g, np.int32) for g, _ in keys]
    params = [
        rng.normal(0, 0.08, (BUCKETS, 24)).astype("f"),
        np.zeros(24, "f"),
        rng.normal(0, 0.2, (24, 4)).astype("f"),
        np.zeros(4, "f"),
    ]
    moments = [np.zeros_like(p) for p in params]
    scales = [np.zeros_like(p) for p in params]
    step = 0
    for epoch in range(7):
        loss = 0.0
        order = rng.permutation(len(keys))
        for start in range(0, len(keys), 384):
            batch = order[start : start + 384]
            ids = [grams[k] for k in batch]
            lengths = np.array(list(map(len, ids)))
            rows = np.repeat(np.arange(len(batch)), lengths)
            cols = np.concatenate(ids)
            norm = np.sqrt(lengths.astype("f"))[:, None]
            em, b, W, c = params
            h = np.maximum(
                0,
                np.add.reduceat(em[cols], lengths.cumsum() - lengths, axis=0) / norm
                + b,
            )
            z = h @ W + c
            y = Y[batch]
            loss += np.sum(np.logaddexp(0, z) - y * z)
            dz = (1 / (1 + np.exp(-z)) - y) * weights[batch, None] / len(batch)
            dh = (dz @ W.T) * (h > 0)
            de = np.zeros_like(em)
            np.add.at(de, cols, (dh / norm)[rows])
            step += 1
            for p, m, s, g in zip(
                params,
                moments,
                scales,
                [de, dh.sum(0), h.T @ dz, dz.sum(0)],
                strict=True,
            ):
                m *= 0.9
                m += 0.1 * g
                s *= 0.999
                s += 0.001 * g * g
                p -= (
                    0.013
                    * np.sqrt(1 - 0.999**step)
                    / (1 - 0.9**step)
                    * m
                    / (np.sqrt(s) + 1e-8)
                )
        print(epoch, float(loss) / len(keys), flush=True)
    return [np.round(p.astype(float), 6) for p in params]


def predict(row, params):
    import numpy as np

    raw = row["input"].encode()
    em, b, W, c = params
    return np.max(
        [
            np.maximum(0, em[list(g)].sum(0) / np.sqrt(len(g)) + b) @ W + c
            for a, z in segments(row["input"])
            if (g := features(raw[a:z]))
        ],
        axis=0,
    )


def threshold(scores, y):
    import numpy as np

    order = np.argsort(-scores)
    tp = np.cumsum(y[order])
    f2 = 5 * tp / (4 * tp[-1] + np.arange(1, len(tp) + 1))
    f2[:-1] *= np.diff(scores[order]) != 0
    return float(scores[order[np.argmax(f2)]]) - 1e-8


def main(argv=None):
    import numpy as np

    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("train", "train-long", "dev", "dev-long", "output"):
        parser.add_argument("--" + name, required=True, type=Path)
    args = parser.parse_args(argv)
    started = time.perf_counter()
    count = encode(read(args.train, ("train-", "curriculum-")))
    count.update(encode(read(args.train_long, ("long-train-", "long-curriculum-"))))
    params = train(count)
    datasets = [
        list(read(args.dev, ("dev-",))),
        list(read(args.dev_long, ("long-dev-",))),
    ]
    selected = [rows[:2000] for rows in datasets]
    logits = np.concatenate(
        [np.array([predict(row, params) for row in rows]) for rows in selected]
    )
    gold = np.array([targets(row) for rows in selected for row in rows])
    thresholds = [threshold(s, y) for s, y in zip(logits.T, gold.T, strict=True)]
    model = dict(
        experts=NAMES,
        thresholds=thresholds,
        **{
            key: p.tolist()
            for key, p in zip(
                ("embed", "bias", "heads", "offsets"), params, strict=True
            )
        },
    )
    with args.output.open("x", encoding="utf-8") as stream:
        json.dump(model, stream, separators=(",", ":"), allow_nan=False)
    print(
        json.dumps(
            {
                "parameters": sum(p.size for p in params),
                "wall_seconds": time.perf_counter() - started,
            }
        )
    )


if __name__ == "__main__":
    main()
