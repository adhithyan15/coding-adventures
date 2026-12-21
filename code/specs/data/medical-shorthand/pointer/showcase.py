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
from .assets import Store, create_case, replay_case, revise_case, run_tests, test_input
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


def showcase(root: Path, original_cas: Path, original_asset: str, model_root: Path, native: Native,
             scope_interface: dict, scope_tests: list):
    root.mkdir(parents=True, exist_ok=False, mode=0o700)
    original = Store(original_cas)
    # Read the immutable draft as data; the original producer/compiler pins
    # remain intact. Recompile its UNCHANGED logic with the current software.
    package = json.loads(original.get(original_asset))
    sources = {name: original.get(digest) for name, digest in package["sources"].items()}
    tests = scope_tests
    store = Store(root / "cas")
    asset = store.install(package["spec"], sources,
                          {"kind": "recorded_local_model_draft_recompiled", "original_package": original_asset,
                           "original_producer": package["producer"]}, tests)
    current, _ = store.load(asset)
    if store.get(current["compiled_adj"]) != original.get(package["compiled_adj"]):
        raise core.Invalid("recompilation changed recorded rule logic")
    baseline_validation = run_tests(store, asset, root / "unscoped-rule-tests", native)
    if baseline_validation["passed"]:
        raise core.Invalid("recorded scope defect did not reproduce under the expanded controls")
    for name in ("name", "inputs", "signatures", "vocabulary"):
        if scope_interface[name] != package["spec"][name]:
            raise core.Invalid("scope correction interface differs from original rulebook")
    scoped_spec = {**package["spec"], "revision": "v2_patient_scope",
                   "input_constraints": scope_interface["input_constraints"]}
    corrected_asset = store.install(scoped_spec, sources,
                                   {"kind": "structural_input_scope_correction", "original_package": original_asset,
                                    "unchanged_rules_sha256": core.digest(core.canonical(package["spec"]["rules"]))}, tests)
    validation = run_tests(store, corrected_asset, root / "scoped-rule-tests", native)
    if not validation["passed"]:
        raise core.Invalid("scoped rulebook failed its independent structural controls")
    counterexample = next(test for test in tests if test["name"] == "both_other_experiencer")
    control_source, control_completion = test_input(counterexample["findings"])
    create_case(root / "rule-scope-error", store, [asset], control_source, control_completion, native,
                {"kind": "known_scope_error_structural_control", "training_eligible": False}, allow_candidate=True)
    revise_case(root / "rule-scope-error", root / "rule-scope-corrected", store, native,
                reason="Patient-scope input contract correction; recorded facts unchanged", assets=[corrected_asset])
    if read(root / "rule-scope-error/result.json") == read(root / "rule-scope-corrected/result.json"):
        raise core.Invalid("scope correction did not change the counterexample result")
    asset = corrected_asset
    current, _ = store.load(asset)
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
    revised_spec = {**current["spec"], "revision": "v3_same_logic_control"}
    updated = store.install(revised_spec, sources, {"kind": "same_logic_version_update_control"}, tests)
    revise_case(root / "corrected-case", root / "updated-rulebook-case", store, native,
                reason="Same-logic asset update control; no new model call", assets=[updated])
    if read(root / "corrected-case/result.json") != read(root / "updated-rulebook-case/result.json"):
        raise core.Invalid("same-logic version update changed the result")
    replays = [replay_case(root / name, store, native) for name in
               ("rule-scope-error", "rule-scope-corrected", "reader-case", "corrected-case", "updated-rulebook-case")]
    # A physically minimal replay CAS has NO reader package or numeric weights.
    replay_store = Store(root / "replay-only-cas")
    all_assets = {identity for replay in replays for identity in replay["assets"]}
    for identity in all_assets:
        pkg, _ = store.load(identity)
        for digest in [identity, pkg["compiled_adj"], pkg["tests"], *pkg["sources"].values()]:
            replay_store.put(store.get(digest))
    for snapshot in (source, control_source, core.POLICY):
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
              "unscoped_rulebook_tests": baseline_validation, "rulebook_tests": validation,
              "scope_correction_model_calls": 0, "replays": replays, "offline_replay": offline_replay,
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
    parser.add_argument("--scope-interface", type=Path, required=True)
    parser.add_argument("--scope-tests", type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(showcase(args.root, args.original_cas, args.original_asset, args.student,
                              Native(args.cli, args.verify), json.loads(read(args.scope_interface)),
                              json.loads(read(args.scope_tests))), indent=2))
