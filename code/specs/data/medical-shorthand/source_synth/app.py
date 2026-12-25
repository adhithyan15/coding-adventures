"""Explicit local source/corpus adapter with bounded compressed shards.

No network is reachable here. The bundled source bank is captured separately;
generation writes a fresh private root and publishes a manifest only after all
shards pass global uniqueness/split/byte checks. Interrupted roots fail closed.
"""
from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import os
import re
import sqlite3
import tempfile
from collections import Counter
from pathlib import Path

import core
from runtime import read, write_files
from pointer.contract import ATTRIBUTES, checked_record
from . import render

HERE = Path(__file__).resolve().parent
SHARD = re.compile(r"(train|dev|test)_[0-9]{5}\.jsonl\.gz\Z")
SOURCE = re.compile(r"(?:registry\.json|medspacy(?:-LICENSE)?\.txt|synthea(?:-LICENSE)?\.txt|PMC[0-9]+\.txt)\Z")


def identity():
    paths = [HERE / n for n in ("__init__.py", "render.py", "app.py", "train.py", "catalog.json", "development_cases.json")]
    paths += [HERE.parent / n for n in ("core.py", "runtime.py", "pointer/contract.py", "pointer/network.py",
              "pointer/experiment.py", "pointer/warmstart.py", "synthetic_reader/data.py", "synthetic_reader/normalization.py",
              "mycin_session/domain.py", "synthetic_reader/evaluate.py")]
    paths += sorted((HERE / "basis").iterdir())
    return {str(p.relative_to(HERE.parent)): core.digest(read(p)) for p in paths if p.is_file()}


LOADED = identity()


def check_code():
    if identity() != LOADED:
        raise core.Invalid("source-informed implementation/basis changed after loading")
    return LOADED


def source_reader(root):
    if root.is_symlink():
        raise core.Invalid("source bank must not be a symlink")
    def selected(name):
        if not isinstance(name, str) or not SOURCE.fullmatch(name):
            raise core.Invalid("unsafe source bank filename")
        return read(root / name)
    return selected


def open_new(path):
    return os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "wb")


class Unique:
    """Disk-backed exact text keys; SQL values never become SQL syntax."""
    def __init__(self, filename):
        self.db = sqlite3.connect(filename)
        self.db.executescript("CREATE TABLE notes(text TEXT PRIMARY KEY); CREATE TABLE clauses(text TEXT PRIMARY KEY, split TEXT, meaning TEXT);")
        self.db.execute("BEGIN")  # One disposable index transaction, not a disk fsync for every note.

    def accept(self, row):
        self.db.execute("SAVEPOINT candidate")
        try:
            self.db.execute("INSERT INTO notes VALUES (?)", (" ".join(row["text"].casefold().split()),))
            source = row["text"].encode()
            for item in row["items"]:
                text = " ".join(source[item["start"]:item["end"]].decode().casefold().split())
                signature = (row["split"], core.digest(core.canonical({k: item[k] for k in ATTRIBUTES})))
                old = self.db.execute("SELECT split, meaning FROM clauses WHERE text=?", (text,)).fetchone()
                if old is not None and old != signature:
                    raise core.Invalid("cross-split or conflicting clause text")
                self.db.execute("INSERT OR IGNORE INTO clauses VALUES (?, ?, ?)", (text, *signature))
        except (sqlite3.IntegrityError, core.Invalid):
            self.db.execute("ROLLBACK TO candidate")
            self.db.execute("RELEASE candidate")
            return False
        self.db.execute("RELEASE candidate")
        return True

    def counts(self):
        return {"distinct_notes": self.db.execute("SELECT count(*) FROM notes").fetchone()[0],
                "distinct_clauses": self.db.execute("SELECT count(*) FROM clauses").fetchone()[0]}

    def close(self):
        self.db.close()


def file_hash(path):
    if path.is_symlink() or not path.is_file():
        raise core.Invalid("expected a regular corpus file")
    h = hashlib.sha256()
    with path.open("rb") as f:
        while chunk := f.read(1024 * 1024):
            h.update(chunk)
    return h.hexdigest()


