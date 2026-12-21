"""Owned filesystem/SQLite boundary for new targeted rows and fresh holdouts.

Old data are read, never rewritten. The uniqueness index first receives all
original splits. This makes old held-out literal clauses unavailable to new
training, even though their error categories informed the curriculum design.
"""
import argparse
import gzip
import json
import tempfile
from collections import Counter
from pathlib import Path

import core
from runtime import read, write_files
from pointer.contract import checked_record
from source_synth import app as original
from source_synth import render as source_render
from . import render

HERE = Path(__file__).resolve().parent


def identity():
    own = {"source_curriculum/" + n: core.digest(read(HERE / n)) for n in ("__init__.py", "render.py", "app.py")}
    return {**original.check_code(), **own}


LOADED = identity()


def check_code():
    if identity() != LOADED:
        raise core.Invalid("curriculum generation implementation changed")
    return LOADED


def selected_record(catalog, cues, split, index, seed):
    if split != "train" and index % 2:
        row = source_render.record(catalog, cues, split, index, seed + 7109)
        return {**row, "evaluation_stratum": "fresh_original_grammar"}
    return {**render.record(catalog, split, index, seed), "evaluation_stratum": "targeted"}


def generate(base, output, *, count=100000, eval_count=2048, seed=59377):
    if (any(type(v) is not int for v in (count, eval_count, seed)) or not 16 <= count <= 1000000
            or not 16 <= eval_count <= 4096 or not 0 <= seed < 2**31):
        raise core.Invalid("invalid target generation budget")
    check_code()
    base_raw = read(base / "manifest.json")
    base_manifest, catalog, cues = original.load(base, manifest_raw=base_raw)
    output.mkdir(parents=True, mode=0o700)
    write_files(output, {"catalog.json": read(base / "catalog.json"), "profile.json": read(base / "profile.json")})
    counts, files = Counter(), {}
    with tempfile.TemporaryDirectory(prefix="owned-index-", dir=output) as scratch:
        index = original.Unique(Path(scratch) / "unique.sqlite3")
        try:
            scanned = 0
            for split in ("train", "dev", "test"):
                for row in original.rows(base, base_manifest, catalog, cues, split):
                    if not index.accept(row):
                        raise core.Invalid("original corpus uniqueness changed")
                    scanned += 1
                    if scanned % 100000 == 0:
                        print(json.dumps({"indexed_original_notes": scanned}), flush=True)
            if index.counts() != base_manifest["uniqueness"]:
                raise core.Invalid("original corpus index differs")
            for split, wanted in (("train", count), ("dev", eval_count), ("test", eval_count)):
                accepted, candidate, shard = 0, 0, 0
                while accepted < wanted:
                    name = f"{split}_{shard:05d}.jsonl.gz"
                    written, raw_bytes = 0, 0
                    with original.open_new(output / name) as stream:
                        with gzip.GzipFile(filename="", mode="wb", fileobj=stream, mtime=0, compresslevel=5) as zipped:
                            while written < min(50000, wanted - accepted):
                                if candidate > wanted * 1000:
                                    raise core.Invalid("target generation exhausted unique-case budget")
                                current, candidate = candidate, candidate + 1
                                try:
                                    row = selected_record(catalog, cues, split, current, seed)
                                except core.Invalid as error:
                                    if str(error) not in {"no targeted clause fits", "no source-informed clause fits context"}:
                                        raise
                                    counts["overlength_rejected"] += 1
                                    continue
                                if source_render.semantic_split(row["items"]) != split:
                                    continue
                                if not index.accept(row):
                                    counts["duplicate_conflicting_or_cross_split_rejected"] += 1
                                    continue
                                raw = core.canonical(row)
                                if len(raw) > 32768:
                                    raise core.Invalid("target row budget exceeded")
                                zipped.write(raw)
                                written += 1
                                raw_bytes += len(raw)
                                counts[split] += 1
                                counts[split + ":" + row["evaluation_stratum"]] += 1
                                counts["axis:" + row.get("axis", "original_grammar")] += 1
                                counts["multi_clause"] += len(row["items"]) > 1
                                for item in row["items"]:
                                    for k in ("kind", "polarity", "subject", "time"):
                                        counts[k + ":" + item[k]] += 1
                    files[name] = {"sha256": original.file_hash(output / name), "bytes": (output / name).stat().st_size,
                                   "raw_bytes": raw_bytes, "rows": written, "split": split}
                    accepted, shard = accepted + written, shard + 1
                    check_code()
                    print(json.dumps({"target_split": split, "written": accepted, "wanted": wanted}), flush=True)
            uniqueness = index.counts()
        finally:
            index.close()
    if read(base / "manifest.json") != base_raw:
        raise core.Invalid("original manifest changed during curriculum generation")
    manifest = {"format": "source_curriculum_v1", "tier": "assistant_synthetic_unreviewed", "clinical_validation": False,
                "base_manifest_sha256": core.digest(base_raw), "catalog_sha256": core.digest(read(output / "catalog.json")),
                "profile_sha256": core.digest(read(output / "profile.json")), "seed": seed, "context": 128,
                "code": check_code(), "files": files, "counts": dict(counts), "combined_uniqueness": uniqueness,
                "evaluation_scope": "fresh controlled scenarios; shared language/components; previous test exposed",
                "plausibility_scope": "new targets only; original corpus and original-grammar controls unchanged"}
    write_files(output, {"manifest.json": core.canonical(manifest)})
    return manifest


