"""Rebuild the four NumPy evidence span pages from the paired TRAIN JSONL."""

import argparse
import json
from collections import Counter
from hashlib import sha256
from pathlib import Path
from zipfile import ZipFile, ZipInfo

import numpy as np

from .inline_overlay import LABELS, LIMIT, contextual_features
from .inline_spans import Note
from .schema import VALUES

SEED = 414512
BOUNDARY_SHIFTS = (
    (-2, 0),
    (-1, 0),
    (1, 0),
    (2, 0),
    (0, -2),
    (0, -1),
    (0, 1),
    (0, 2),
    (-1, 1),
    (1, -1),
)


class _FrozenZipInfo(ZipInfo):
    def __init__(self, filename):
        super().__init__(filename)
        self.create_system = 3
        self.create_version = self.extract_version = 45
        self.external_attr = 0o600 << 16

    def FileHeader(self, zip64=None):
        header = super().FileHeader(zip64)
        # The frozen ZIP64 members mark both 32-bit local size fields with
        # 0xffffffff. Older zipfile versions sometimes write the small sizes.
        if zip64:
            return header[:18] + b"\xff" * 8 + header[26:]
        return header


def _write_page(path, params):
    with ZipFile(path, "w") as archive:
        for name, param in zip(("w", "b", "u", "c"), params, strict=True):
            with archive.open(
                _FrozenZipInfo(f"{name}.npy"), "w", force_zip64=True
            ) as member:
                np.lib.format.write_array(
                    member, param, version=(1, 0), allow_pickle=False
                )


def _sample_candidates(proposals, by_tokens, anchors, rng):
    selected = {location for location, _, _ in anchors}
    for location in sorted(selected):
        left, right = proposals[location]
        for left_shift, right_shift in BOUNDARY_SHIFTS:
            neighbor = left + left_shift, right + right_shift
            if neighbor in by_tokens:
                selected.add(by_tokens[neighbor])
    lengths = np.asarray([right - left + 1 for left, right in proposals])
    for low, high in ((1, 4), (5, 9), (10, 16), (17, LIMIT)):
        bucket = np.flatnonzero((lengths >= low) & (lengths <= high))
        drawn = rng.choice(bucket, size=min(3, len(bucket)), replace=False)
        selected.update(drawn.tolist())
    return sorted(selected)


def _locate_facts(facts, by_bytes):
    located = []
    for fact in facts:
        field, value = fact["field"], fact["value"]
        if value not in VALUES.get(field, ()):
            raise ValueError(f"invalid training finding: {field}:{value}")
        span = tuple(fact["span"])
        if span not in by_bytes:
            raise ValueError(
                f"training finding is outside the candidate intervals: {span}"
            )
        located.append((by_bytes[span], field, value))
    return located


def _training_data(content):
    rng = np.random.default_rng(SEED)
    features, labels = [], []
    counts = Counter()
    candidate_indices = sha256()
    for line in content.splitlines():
        row = json.loads(line)
        note = Note(row["input"])
        proposals = list(note.proposals(LIMIT))
        by_tokens = {pair: i for i, pair in enumerate(proposals)}
        by_bytes = {note.byte_span(pair): i for i, pair in enumerate(proposals)}
        exact = _locate_facts(row["facts"], by_bytes)
        alternatives = _locate_facts(row["alternatives"], by_bytes)
        decoys = _locate_facts(row["suppressed"], by_bytes)
        anchors = exact + alternatives + decoys
        selected = _sample_candidates(proposals, by_tokens, anchors, rng)
        target = {i: f"{field}:{value}" for i, field, value in exact}
        candidate_indices.update(np.asarray(selected, dtype="<i4").tobytes() + b"|")
        labels.extend(target.get(i, "") for i in selected)
        features.append(contextual_features(note, [proposals[i] for i in selected]))
        counts.update(
            notes=1,
            facts=len(exact),
            alternatives=len(alternatives),
            scope_decoys=len(decoys),
            candidates=len(selected),
        )
    if not labels:
        raise ValueError("TRAIN must contain text with candidate intervals")
    return np.concatenate(features), labels, counts, candidate_indices.hexdigest()


