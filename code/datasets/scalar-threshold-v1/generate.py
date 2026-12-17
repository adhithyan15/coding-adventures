"""Generate the fixed CC0 scalar-threshold-v1 dataset."""

from __future__ import annotations

import json
from pathlib import Path

ROWS = (
    ("train-neg-2", "train", -2, -1),
    ("train-neg-1", "train", -1, -1),
    ("train-pos-1", "train", 1, 1),
    ("train-pos-2", "train", 2, 1),
    ("validation-neg-3", "validation", -3, -1),
    ("validation-pos-3", "validation", 3, 1),
    ("test-neg-4", "test", -4, -1),
    ("test-pos-4", "test", 4, 1),
)


def dataset_bytes() -> bytes:
    return b"".join(
        (
            json.dumps(
                {"id": row_id, "partition": partition, "x": x, "target": target},
                ensure_ascii=True,
                separators=(",", ":"),
            )
            + "\n"
        ).encode("utf-8")
        for row_id, partition, x, target in ROWS
    )


if __name__ == "__main__":
    destination = Path(__file__).with_name("rows.jsonl")
    destination.write_bytes(dataset_bytes())
