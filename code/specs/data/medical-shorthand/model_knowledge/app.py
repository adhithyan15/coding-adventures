"""Host wiring for model-knowledge assets, real CPU controls and local reading.

The saved author draft is the knowledge artifact. Generation of that draft is
not replayed. Decisions are: source interpretation + immutable assets + pinned
CPU binaries. Every new record remains a research candidate requiring review.
"""
from __future__ import annotations

import argparse
import csv
import html
import io
import json
import subprocess
import sys
from pathlib import Path

import core
from runtime import Native, read, write_files
from pointer import assets
from . import build

HERE = Path(__file__).parent


def code_identity():
    return {name: core.digest(read(HERE / name)) for name in ("app.py", "build.py", "draft.jsonl", "AUTHOR.json", "reader.prompt.md")}


LOADED_CODE = code_identity()


def guard():
    if code_identity() != LOADED_CODE:
        raise core.Invalid("model-knowledge application changed after loading")


def write_review(root, raw, groups, identities, validations):
    """Render a finite review packet; free-form model text is HTML escaped."""
    cards = build.cards(raw)
    rows, documents = [], {}
    for card, _ in cards:
        group = card["group"]
        traces = f"../checks/{group}/{card['id']}_positive"
        negative = f"../checks/{group}/{card['id']}_p2_denied"
        text = [f"# {card['id']}: {html.escape(card['title'])}", "", "**MODEL DRAFT — clinical review pending.**", "",
                html.escape(card["claim"]), "", "## Inputs and interpretation", "",
                f"Adult patient context; proposed `{card['drug']}` with affirmed/certain/planned status, or a hypothetical medication-safety question.", "",
                "Risk inputs (patient, affirmed, certain):", ""]
        text += [f"- `{r['predicate']}/{r['value']}` at `{', '.join(r['times'])}` time." for r in card["risks"]]
        text += ["", "A question generates a hypothetical flag; it does not assert administration. Missing/denied/uncertain/family findings are not active risk facts. No listed flag is not a finding of safety.",
                 "", "## What to review", "", html.escape(card["review_focus"]), "", "## Exceptions and limits", "", html.escape(card["exceptions"]),
                 "", "Adult status is explicit. Current concomitant medicines are represented; two future starts are outside this draft's interaction coverage. This interface performs no numerical dosing.",
                 "", "## Provenance and executed evidence", "", "Authored from pretrained model knowledge. Exact training documents are unavailable. The CPU trace cites this saved card as **inferred**, not an authoritative guideline. No clinical source has been checked by this execution.",
                 "", f"- [Positive input/interpretation]({traces}/interpretation.json)", f"- [Positive CPU result]({traces}/result.json)", f"- [Executed explanation]({traces}/explanation.txt)",
                 f"- [Explicit-negative CPU result]({negative}/result.json)", f"- [Package controls](../validation_{group}.json)",
                 "", f"CAS asset: `{identities[group]}`. Structural tests passed: `{validations[group]['passed']}`. Test expectations are model-authored engineering controls, not independent medical gold.",
                 "", "Clinical decision: accept this bounded review flag / revise / reject / needs evidence. Please identify exact changes and a counterexample. Returned feedback is private and does not automatically change an executable.", ""]
        documents[f"cards/{card['id']}.md"] = "\n".join(text).encode()
        rows.append([card["id"], "not_reviewed", "", "", "", ""])
    for reviewer in ("reviewer_a", "reviewer_b"):
        stream = io.StringIO(newline="")
        writer = csv.writer(stream, lineterminator="\n")
        writer.writerow(["rule_id", "decision", "scope_or_severity_issue", "proposed_change", "counterexample", "supporting_source"])
        writer.writerows(rows)
        documents[f"{reviewer}.csv"] = stream.getvalue().encode()
    documents["REVIEW.md"] = ("# Executable model-knowledge review\n\nTwelve draft cards, two installed assets, actual CPU controls. Start with the cards below. No clinical approval or automatic prescribing is supplied.\n\n"
                                + "\n".join(f"- [{c['id']}: {c['title']}](cards/{c['id']}.md)" for c, _ in cards)
                                + "\n\nUse one independent blank reviewer CSV. Keep feedback private until both reviews return. Verify claims against current sources and review explicit assumptions/exceptions. A source link or checkbox does not silently approve code.\n\n"
                                  "The mutation demonstration deliberately deletes historical-allergy support; it is a seeded engineering control, not a newly discovered model error. Old and corrected cases remain replayable with unchanged interpretations.\n").encode()
    write_files(root, documents)


