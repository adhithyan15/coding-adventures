"""Bounded-memory, resumable synthetic compositions with disk-backed deduplication.

The bank is small; finished datasets need not be. SQLite indexes normalized text
hashes on disk, and only one shard is materialized. Every row preserves the
teacher-origin IDs and preassigned semantic-family split. Rejections at source
collection are never brought back by composition.
"""
from __future__ import annotations

import argparse
import json
import sqlite3
from pathlib import Path

import core
from runtime import read, write_files
from .contract import checked_record
from .dataset import compose


def normalized_digest(text: str):
    return core.digest(" ".join(text.casefold().split()).encode())


def generate(bank: list[dict], bank_identity: dict, output: Path, *, count: int, seed=117,
             per_shard=512, maximum_bytes=256, eval_count=128) -> dict:
    if not 1 <= count <= 100000000 or not 1 <= eval_count <= 100000 or not 1 <= per_shard <= 4096:
        raise core.Invalid("invalid sharding limits")
    from .dataset import check_isolation
    check_isolation(bank)
    output.mkdir(parents=True, exist_ok=True, mode=0o700)
    settings = {"format": 1, "bank": bank_identity, "train_count": count, "eval_count_per_split": eval_count, "seed": seed,
                "per_shard": per_shard, "maximum_bytes": maximum_bytes,
                "generator_sha256": core.digest(read(Path(__file__))),
                "composition_sha256": core.digest(read(Path(__file__).with_name("dataset.py")))}
    if (output / "settings.json").exists():
        if read(output / "settings.json") != core.canonical(settings):
            raise core.Invalid("resume settings changed")
    else:
        write_files(output, {"settings.json": core.canonical(settings)})
    index_path = output / "dedup.sqlite"
    if index_path.is_symlink():
        raise core.Invalid("dedup index must not be a symlink")
    if not index_path.exists():
        write_files(output, {"dedup.sqlite": b""})
    connection = sqlite3.connect(index_path)
    connection.execute("PRAGMA cache_size=-4096")
    connection.execute("CREATE TABLE IF NOT EXISTS texts (digest TEXT PRIMARY KEY, split TEXT NOT NULL)")
    # This is a disposable index, not an experimental artifact. Rebuild it from
    # immutable shards on resume so stale DB state cannot conceal duplicates.
    connection.execute("DELETE FROM texts")
    connection.commit()
    manifest = {"format": 1, "settings_sha256": core.digest(core.canonical(settings)), "shards": [], "counts": {}}
    try:
        for split in ("train", "dev", "test"):
            target = count if split == "train" else eval_count
            completed, candidate, shard_number = 0, 0, 0
            while completed < target:
                name = f"{split}-{shard_number:07d}.jsonl"
                path = output / name
                if path.exists():
                    rows = [json.loads(line) for line in read(path).splitlines()]
                    if not rows or len(rows) > per_shard:
                        raise core.Invalid("invalid existing shard")
                    for row in rows:
                        checked_record(row)
                        if row["split"] != split:
                            raise core.Invalid("shard split changed")
                        position = int(row["id"].rsplit("-", 1)[1])
                        if row != compose(bank, split, position, seed, maximum_bytes):
                            raise core.Invalid("existing shard differs from pinned composition")
                        candidate = max(candidate, position + 1)
                        found = connection.execute("SELECT split FROM texts WHERE digest=?", (normalized_digest(row["text"]),)).fetchone()
                        if found:
                            raise core.Invalid("duplicate or cross-split text in existing shard")
                        connection.execute("INSERT INTO texts VALUES (?,?)", (normalized_digest(row["text"]), split))
                else:
                    rows = []
                    budget = max(target * 100, 10000)
                    while len(rows) < min(per_shard, target - completed):
                        if candidate > budget:
                            raise core.Invalid("insufficient distinct compositions; do not inflate duplicate volume")
                        row = compose(bank, split, candidate, seed, maximum_bytes)
                        candidate += 1
                        digest = normalized_digest(row["text"])
                        found = connection.execute("SELECT split FROM texts WHERE digest=?", (digest,)).fetchone()
                        if found:
                            if found[0] != split:
                                raise core.Invalid("cross-split composed text collision")
                            continue
                        connection.execute("INSERT INTO texts VALUES (?,?)", (digest, split))
                        rows.append(row)
                    raw = b"".join(core.canonical(row) for row in rows)
                    write_files(output, {name: raw})
                connection.commit()
                raw = read(path)
                manifest["shards"].append({"name": name, "sha256": core.digest(raw), "split": split, "records": len(rows)})
                completed += len(rows)
                shard_number += 1
            manifest["counts"][split] = completed
        if (output / "manifest.json").exists():
            if read(output / "manifest.json") != core.canonical(manifest):
                raise core.Invalid("completed dataset manifest changed")
        else:
            write_files(output, {"manifest.json": core.canonical(manifest)})
    finally:
        connection.close()
    return manifest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bank", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--count", type=int, default=10000, help="distinct training compositions, not independent sources")
    parser.add_argument("--eval-count", type=int, default=128)
    parser.add_argument("--per-shard", type=int, default=512)
    parser.add_argument("--seed", type=int, default=117)
    parser.add_argument("--maximum-bytes", type=int, default=256)
    parser.add_argument("--allow-silver", action="store_true")
    args = parser.parse_args()
    if not args.allow_silver:
        parser.error("exploratory silver requires --allow-silver")
    from .experiment import load_bank
    bank, identity = load_bank(args.bank)
    print(json.dumps(generate(bank, identity, args.output, count=args.count, seed=args.seed,
                              per_shard=args.per_shard, maximum_bytes=args.maximum_bytes, eval_count=args.eval_count), indent=2))