def _fit_head(matrix, selected, classes, width, epochs, seed):
    """Fit one head using the prototype's float32 weighted Adam updates."""
    rng = np.random.default_rng(seed)
    targets = {label: index for index, label in enumerate(classes)}
    ids = np.array([targets.get(label, 0) for label in selected])
    weights = np.ones(len(ids), dtype=np.float32)
    weights[ids > 0] = min(7.0, max(2.0, 0.22 * len(ids) / max(1, (ids > 0).sum())))
    params = [
        rng.normal(0, 0.06, (matrix.shape[1], width)).astype(np.float32),
        np.zeros(width, dtype=np.float32),
        rng.normal(0, 0.09, (width, len(classes))).astype(np.float32),
        np.zeros(len(classes), dtype=np.float32),
    ]
    moments = [np.zeros_like(array) for array in params]
    variances = [np.zeros_like(array) for array in params]
    w, b, u, c = params
    step = 0
    for epoch in range(epochs):
        order = rng.permutation(len(matrix))
        for start in range(0, len(matrix), 1024):
            batch = order[start : start + 1024]
            inputs, target = matrix[batch], ids[batch]
            hidden = np.maximum(inputs @ w + b, 0)
            logits = hidden @ u + c
            error = np.exp(logits - logits.max(axis=1, keepdims=True))
            error /= error.sum(axis=1, keepdims=True)
            error[np.arange(len(batch)), target] -= 1
            sample_weights = weights[batch]
            error *= (sample_weights / sample_weights.sum())[:, None]
            hidden_gradient = (error @ u.T) * (hidden > 0)
            gradients = (
                inputs.T @ hidden_gradient,
                hidden_gradient.sum(axis=0),
                hidden.T @ error,
                error.sum(axis=0),
            )
            step += 1
            for param, gradient, moment, variance in zip(
                params, gradients, moments, variances, strict=True
            ):
                moment *= 0.9
                moment += 0.1 * gradient
                variance *= 0.999
                variance += 0.001 * gradient * gradient
                param -= (
                    0.003
                    * (moment / (1 - 0.9**step))
                    / (np.sqrt(variance / (1 - 0.999**step)) + 1e-8)
                )
        print(f"width={width} epoch={epoch + 1} batches={step}", flush=True)
    return params


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--train", type=Path, required=True, help="paired sentence TRAIN JSONL"
    )
    parser.add_argument(
        "--out", type=Path, required=True, help="new directory for trained pages"
    )
    parser.add_argument(
        "--width",
        type=int,
        default=64,
        help="Use 64 for the released profile. Other widths are experimental.",
    )
    parser.add_argument("--epochs", type=int, default=8)
    args = parser.parse_args(argv)
    if args.width < 1 or args.epochs < 1:
        parser.error("--width and --epochs must be positive")
    if args.out.exists():
        parser.error(f"--out already exists: {args.out}")

    content = args.train.read_bytes()
    matrix, labels, counts, candidate_sha256 = _training_data(content)
    parameters = {
        group: _fit_head(matrix, labels, classes, args.width, args.epochs, SEED + index)
        for index, (group, classes) in enumerate(LABELS.items())
    }
    manifest = {
        "parameters": {},
        "training": counts,
        "training_sha256": sha256(content).hexdigest(),
        "candidate_indices_sha256": candidate_sha256,
    }
    args.out.mkdir()
    for group, params in parameters.items():
        path = args.out / f"{group}.npz"
        _write_page(path, params)
        manifest["parameters"][group] = {
            "count": sum(param.size for param in params),
            "sha256": sha256(path.read_bytes()).hexdigest(),
        }
    (args.out / "training.json").write_text(
        json.dumps(manifest, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
        newline="\n",
    )


if __name__ == "__main__":
    main()
