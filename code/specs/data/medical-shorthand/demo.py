#!/usr/bin/env python3
"""Run a local shorthand interpretation once; replay its ADJ reasoning forever.

`extract` loads a pinned local teacher. `fixture` proves infrastructure using an
explicitly labelled test double. `replay` has no model dependency or callback.
All output locations are explicit; existing bundles are never overwritten.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path

import core
import runtime


def parser() -> argparse.ArgumentParser:
    ap = argparse.ArgumentParser(description=__doc__)
    cli, verify = runtime.default_binaries()
    ap.add_argument("--cli", type=Path, default=cli)
    ap.add_argument("--verify", type=Path, default=verify)
    sub = ap.add_subparsers(dest="command", required=True)
    live = sub.add_parser("extract")
    live.add_argument("--input", type=Path, required=True)
    live.add_argument("--weights", type=Path, required=True)
    live.add_argument("--teacher", choices=("A", "B"), default="B")
    live.add_argument("--threads", type=int, default=2)
    live.add_argument("--gpu-layers", type=int, default=0, help="local model only; -1 allows Metal/CUDA offload; ADJ reasoning stays on CPU")
    live.add_argument("--out", type=Path, required=True)
    fixture = sub.add_parser("fixture")
    fixture.add_argument("--out", type=Path, required=True)
    replay = sub.add_parser("replay")
    replay.add_argument("bundle", type=Path)
    return ap


def main(argv: list[str] | None = None) -> int:
    ap = parser()
    args = ap.parse_args(argv)
    try:
        native = runtime.Native(args.cli, args.verify)
        if args.command == "replay":
            result = runtime.replay(args.bundle, native)
        elif args.command == "fixture":
            # The fixture is never a training source. The explicit producer tag
            # follows it through the bundle and the pipeline export gate.
            here = Path(__file__).resolve().parent / "fixtures"
            result = runtime.create(args.out, runtime.read(here / "note.txt"), runtime.read(here / "interpretation.json"),
                                    {"kind": "test_fixture", "training_eligible": False}, native)
        else:
            if args.out.exists():
                raise core.Invalid("output bundle already exists")
            from model import LocalModel
            source = runtime.read(args.input)
            model = LocalModel(args.weights, args.teacher, args.threads, args.gpu_layers)
            completion, producer = model.extract(source)
            # Preserve the actual model attempt even when validation refuses to
            # create a successful bundle. This is not a completion marker.
            runtime.write_files(args.out.parent, {args.out.name + ".attempt.json": core.canonical({
                "source": source.decode(), "completion": completion.decode(), "producer": producer})})
            result = runtime.create(args.out, source, completion, producer, native)
        print(json.dumps(result, sort_keys=True))
        return 0
    except (core.Invalid, OSError, ValueError, KeyError) as error:
        ap.exit(1, f"medical-adj: {error}\n")


if __name__ == "__main__":
    raise SystemExit(main())