def generate(output, count=1000000, eval_count=2048, shard_size=50000, seed=42719):
    check_code()
    if (type(count) is not int or not 128 <= count <= 2000000
            or type(eval_count) is not int or not 16 <= eval_count <= 4096
            or type(shard_size) is not int or not 128 <= shard_size <= 50000
            or type(seed) is not int or not 0 <= seed < 2**31):
        raise core.Invalid("invalid sharded generation settings")
    raw_catalog = read(HERE / "catalog.json")
    catalog = json.loads(raw_catalog)
    cues = render.profile(source_reader(HERE / "basis"))
    render.validate_inputs(catalog, cues)
    output.mkdir(parents=True, exist_ok=False, mode=0o700)
    write_files(output, {"catalog.json": raw_catalog, "profile.json": core.canonical(cues)})
    write_files(output / "basis", {p.name: read(p) for p in (HERE / "basis").iterdir() if p.is_file()})
    files, counts, schema = {}, Counter(), {k: set() for k in ATTRIBUTES}
    with tempfile.TemporaryDirectory(prefix="owned-index-", dir=output) as temp:
        index = Unique(Path(temp) / "uniqueness.sqlite3")
        try:
            for split, target in (("train", count), ("dev", eval_count), ("test", eval_count)):
                accepted, candidate, number = 0, 0, 0
                while accepted < target:
                    name = f"{split}_{number:05d}.jsonl.gz"
                    rows, raw_bytes = 0, 0
                    with open_new(output / name) as stream:
                        with gzip.GzipFile(filename="", mode="wb", fileobj=stream, mtime=0, compresslevel=5) as zipped:
                            while rows < min(shard_size, target - accepted):
                                if candidate > target * 100:
                                    raise core.Invalid("unique semantic/text generation budget exhausted")
                                selected = candidate
                                candidate += 1
                                try:
                                    row = render.record(catalog, cues, split, selected, seed)
                                except core.Invalid as error:
                                    if str(error) != "no source-informed clause fits context":
                                        raise
                                    counts["overlength_candidates_rejected"] += 1
                                    continue
                                if render.semantic_split(row["items"]) != split:
                                    continue
                                if not index.accept(row):
                                    counts["duplicate_or_conflicting_candidates_rejected"] += 1
                                    continue
                                raw = core.canonical(row)
                                if len(raw) > 32768:
                                    raise core.Invalid("authored row exceeds line budget")
                                zipped.write(raw)
                                rows += 1
                                raw_bytes += len(raw)
                                counts[split] += 1
                                counts[row["generator"]] += 1
                                counts["contrast_emitted"] += row.get("contrast_emitted", False)
                                for item in row["items"]:
                                    for k in ("kind", "polarity", "subject", "time"):
                                        counts[k + ":" + item[k]] += 1
                                    if split == "train":
                                        for k in ATTRIBUTES:
                                            schema[k].add(item[k])
                    files[name] = {"sha256": file_hash(output / name), "bytes": (output / name).stat().st_size,
                                   "raw_bytes": raw_bytes, "rows": rows, "split": split}
                    accepted += rows
                    number += 1
                    check_code()
                    print(json.dumps({"split": split, "written": accepted, "target": target, "shard": name}), flush=True)
            uniqueness = index.counts()
        finally:
            index.close()
    manifest = {"format": "source_synthetic_corpus_v1", "tier": "assistant_synthetic_unreviewed", "context": 128,
                "seed": seed, "code": LOADED, "catalog_sha256": core.digest(raw_catalog),
                "profile_sha256": core.digest(core.canonical(cues)), "files": files,
                "counts": dict(counts), "uniqueness": uniqueness, "train_schema": {k: sorted(v) for k, v in schema.items()},
                "clinical_validation": False, "source_role": "linguistic cues/style only; invented intended medical frames",
                "split_policy": "held-out realization families and sorted deduplicated semantic compositions; warm-start exposure separately recorded"}
    check_code()
    write_files(output, {"manifest.json": core.canonical(manifest)})
    return manifest