def run(root: Path, native: Native):
    guard()
    raw, author = read(HERE / "draft.jsonl"), json.loads(read(HERE / "AUTHOR.json"))
    groups = build.compile_groups(raw)
    root.mkdir(parents=True, exist_ok=False, mode=0o700)
    store = assets.Store(root / "cas")
    producer = {**author, "draft_sha256": core.digest(raw), "application_code": LOADED_CODE}
    identities, validations = {}, {}
    write_files(root, {"draft.jsonl": raw, "AUTHOR.json": core.canonical(author), "producer.json": core.canonical(producer)})
    for group, data in groups.items():
        identities[group] = store.install(data["spec"], {"model_draft": raw}, producer, data["tests"])
        write_files(root, {f"spec_{group}.json": core.canonical(data["spec"]), f"tests_{group}.json": core.canonical(data["tests"])})
        print(json.dumps({"phase": "cpu_controls", "group": group, "cases": len(data["tests"])}), flush=True)
        validations[group] = assets.run_tests(store, identities[group], root / "checks" / group, native)
        write_files(root, {f"validation_{group}.json": core.canonical(validations[group])})
        if not validations[group]["passed"]:
            raise core.Invalid("declared model-rule behavior failed its structural controls")
    # The deliberately seeded mutation tests the correction machinery. It is
    # labelled separately from the original model-authored candidate.
    original = groups["precautions"]
    history = next(t for t in original["tests"] if t["name"] == "r11_amox_allergy_historical")
    mutation = store.install(build.omit_historical_allergy(original["spec"]), {"model_draft": raw},
                             {"kind": "deliberately_seeded_mutation", "parent": identities["precautions"]}, [history])
    failure = assets.run_tests(store, mutation, root / "mutation-control", native)
    if failure["passed"]:
        raise core.Invalid("historical-allergy mutation was not detected")
    card = next(c for c, _ in build.cards(raw) if c["id"] == "r11_amox_allergy")
    source, completion = assets.test_input(build.inputs(card, allergy_history=True, question=True))
    assets.create_case(root / "before-correction", store, [identities["interactions"], mutation], source, completion, native,
                       {"kind": "deliberately_seeded_mutation_control", "training_eligible": False}, allow_candidate=True)
    assets.revise_case(root / "before-correction", root / "after-correction", store, native,
                       reason="Restore saved historical-allergy rules; deliberate mutation control, no model call",
                       assets=[identities["interactions"], identities["precautions"]])
    unchanged = read(root / "before-correction/interpretation.json") == read(root / "after-correction/interpretation.json")
    changed = read(root / "before-correction/result.json") != read(root / "after-correction/result.json")
    if not unchanged or not changed:
        raise core.Invalid("correction control did not isolate the rulebook change")
    replays = [assets.replay_case(root / name, store, native) for name in ("before-correction", "after-correction")]
    offline = HERE.parent / "offline.py"
    command = [sys.executable, str(offline), sys.executable, "-m", "pointer.cli", "replay", str(store.root),
               str(root / "after-correction"), "--cli", str(native.paths["cli"]), "--verify", str(native.paths["verify"])]
    cold = subprocess.run(command, capture_output=True, check=True, timeout=60)
    replay = json.loads(cold.stdout)
    if replay["model_calls"] or replay["neural_runtime_loaded"]:
        raise core.Invalid("CPU replay unexpectedly loaded a reader")
    guard()
    write_review(root, raw, groups, identities, validations)
    summary = {"cards": len(build.cards(raw)), "assets": identities,
               "structural_controls": sum(len(v["tests"]) for v in validations.values()), "all_controls_passed": True,
               "clinical_validation": "pending_independent_doctor_review", "source_basis": "saved_model_knowledge_draft_inferred",
               "mutation": {"deliberately_seeded": True, "test": failure, "same_interpretation": unchanged, "changed_result": changed,
                            "model_calls": 0, "mutated_asset": mutation}, "replays": replays, "offline_replay": replay,
               "cas": {"objects_written": store.written, "objects_reused": store.reused},
               "reader_accuracy": "not measured by rulebook controls", "local_runtime_model_calls_during_cpu_checks": 0}
    write_files(root, {"summary.json": core.canonical(summary), "assets.json": core.canonical(identities)})
    return summary


