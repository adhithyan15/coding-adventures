"""Filesystem and argument adapter for the NN59 pure lifecycle."""

from __future__ import annotations

import argparse
import os
import re
import tempfile
from pathlib import Path

from .lifecycle import (
    MAX_BUNDLE,
    MAX_CHECKPOINT,
    MAX_INPUT,
    ContractError,
    RunInputs,
    TrainingRun,
    infer,
)

REPO_ROOT = Path(__file__).resolve().parents[6]
DATASET_PATH = REPO_ROOT / "code/datasets/scalar-threshold-v1/rows.jsonl"
CONFIG_PATH = REPO_ROOT / "code/programs/python/scalar-affine-vm-experiment/run-config.json"
GRAPH_PATH = REPO_ROOT / "code/programs/python/scalar-affine-vm-experiment/graph.json"


def _read_bounded(path: Path, limit: int) -> bytes:
    size = path.stat().st_size
    if size > limit:
        raise ContractError(f"input exceeds {limit} byte limit")
    with path.open("rb") as stream:
        data = stream.read(limit + 1)
    if len(data) > limit or len(data) != size:
        raise ContractError("input changed or exceeded its size bound while reading")
    return data


def _write_exclusive(path: Path, data: bytes) -> None:
    if path.name not in {
        "dataset.jsonl", "run-config.json", "graph.json", "resume-checkpoint.json",
        "instruction-trace.json", "vm-state.json", "inventory.json", "inference-input.json",
        "inference-output.json", "run_receipt.json",
    }:
        raise ContractError("output name is outside the NN59 allowlist")
    with path.open("xb") as stream:
        stream.write(data)
        stream.flush()
        os.fsync(stream.fileno())


def _write_atomic_create(path: Path, data: bytes) -> None:
    fd, temporary_name = tempfile.mkstemp(prefix=".nn59-publish-", dir=path.parent)
    temporary = Path(temporary_name)
    try:
        with os.fdopen(fd, "wb") as stream:
            stream.write(data)
            stream.flush()
            os.fsync(stream.fileno())
        os.link(temporary, path)
        temporary.unlink()
    except BaseException:
        try:
            temporary.unlink()
        except FileNotFoundError:
            pass
        raise


def _write_run(run_root: Path, run_id: str, files: dict[str, bytes]) -> Path:
    if re.fullmatch(r"[a-z0-9][a-z0-9-]{0,31}", run_id) is None:
        raise ContractError("invalid run ID")
    run_root.mkdir(parents=True, exist_ok=True)
    destination = run_root / run_id
    destination.mkdir(exist_ok=False)
    receipt = files.get("run_receipt.json")
    payloads = {name: data for name, data in files.items() if name != "run_receipt.json"}
    for name, data in payloads.items():
        _write_exclusive(destination / name, data)
    for name, data in payloads.items():
        if _read_bounded(destination / name, max(len(data), 1)) != data:
            raise ContractError(f"output readback mismatch for {name}")
    if receipt is not None:
        _write_atomic_create(destination / "run_receipt.json", receipt)
    return destination


def _train(args: argparse.Namespace) -> None:
    dataset = _read_bounded(DATASET_PATH, MAX_INPUT)
    config = _read_bounded(CONFIG_PATH, MAX_INPUT)
    graph = _read_bounded(GRAPH_PATH, MAX_INPUT)
    context = args.context_json.encode("utf-8")
    checkpoint = None
    if args.mode == "resume":
        if re.fullmatch(r"[a-z0-9][a-z0-9-]{0,31}", args.source_run_id) is None:
            raise ContractError("invalid source run ID")
        checkpoint_path = args.run_root / args.source_run_id / "resume-checkpoint.json"
        checkpoint = _read_bounded(checkpoint_path, MAX_CHECKPOINT)
    run = TrainingRun(
        inputs=RunInputs(
            dataset_raw=dataset,
            config_raw=config,
            graph_raw=graph,
            context_raw=context,
        ),
        checkpoint_raw=checkpoint,
    )
    if args.mode == "train":
        stop_at = args.checkpoint_at if args.checkpoint_at is not None else 400
    else:
        stop_at = 400
    files = run.run(stop_at=stop_at)
    destination = _write_run(args.run_root, run.context["run_id"], files)
    print(f"NN59 {args.mode} output: {destination}")


def _infer(args: argparse.Namespace) -> None:
    bundle_root: Path = args.bundle_root
    bundle = {
        name: _read_bounded(bundle_root / name, MAX_INPUT)
        for name in ("graph.json", "vm-state.json", "inventory.json")
    }
    if sum(map(len, bundle.values())) > MAX_BUNDLE:
        raise ContractError("bundle exceeds aggregate byte limit")
    input_raw = _read_bounded(args.input_file, MAX_INPUT)
    output = infer(bundle, input_raw, args.expected_inventory_sha256)
    args.output_root.mkdir(parents=True, exist_ok=False)
    _write_atomic_create(args.output_root / "inference-output.json", output)
    print(f"NN59 infer output: {args.output_root / 'inference-output.json'}")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="scalar-affine-vm-experiment")
    subparsers = parser.add_subparsers(dest="mode", required=True)
    train = subparsers.add_parser("train")
    train.add_argument("--run-root", type=Path, required=True)
    train.add_argument("--context-json", required=True)
    train.add_argument("--checkpoint-at", type=int)
    resume = subparsers.add_parser("resume")
    resume.add_argument("--run-root", type=Path, required=True)
    resume.add_argument("--source-run-id", required=True)
    resume.add_argument("--context-json", required=True)
    inference = subparsers.add_parser("infer")
    inference.add_argument("--bundle-root", type=Path, required=True)
    inference.add_argument("--input-file", type=Path, required=True)
    inference.add_argument("--output-root", type=Path, required=True)
    inference.add_argument("--expected-inventory-sha256", required=True)
    args = parser.parse_args(argv)
    try:
        if args.mode in {"train", "resume"}:
            if args.mode == "train" and args.checkpoint_at is not None and not 1 <= args.checkpoint_at < 400:
                raise ContractError("checkpoint cursor must be in [1, 399]")
            _train(args)
        else:
            if re.fullmatch(r"[0-9a-f]{64}", args.expected_inventory_sha256) is None:
                raise ContractError("invalid expected inventory digest")
            _infer(args)
    except (ContractError, OSError, ValueError) as exc:
        parser.exit(1, f"NN59 error: {exc}\n")
    return 0
