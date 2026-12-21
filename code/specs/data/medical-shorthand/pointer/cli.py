"""Local reader → checked ADJ → one or more installed assets → CPU replay.

Replay imports neither NumPy nor a neural runtime. Model inference is assembled
only inside the extraction command. No command downloads missing knowledge.
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import core
from runtime import Native, read
from .assets import Store, create_case, replay_case, revise_case, run_tests

LOADED_CLI_SHA256 = core.digest(read(Path(__file__)))


def main(argv=None):
    if core.digest(read(Path(__file__))) != LOADED_CLI_SHA256:
        raise core.Invalid("loaded application changed")
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    install = commands.add_parser("install")
    install.add_argument("cas", type=Path)
    install.add_argument("spec", type=Path)
    install.add_argument("source", type=Path)
    install.add_argument("--source-id", default="guideline")
    install.add_argument("--tests", type=Path)
    reader = commands.add_parser("install-reader")
    reader.add_argument("cas", type=Path)
    reader.add_argument("model", type=Path)
    reader.add_argument("--specialty", default="medical_shorthand")
    for command in ("case", "replay", "revise", "check"):
        child = commands.add_parser(command)
        child.add_argument("cas", type=Path)
        child.add_argument("root", type=Path)
        child.add_argument("--cli", type=Path, required=True)
        child.add_argument("--verify", type=Path, required=True)
        if command == "case":
            child.add_argument("--note", type=Path, required=True)
            child.add_argument("--asset", action="append", required=True)
            child.add_argument("--allow-candidate", action="store_true")
            group = child.add_mutually_exclusive_group(required=True)
            group.add_argument("--student", type=Path)
            group.add_argument("--reader-asset")
            group.add_argument("--completion", type=Path)
            child.add_argument("--threshold", type=float)
        elif command == "revise":
            child.add_argument("--original", type=Path, required=True)
            child.add_argument("--reason", required=True)
            child.add_argument("--completion", type=Path)
            child.add_argument("--asset", action="append")
        elif command == "check":
            child.add_argument("--asset", required=True)
    args = parser.parse_args(argv)
    store = Store(args.cas)
    if args.command == "install-reader":
        from .model_assets import install_reader
        result = {"reader_asset": install_reader(store, args.model, args.specialty), "status": "research_checkpoint"}
    elif args.command == "install":
        identity = store.install(json.loads(read(args.spec)), {args.source_id: read(args.source)},
                                 {"kind": "local_supplied_specification"},
                                 json.loads(read(args.tests)) if args.tests else [])
        result = {"asset": identity, "status": "candidate"}
    else:
        native = Native(args.cli, args.verify)
        if args.command == "replay":
            result = replay_case(args.root, store, native)
            result["neural_runtime_loaded"] = any(name in sys.modules for name in ("numpy", "jax", "llama_cpp"))
        elif args.command == "revise":
            result = revise_case(args.original, args.root, store, native, reason=args.reason,
                                 completion=read(args.completion) if args.completion else None, assets=args.asset)
        elif args.command == "check":
            result = run_tests(store, args.asset, args.root, native)
        else:
            source = read(args.note)
            withheld = []
            if args.student or args.reader_asset:
                from .experiment import check_loaded_code, extract, load_student
                reader_binding = check_loaded_code()
                if args.reader_asset:
                    from .model_assets import load_reader
                    parameters, config, vocabulary, manifest, reader_package = load_reader(store, args.reader_asset)
                    manifest_sha = reader_package["manifest"]
                else:
                    parameters, config, vocabulary, manifest = load_student(args.student)
                    manifest_sha = core.digest(read(args.student / "manifest.json"))
                threshold = args.threshold if args.threshold is not None else manifest["training"].get("selected_threshold", 0)
                completion, withheld = extract(parameters, config, vocabulary, source, threshold)
                completion = core.canonical(completion)
                if check_loaded_code() != reader_binding:
                    raise core.Invalid("reader implementation changed during inference")
                producer = {"kind": "local_byte_pointer_student", "weights_sha256": manifest["weights_sha256"],
                            "manifest_sha256": manifest_sha, "reader_asset": args.reader_asset,
                            "threshold": threshold, "withheld": withheld, "inference_software": reader_binding,
                            "application_sha256": LOADED_CLI_SHA256}
            else:
                completion = read(args.completion)
                producer = {"kind": "explicit_supplied_interpretation"}
            if core.digest(read(Path(__file__))) != LOADED_CLI_SHA256:
                raise core.Invalid("application changed during inference")
            result = create_case(args.root, store, args.asset, source, completion, native, producer,
                                 allow_candidate=args.allow_candidate)
    return result


if __name__ == "__main__":
    from .limits import disable_core_dumps
    disable_core_dumps()
    print(json.dumps(main(), sort_keys=True, indent=2))
