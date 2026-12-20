"""Exercise installed reader/rule assets, explicit correction and offline replay.

The first saved held-out composition is used even when the reader is wrong.
The correction comes from its synthetic specification, not a clinician. This
demonstrates error attribution/replay, not clinical accuracy or a diagnosis.
"""
from __future__ import annotations

import argparse
import json
import subprocess
import sys
from pathlib import Path

import core
from runtime import Native, read, write_files
from .assets import Store, create_case, replay_case, revise_case, run_tests
from .contract import ATTRIBUTES, scores
from .experiment import extract, check_loaded_code
from .model_assets import install_reader, load_reader


def expected_completion(source: bytes, items: list[dict]) -> dict:
    result = []
    for item in items:
        start, end = item["start"], item["end"]
        quote = source[start:end]
        occurrence = sum(source[i:i + len(quote)] == quote for i in range(start))
        result.append({**{k: item[k] for k in ATTRIBUTES}, "quote": quote.decode(), "occurrence": occurrence})
    obj = {"items": result, "discards": []}
    core.validate(source, obj)
    return obj


def showcase(root: Path, original_cas: Path, original_asset: str, model_root: Path, native: Native):
    root.mkdir(parents=True, exist_ok=False, mode=0o700)
    original = Store(original_cas)
    # Read the immutable draft as data; the original producer/compiler pins
    # remain intact. Recompile its UNCHANGED logic with the current software.
    package = json.loads(original.get(original_asset))
    sources = {name: original.get(digest) for name, digest in package["sources"].items()}
    tests = json.loads(original.get(package["tests"]))
    store = Store(root / "cas")
    asset = store.install(package["spec"], sources,
                          {"kind": "recorded_local_model_draft_recompiled", "original_package": original_asset,
                           "original_producer": package["producer"]}, tests)
    current, _ = store.load(asset)
    if store.get(current["compiled_adj"]) != original.get(package["compiled_adj"]):
        raise core.Invalid("recompilation changed recorded rule logic")
    validation = run_tests(store, asset, root / "rule-tests", native)
    if not validation["passed"]:
        raise core.Invalid("recorded rulebook no longer passes its structural tests")
    reader = install_reader(store, model_root, "medical_prototype")
    parameters, config, vocabulary, manifest, reader_package = load_reader(store, reader)
    saved_examples = json.loads(read(model_root / "test-predictions.json"))
    row = saved_examples[0]["record"]
    source = row["text"].encode()
    threshold = manifest["training"].get("selected_threshold", manifest["training"]["test"]["threshold"])
    predicted, withheld = extract(parameters, config, vocabulary, source, threshold)
    score = scores(source, row["items"], predicted)
    producer = {"kind": "local_byte_pointer_student", "reader_asset": reader,
                "weights_sha256": manifest["weights_sha256"], "inference_software": check_loaded_code(),
                "threshold": threshold, "withheld": withheld,
                "source_origin": "first saved synthetic held-out composition", "training_eligible": False}
    create_case(root / "reader-case", store, [asset], source, core.canonical(predicted), native, producer, allow_candidate=True)
    correction = expected_completion(source, row["items"])
    revise_case(root / "reader-case", root / "corrected-case", store, native,
                reason="Synthetic specification correction; not clinician adjudication", completion=core.canonical(correction))
    if read(root / "reader-case/result.json") == read(root / "corrected-case/result.json"):
        raise core.Invalid("correction control did not change interpreted results")
    revised_spec = {**current["spec"], "revision": "v2_same_logic_control"}
    updated = store.install(revised_spec, sources, {"kind": "same_logic_version_update_control"}, tests)
    revise_case(root / "corrected-case", root / "updated-rulebook-case", store, native,
                reason="Same-logic asset update control; no new model call", assets=[updated])
    if read(root / "corrected-case/result.json") != read(root / "updated-rulebook-case/result.json"):
        raise core.Invalid("same-logic version update changed the result")
    replays = [replay_case(root / name, store, native) for name in ("reader-case", "corrected-case", "updated-rulebook-case")]
    # A physically minimal replay CAS has NO reader package or numeric weights.
    replay_store = Store(root / "replay-only-cas")
    for identity in (asset, updated):
        pkg, _ = store.load(identity)
        for digest in [identity, pkg["compiled_adj"], pkg["tests"], *pkg["sources"].values()]:
            replay_store.put(store.get(digest))
    for snapshot in (source, core.POLICY):
        replay_store.put(snapshot)
    for absent in (reader, reader_package["weights"]):
        if (replay_store.objects / absent).exists():
            raise core.Invalid("reader unexpectedly present in replay-only CAS")
    # Socket denial propagates through the supervisor and native CPU binaries.
    offline = Path(__file__).resolve().parent.parent / "offline.py"
    command = [sys.executable, str(offline), sys.executable, "-m", "pointer.cli", "replay",
               str(replay_store.root), str(root / "corrected-case"), "--cli", str(native.paths["cli"]),
               "--verify", str(native.paths["verify"])]
    completed = subprocess.run(command, capture_output=True, check=True, timeout=60)
    offline_replay = json.loads(completed.stdout)
    if offline_replay["neural_runtime_loaded"] or offline_replay["model_calls"]:
        raise core.Invalid("replay loaded a neural runtime")
    result = {"rulebook": asset, "reader": reader, "reader_parameter_count": manifest["parameter_count"],
              "reader_score_on_selected_case": score, "selection": "first held-out composition; not success-selected",
              "rulebook_tests": validation, "replays": replays, "offline_replay": offline_replay,
              "reader_absent_from_replay_cas": True, "same_logic_update_model_calls": 0,
              "clinical_validation": "not_established", "correction": "synthetic specification; not a clinical review"}
    write_files(root, {"summary.json": core.canonical(result), "original-package.json": core.canonical(package)})
    return result


if __name__ == "__main__":
    from .limits import disable_core_dumps
    disable_core_dumps()
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("root", "original_cas", "original_asset", "student", "cli", "verify"):
        parser.add_argument(name, type=str if name == "original_asset" else Path)
    args = parser.parse_args()
    print(json.dumps(showcase(args.root, args.original_cas, args.original_asset, args.student,
                              Native(args.cli, args.verify)), indent=2))
