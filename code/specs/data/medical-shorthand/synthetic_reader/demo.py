"""Actual compact predictions through existing CPU ADJ and exact replay.

Selection is fixed before inference: the first held-out notes. Nothing replaces
a failed model output with a reference interpretation. This demonstrates the
extraction-to-workflow path, not a diagnosis or clinical approval.
"""
from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path

import core
from runtime import Native, read, write_files
from pointer.assets import Store, create_case, replay_case
from pointer.contract import scores
from pointer.experiment import extract
from pointer.model_assets import install_reader, load_reader
from .app import check_loaded_code, load_dataset
from .normalization import make_table, normalize
from model_knowledge.build import compile_groups


def demonstrate(dataset: Path, student: Path, output: Path, native: Native, count=4, cpu_aliases=False):
    code = check_loaded_code()
    if type(count) is not int or not 1 <= count <= 16:
        raise core.Invalid("demonstration count must be 1..16")
    records, identity = load_dataset(dataset)
    output.mkdir(parents=True, exist_ok=False, mode=0o700)
    store = Store(output / "cas")
    draft_path = Path(__file__).parent.parent / "model_knowledge/draft.jsonl"
    draft = read(draft_path)
    installed = []
    for group in compile_groups(draft).values():
        installed.append(store.install(group["spec"], {"model_draft": draft},
                                       {"kind": "assistant_draft_research_asset", "clinical_validation": False},
                                       group["tests"]))
    reader = install_reader(store, student, "synthetic_bootstrap")
    parameters, config, vocabulary, manifest, _ = load_reader(store, reader)
    if identity != manifest["training"]["dataset"]:
        raise core.Invalid("demonstration corpus differs from training's frozen evaluation corpus")
    catalog = read(dataset / "catalog.json")
    if core.digest(catalog) != identity["catalog_sha256"]:
        raise core.Invalid("alias catalog changed after dataset validation")
    table = make_table(json.loads(catalog)) if cpu_aliases else None
    alias_asset = store.put(core.canonical(table)) if table is not None else None
    selected = []
    for index, row in enumerate(records["test"][:count]):
        source = row["text"].encode()
        completion, withheld = extract(parameters, config, vocabulary, source, manifest["training"]["selected_threshold"])
        raw_asset = store.put(core.canonical(completion))
        normalization_asset = None
        if table is not None:
            completion, grounding = normalize(source, completion, table)
            normalization_asset = store.put(core.canonical(grounding))
        check_loaded_code()
        producer = {"kind": "actual_compact_reader", "reader_asset": reader,
                    "weights_sha256": manifest["weights_sha256"], "code": code,
                    "dataset": identity["manifest_sha256"], "record_id": row["id"],
                    "selection": "first fixed held-out notes; no success filtering", "training_eligible": False,
                    "withheld": withheld}
        producer.update({"raw_completion_asset": raw_asset, "alias_asset": alias_asset,
                         "normalization_asset": normalization_asset, "cpu_alias_grounding": cpu_aliases})
        case = output / f"case-{index:03d}"
        create_case(case, store, installed, source, core.canonical(completion), native, producer, allow_candidate=True)
        replay = replay_case(case, store, native)
        if table is not None:
            repeated, proof = normalize(source, json.loads(store.get(raw_asset)), json.loads(store.get(alias_asset)))
            if core.canonical(repeated) != read(case / "completion.json") or core.canonical(proof) != store.get(normalization_asset):
                raise core.Invalid("CPU alias normalization did not replay exactly")
        selected.append({"id": row["id"], "score": scores(source, row["items"], completion),
                         "case": case.name, "replay": replay,
                         "result_sha256": core.digest(read(case / "result.json"))})
    offline = Path(__file__).parent.parent / "offline.py"
    command = [sys.executable, str(offline), sys.executable, "-m", "pointer.cli", "replay",
               str(store.root), str(output / "case-000"), "--cli", str(native.paths["cli"]),
               "--verify", str(native.paths["verify"])]
    cold = subprocess.run(command, capture_output=True, check=True, timeout=60)
    replay = json.loads(cold.stdout)
    if replay["model_calls"] or replay["neural_runtime_loaded"]:
        raise core.Invalid("offline replay imported neural runtime")
    summary = {"reader": reader, "parameter_count": manifest["parameter_count"], "cases": selected,
               "clinical_validation": False, "medical_assets": installed, "reference_output_substitutions": 0,
               "cpu_alias_grounding": cpu_aliases, "alias_asset": alias_asset,
               "offline_replay": replay}
    check_loaded_code()
    write_files(output, {"summary.json": core.canonical(summary)})
    return summary


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("dataset", "student", "output", "cli", "verify"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--count", type=int, default=4)
    parser.add_argument("--cpu-aliases", action="store_true")
    args = vars(parser.parse_args())
    native = Native(args.pop("cli"), args.pop("verify"))
    print(json.dumps(demonstrate(**args, native=native)), flush=True)