def load(root, *, manifest_raw=None):
    check_code()
    manifest_raw = read(root / "manifest.json") if manifest_raw is None else manifest_raw
    if not isinstance(manifest_raw, bytes) or len(manifest_raw) > 128 * 1024:
        raise core.Invalid("corpus manifest byte budget exceeded")
    manifest = json.loads(manifest_raw)
    if (manifest.get("format") != "source_synthetic_corpus_v1" or manifest.get("code") != LOADED
            or manifest.get("tier") != "assistant_synthetic_unreviewed" or manifest.get("clinical_validation") is not False
            or type(manifest.get("seed")) is not int or not 0 <= manifest["seed"] < 2**31
            or type(manifest.get("context")) is not int or manifest["context"] != 128
            or not isinstance(manifest.get("files"), dict) or not 3 <= len(manifest["files"]) <= 128):
        raise core.Invalid("unsupported corpus or source epoch")
    catalog_raw, profile_raw = read(root / "catalog.json"), read(root / "profile.json")
    if core.digest(catalog_raw) != manifest["catalog_sha256"] or core.digest(profile_raw) != manifest["profile_sha256"]:
        raise core.Invalid("corpus catalog/profile changed")
    catalog, cues = json.loads(catalog_raw), json.loads(profile_raw)
    render.validate_inputs(catalog, cues)
    if catalog_raw != read(HERE / "catalog.json") or cues != render.profile(source_reader(HERE / "basis")):
        raise core.Invalid("corpus differs from independently installed source/catalog authority")
    if render.profile(source_reader(root / "basis")) != cues:
        raise core.Invalid("source basis/profile differs")
    for name, entry in manifest["files"].items():
        if (not SHARD.fullmatch(name) or not isinstance(entry, dict)
                or set(entry) != {"sha256", "bytes", "raw_bytes", "rows", "split"}
                or any(type(entry[k]) is not int for k in ("rows", "bytes", "raw_bytes"))
                or name.split("_")[0] != entry["split"]
                or type(entry["rows"]) is not int or not 1 <= entry["rows"] <= 50000
                or not 1 <= entry["bytes"] <= 32 * 1024 * 1024
                or not 1 <= entry["raw_bytes"] <= 256 * 1024 * 1024):
            raise core.Invalid("invalid shard path or byte/row budget")
    for split, minimum, maximum in (("train", 128, 2000000), ("dev", 16, 4096), ("test", 16, 4096)):
        total = sum(e["rows"] for e in manifest["files"].values() if e["split"] == split)
        if not minimum <= total <= maximum or manifest["counts"].get(split) != total:
            raise core.Invalid("corpus split count budget or manifest differs")
    return manifest, catalog, cues


def rows(root, manifest, catalog, cues, split, *, regenerate=True):
    for name, entry in sorted(manifest["files"].items()):
        if entry["split"] != split:
            continue
        if (root / name).stat().st_size != entry["bytes"] or file_hash(root / name) != entry["sha256"]:
            raise core.Invalid("compressed shard changed")
        count, total = 0, 0
        with gzip.open(root / name, "rb") as f:
            while line := f.readline(32769):
                count += 1
                total += len(line)
                if len(line) > 32768 or count > entry["rows"] or total > entry["raw_bytes"]:
                    raise core.Invalid("decompressed shard budget exceeded")
                row = json.loads(line)
                checked_record(row)
                if row["split"] != split or render.semantic_split(row["items"]) != split:
                    raise core.Invalid("semantic case crossed partitions")
                index = int(row["id"].rsplit("-", 1)[1])
                if not 0 <= index <= 200000000:
                    raise core.Invalid("candidate index exceeds bound")
                if regenerate and row != render.record(catalog, cues, split, index, manifest["seed"]):
                    raise core.Invalid("intended labels/ancestry differ from source generator")
                yield row
        if count != entry["rows"] or total != entry["raw_bytes"]:
            raise core.Invalid("incomplete decompressed shard")
        if file_hash(root / name) != entry["sha256"]:
            raise core.Invalid("shard changed while reading")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--count", type=int, default=1000000)
    parser.add_argument("--eval-count", type=int, default=2048)
    parser.add_argument("--shard-size", type=int, default=50000)
    parser.add_argument("--seed", type=int, default=42719)
    generate(**vars(parser.parse_args()))
