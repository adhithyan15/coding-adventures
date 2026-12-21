#!/usr/bin/env python3
"""Resumable local synthetic candidates, gated by the same ADJ path as the demo.

Rendering and extraction are separate calls: extraction sees only the resulting
note. Matching an intended spec is necessary but does not prove entailment;
training export therefore additionally requires a human review bound to the
exact candidate digest. A completed per-case directory is atomically renamed
into place. No narrative authored by the assistant is in the training path.
"""

from __future__ import annotations

import argparse
import json
import os
import tempfile
from contextlib import contextmanager
from pathlib import Path, PurePosixPath

import core
import runtime


@contextmanager
def exclusive_run(root: Path):
    # POSIX advisory locking releases after an interrupted process. It prevents
    # two writers from charging a model for the same case; it is not a sandbox.
    import fcntl
    descriptor = os.open(root / "run.lock", os.O_WRONLY | os.O_CREAT | os.O_APPEND | os.O_NOFOLLOW, 0o600)
    with os.fdopen(descriptor, "ab") as stream:
        try:
            fcntl.flock(stream, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise core.Invalid("another writer holds this run") from error
        try:
            yield
        finally:
            fcntl.flock(stream, fcntl.LOCK_UN)


def record_files(root: Path) -> dict:
    return {str(path.relative_to(root)): core.digest(runtime.read(path))
            for path in sorted(root.rglob("*")) if path.is_file() and path.name != "record.json"}


def check_record(root: Path, native: runtime.Native) -> dict:
    record = json.loads(runtime.read(root / "record.json"))
    if record["files"] != record_files(root):
        raise core.Invalid("candidate files differ from record")
    for name in record["files"]:
        rel = PurePosixPath(name)
        if rel.is_absolute() or ".." in rel.parts or "\\" in name:
            raise core.Invalid("unsafe candidate path")
    if (root / "bundle/manifest.json").exists():
        runtime.inspect(root / "bundle", native)
    elif record["status"] != "rejected":
        raise core.Invalid("successful candidate has no complete bundle")
    return record


def generate_case(root: Path, spec: dict, model, native: runtime.Native) -> dict:
    """The model is an explicitly injected producer; tests supply a labelled fake."""
    files = {"spec.json": core.canonical(spec)}
    status, detail = "rejected", {}
    try:
        source, renderer = model.render(spec)
        files.update({"source.bin": source, "renderer.json": core.canonical(renderer)})
        completion, extractor = model.extract(source)
        files.update({"completion.json": completion, "extractor.json": core.canonical(extractor)})
        validated = core.validate(source, json.loads(completion))
        detail = core.compare_spec(validated, spec)
        producer = dict(extractor, renderer=renderer, specification_sha256=core.digest(core.canonical(spec)))
        bundle = runtime.create(root / "bundle", source, completion, producer, native)
        detail["manifest_sha256"] = bundle["manifest_sha256"]
        if detail["matches"]:
            status = "candidate_needs_human_review"
    except (core.Invalid, ValueError) as error:
        detail = {"error": str(error)}
    runtime.write_files(root, files)
    record = {"version": core.VERSION, "id": spec["id"], "family": spec["family"], "split": spec["split"],
              "status": status, "detail": detail, "files": record_files(root)}
    runtime.write_files(root, {"record.json": core.canonical(record)})
    return record


def run(root: Path, seed: int, count: int, model, native: runtime.Native, resume: bool = False) -> dict:
    native.check_software()
    if type(count) is not int or not 1 <= count <= 10_000_000:
        raise core.Invalid("count must be in 1..10000000")
    config = {"version": core.VERSION, "seed": seed, "count": count, "producer": model.metadata,
              "software": native.software, "binaries": native.identity}
    config_bytes = core.canonical(config)
    if root.exists():
        if not resume or runtime.read(root / "run.json") != config_bytes:
            raise core.Invalid("existing run/configuration mismatch; explicit matching resume required")
    else:
        root.mkdir(parents=True, mode=0o700)
        runtime.write_files(root, {"run.json": config_bytes})
    counts = {"candidate_needs_human_review": 0, "rejected": 0, "resumed": 0}
    with exclusive_run(root):
        for index in range(count):
            spec = core.make_spec(seed, index)
            shard = root / "cases" / f"{index // 1000:06d}"
            shard.mkdir(parents=True, exist_ok=True, mode=0o700)
            case = shard / spec["id"]
            if case.exists():
                record = check_record(case, native)
                if runtime.read(case / "spec.json") != core.canonical(spec):
                    raise core.Invalid("resumed case specification differs")
                counts["resumed"] += 1
            else:
                with tempfile.TemporaryDirectory(prefix="pending-", dir=shard) as scratch:
                    pending = Path(scratch) / "case"
                    pending.mkdir(mode=0o700)
                    record = generate_case(pending, spec, model, native)
                    pending.rename(case)
            counts[record["status"]] += 1
    return dict(counts, run=str(root), training_examples_exported=0)


def export(root: Path, reviews: list, out: Path, native: runtime.Native, shard_size: int = 1000) -> dict:
    if not 1 <= shard_size <= 10000:
        raise core.Invalid("shard size must be in 1..10000")
    config = json.loads(runtime.read(root / "run.json"))
    if config["software"] != runtime.software_identity() or config["binaries"] != native.identity:
        raise core.Invalid("run implementation differs")
    if config["producer"].get("kind") != "local_open_weights":
        raise core.Invalid("only pinned local open-weights outputs can enter this training tier")
    from model import teachers
    approved_models = {(t.renderer_id, t.sha256, t.licence) for t in teachers().values()}
    declared_model = tuple(config["producer"].get(k) for k in ("model", "weights_sha256", "licence"))
    if declared_model not in approved_models:
        raise core.Invalid("run producer is not in the pinned permissive teacher registry")
    approvals = {}
    for review in reviews:
        if (not isinstance(review, dict) or review.get("approved") is not True
                or review.get("review_kind") != "human" or not isinstance(review.get("reviewer"), str)
                or not review["reviewer"].strip() or not isinstance(review.get("candidate_sha256"), str)):
            raise core.Invalid("export requires explicit human review of each candidate digest")
        key = review["candidate_sha256"]
        if key in approvals:
            raise core.Invalid("duplicate review digest")
        approvals[key] = review
    rows, consumed = [], set()
    # Validate all reviews before creating output so stale/wrong approvals never
    # leave a partially published training tier. The pilot is deliberately small.
    for path in sorted((root / "cases").glob("*/*/record.json")):
        key = core.digest(runtime.read(path))
        if key not in approvals:
            continue
        case = path.parent
        record = check_record(case, native)
        spec = json.loads(runtime.read(case / "spec.json"))
        prefix = f's{config["seed"]}-'
        identifier = spec.get("id", "")
        if not isinstance(identifier, str) or not identifier.startswith(prefix) or not identifier[len(prefix):].isdigit():
            raise core.Invalid("invalid candidate identity")
        index = int(identifier[len(prefix):])
        if not 0 <= index < config["count"]:
            raise core.Invalid("candidate index is outside the pinned run")
        expected = core.make_spec(config["seed"], index)
        if spec != expected or any(record[k] != expected[k] for k in ("id", "family", "split")) or case.name != expected["id"]:
            raise core.Invalid("candidate metadata differs from pinned scenario/split")
        if record["status"] != "candidate_needs_human_review" or expected["split"] != "train":
            raise core.Invalid("review points to a rejected or held-out case")
        _, bundle = runtime.inspect(case / "bundle", native)
        producer = json.loads(bundle["producer.json"])
        if producer.get("kind") != "local_open_weights" or producer.get("weights_sha256") != config["producer"].get("weights_sha256"):
            raise core.Invalid("candidate producer is not the pinned local model")
        validated = core.validate(bundle["source.bin"], json.loads(bundle["completion.json"]))
        if not core.compare_spec(validated, spec)["matches"]:
            raise core.Invalid("candidate no longer matches specification")
        rows.append({"id": record["id"], "family": record["family"], "split": "train",
                     "input": bundle["source.bin"].decode(), "target": json.loads(bundle["completion.json"]),
                     "adj_program": bundle["program.adj"].decode(),
                     "provenance": {"candidate_sha256": key, "review": approvals[key], "producer": producer}})
        consumed.add(key)
    if consumed != set(approvals):
        raise core.Invalid("review does not match a current training candidate")
    out.mkdir(parents=True, exist_ok=False, mode=0o700)
    shards = {}
    for i in range(0, len(rows), shard_size):
        name = f"train-{i // shard_size:06d}.jsonl"
        data = b"".join(core.canonical(row) for row in rows[i:i + shard_size])
        runtime.write_files(out, {name: data})
        shards[name] = core.digest(data)
    manifest = {"version": core.VERSION, "examples": len(rows), "shards": shards,
                "run_sha256": core.digest(runtime.read(root / "run.json")), "reviews_sha256": core.digest(core.canonical(reviews))}
    runtime.write_files(out, {"manifest.json": core.canonical(manifest)})
    return manifest


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    cli, verify = runtime.default_binaries()
    ap.add_argument("--cli", type=Path, default=cli)
    ap.add_argument("--verify", type=Path, default=verify)
    sub = ap.add_subparsers(dest="command", required=True)
    specifications = sub.add_parser("specs")
    specifications.add_argument("--seed", type=int, default=117)
    specifications.add_argument("--count", type=int, default=3)
    generation = sub.add_parser("run")
    generation.add_argument("--seed", type=int, default=117)
    generation.add_argument("--count", type=int, default=3)
    generation.add_argument("--weights", type=Path, required=True)
    generation.add_argument("--teacher", choices=("A", "B"), default="B")
    generation.add_argument("--threads", type=int, default=2)
    generation.add_argument("--gpu-layers", type=int, default=0)
    generation.add_argument("--out", type=Path, required=True)
    generation.add_argument("--resume", action="store_true")
    exporting = sub.add_parser("export")
    exporting.add_argument("run", type=Path)
    exporting.add_argument("--reviews", type=Path, required=True)
    exporting.add_argument("--out", type=Path, required=True)
    exporting.add_argument("--shard-size", type=int, default=1000)
    args = ap.parse_args(argv)
    try:
        if args.command == "specs":
            if not 1 <= args.count <= 10_000_000:
                raise core.Invalid("count outside 1..10000000")
            for index in range(args.count):
                print(core.canonical(core.make_spec(args.seed, index)).decode(), end="")
            return 0
        native = runtime.Native(args.cli, args.verify)
        if args.command == "export":
            result = export(args.run, json.loads(runtime.read(args.reviews)), args.out, native, args.shard_size)
        else:
            from model import LocalModel
            model = LocalModel(args.weights, args.teacher, args.threads, args.gpu_layers)
            result = run(args.out, args.seed, args.count, model, native, args.resume)
        print(json.dumps(result, sort_keys=True))
        return 0
    except (core.Invalid, OSError, ValueError, KeyError) as error:
        ap.exit(1, f"medical-adj-synth: {error}\n")


if __name__ == "__main__":
    raise SystemExit(main())