def live(root: Path, case: Path, weights: Path, native: Native):
    guard()
    store = assets.Store(root / "cas")
    identities = json.loads(read(root / "assets.json"))
    case.mkdir(parents=True, exist_ok=False, mode=0o700)
    # An explicitly assistant-authored INFERENCE FIXTURE; never training data.
    source = b"adult; on MTX qwk; Bactrim?"
    prompt = read(HERE / "reader.prompt.md")
    from model import LocalModel, extraction_schema
    schema = extraction_schema()
    vocabulary = store.load(identities["interactions"])[0]["spec"]["vocabulary"]
    for variant in schema["properties"]["items"]["oneOf"]:
        for field in ("subject", "predicate", "value"):
            variant["properties"][field] = {"type": "string", "enum": vocabulary[field]}
    write_files(case, {"source.bin": source, "prompt.txt": prompt, "schema.json": core.canonical(schema)})
    model = LocalModel(weights, threads=4)
    raw = model.complete(prompt.decode(), json.dumps({"medical_note": source.decode()}), schema, 1200).encode()
    write_files(case, {"raw-completion.json": raw, "reader.json": core.canonical(model.metadata)})
    guard()
    interpreted = core.validate(source, json.loads(raw))
    reference = {"items": [
        {**build.finding("demographic", "adult"), "quote": "adult", "occurrence": 0},
        {**build.finding("medication", "methotrexate"), "quote": "on MTX qwk", "occurrence": 0},
        {**build.finding("medication", "trimethoprim_sulfamethoxazole", "unspecified", kind="query", polarity="unknown", certainty="unknown"), "quote": "Bactrim?", "occurrence": 0}], "discards": []}
    from pointer.contract import scores
    expected = core.validate(source, reference)
    score = scores(source, [{**x, "start": x["span"]["start"], "end": x["span"]["end"]} for x in expected["items"]], json.loads(raw))
    write_files(case, {"reference.json": core.canonical(reference), "score.json": core.canonical(score)})
    result = assets.create_case(case / "decision", store, list(identities.values()), source, raw, native,
                                {"kind": "live_local_reader_on_test_only_fixture", "reader": model.metadata,
                                 "training_eligible": False, "fixture_not_a_patient_record": True}, allow_candidate=True)
    replay = assets.replay_case(case / "decision", store, native)
    write_files(case, {"report.json": core.canonical({"score": score, "case": result, "replay": replay,
                                                    "complete": interpreted["complete"], "clinical_validation": "not_established"})})
    return {"score": score, "replay": replay}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("build", "live"):
        child = commands.add_parser(name)
        child.add_argument("root", type=Path)
        child.add_argument("--cli", type=Path, required=True)
        child.add_argument("--verify", type=Path, required=True)
        if name == "live":
            child.add_argument("case", type=Path)
            child.add_argument("weights", type=Path)
    args = vars(parser.parse_args(argv))
    mode = args.pop("command")
    native = Native(args.pop("cli"), args.pop("verify"))
    return run(native=native, **args) if mode == "build" else live(native=native, **args)


if __name__ == "__main__":
    from pointer.limits import disable_core_dumps
    disable_core_dumps()
    print(json.dumps(main(), indent=2))
