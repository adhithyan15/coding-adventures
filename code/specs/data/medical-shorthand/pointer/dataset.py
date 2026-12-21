"""Pure, deterministic composition after source-family split assignment.

Millions of compositions can exercise a reader, but do not become millions of
independent clinical sources. Origin IDs survive every augmentation for audit.
Only layout and case are changed; no new narrative wording is authored here.
"""
from __future__ import annotations

import random

import core
from .contract import checked_record


def family_split(family: str) -> str:
    bucket = int(core.digest(family.encode())[:8], 16) % 100
    return "train" if bucket < 80 else "dev" if bucket < 90 else "test"


def check_isolation(records: list[dict]) -> None:
    seen = {"origin": {}, "family": {}, "text": {}}
    for row in records:
        checked_record(row)
        split = row.get("split")
        if split not in ("train", "dev", "test"):
            raise core.Invalid("invalid data split")
        for origin in row.get("origins", []):
            if set(origin) != {"id", "family"} or family_split(origin["family"]) != split:
                raise core.Invalid("source family split differs from record")
            for kind, value in (("origin", origin["id"]), ("family", origin["family"])):
                if value in seen[kind] and seen[kind][value] != split:
                    raise core.Invalid(f"cross-split {kind} collision")
                seen[kind][value] = split
        normalized = " ".join(row["text"].casefold().split())
        if normalized in seen["text"] and seen["text"][normalized] != split:
            raise core.Invalid("cross-split text collision")
        seen["text"][normalized] = split


def compose(bank: list[dict], split: str, index: int, seed: int, maximum_bytes: int = 256) -> dict:
    if type(index) is not int or index < 0 or not 8 <= maximum_bytes <= 2048:
        raise core.Invalid("invalid composition settings")
    pool = [row for row in bank if row["split"] == split]
    if not pool:
        raise core.Invalid(f"no source records for {split}")
    rng = random.Random(f"{seed}:{split}:{index}")
    chosen = rng.sample(pool, min(len(pool), rng.randint(1, 4)))
    text, items, origins = "", [], []
    for source in chosen:
        checked_record(source)
        clause = source["text"]
        # Case can carry meaning (e.g. mM, mm, gene symbols). A generic
        # compositor must preserve it unless the source explicitly permits it.
        if source.get("case_invariant") is True:
            if rng.randrange(5) == 0:
                clause = clause.upper()
            elif rng.randrange(5) == 0:
                clause = clause.lower()
        # Only one full-clause item is admitted from this rendering tier.
        if len(source["items"]) != 1 or (source["items"][0]["start"], source["items"][0]["end"]) != (0, len(source["text"].encode())):
            raise core.Invalid("composition requires one fully anchored clause")
        separator = rng.choice(("; ", "\n", "\t")) if text else ""
        start = len((text + separator).encode())
        if start + len(clause.encode()) > maximum_bytes:
            continue
        text += separator + clause
        items.append({**source["items"][0], "start": start, "end": len(text.encode())})
        origins.extend(source["origins"])
    if not items:
        raise core.Invalid("no source clause fits the context")
    result = {"id": f"{split}-{seed}-{index}", "text": text, "items": items, "split": split,
              "tier": "exploratory_silver", "origins": sorted({o["id"]: o for o in origins}.values(), key=lambda x: x["id"])}
    checked_record(result)
    return result