def load(root, base, *, manifest_raw=None, base_raw=None):
    check_code()
    raw = read(root / "manifest.json") if manifest_raw is None else manifest_raw
    base_raw = read(base / "manifest.json") if base_raw is None else base_raw
    if not isinstance(raw, bytes) or len(raw) > 128 * 1024:
        raise core.Invalid("target manifest budget exceeded")
    m = json.loads(raw)
    _, catalog, cues = original.load(base, manifest_raw=base_raw)
    if (m.get("format") != "source_curriculum_v1" or m.get("tier") != "assistant_synthetic_unreviewed"
            or m.get("clinical_validation") is not False or m.get("code") != LOADED
            or m.get("base_manifest_sha256") != core.digest(base_raw) or m.get("context") != 128
            or type(m.get("seed")) is not int or not 0 <= m["seed"] < 2**31
            or not isinstance(m.get("files"), dict) or not 3 <= len(m["files"]) <= 128):
        raise core.Invalid("target provenance or source epoch differs")
    for name, expected in (("catalog.json", m["catalog_sha256"]), ("profile.json", m["profile_sha256"])):
        if read(root / name) != read(base / name) or core.digest(read(root / name)) != expected:
            raise core.Invalid("target catalog/profile differs from original authority")
    for name, e in m["files"].items():
        if (not original.SHARD.fullmatch(name) or not isinstance(e, dict)
                or set(e) != {"sha256", "bytes", "raw_bytes", "rows", "split"}
                or name.split("_")[0] != e["split"] or any(type(e[k]) is not int for k in ("bytes", "raw_bytes", "rows"))
                or not 1 <= e["rows"] <= 50000 or not 1 <= e["bytes"] <= 32 * 1024 * 1024
                or not 1 <= e["raw_bytes"] <= 256 * 1024 * 1024):
            raise core.Invalid("invalid targeted shard budget/path")
    for split, maximum in (("train", 1000000), ("dev", 4096), ("test", 4096)):
        count = sum(e["rows"] for e in m["files"].values() if e["split"] == split)
        if not 16 <= count <= maximum or m["counts"].get(split) != count:
            raise core.Invalid("target count differs")
    return m, catalog, cues


def rows(root, manifest, catalog, cues, split):
    for name, e in sorted(manifest["files"].items()):
        if e["split"] != split:
            continue
        if (root / name).stat().st_size != e["bytes"] or original.file_hash(root / name) != e["sha256"]:
            raise core.Invalid("target shard changed")
        count, size = 0, 0
        with gzip.open(root / name, "rb") as stream:
            while raw := stream.readline(32769):
                count, size = count + 1, size + len(raw)
                if len(raw) > 32768 or count > e["rows"] or size > e["raw_bytes"]:
                    raise core.Invalid("target decompression budget exceeded")
                row = json.loads(raw)
                checked_record(row)
                number = int(row["id"].rsplit("-", 1)[1])
                if not 0 <= number <= 1000000000 or row != selected_record(catalog, cues, split, number, manifest["seed"]):
                    raise core.Invalid("target labels or ancestry changed")
                if source_render.semantic_split(row["items"]) != split:
                    raise core.Invalid("target semantic partition differs")
                yield row
        if count != e["rows"] or size != e["raw_bytes"] or original.file_hash(root / name) != e["sha256"]:
            raise core.Invalid("target shard incomplete or changed")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("base", type=Path)
    p.add_argument("output", type=Path)
    p.add_argument("--count", type=int, default=100000)
    p.add_argument("--eval-count", type=int, default=2048)
    p.add_argument("--seed", type=int, default=59377)
    print(json.dumps(generate(**vars(p.parse_args()))))
