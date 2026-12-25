"""Explicit local application boundary for immutable MYCIN consultations.

Only creation of a prose event imports the numeric reader. Replay compiles the
saved raw frames again, checks source bytes and native outputs, and never loads
weights. A manifest is an integrity record, not a signature or clinical approval.
"""
from __future__ import annotations

import argparse
import ast
import json
import re
import sys
import tempfile
from pathlib import Path

import core
from runtime import Native, read, write_files
from pointer.assets import HEX, Store
from pointer.runner import Runner
from synthetic_reader.normalization import make_table, normalize
from . import domain, engine, knowledge, therapy

HERE = Path(__file__).resolve().parent
OWN_CODE = ("__init__.py", "app.py", "domain.py", "engine.py", "knowledge.py", "therapy.py", "catalog.json",
            "showcase.py", "development_cases.json")
DEPENDENCIES = ("core.py", "runtime.py", "pointer/assets.py", "pointer/rulebook.py", "pointer/runner.py",
                "pointer/limits.py", "pointer/contract.py", "pointer/model_assets.py", "pointer/experiment.py",
                "pointer/network.py", "synthetic_reader/normalization.py", "synthetic_reader/data.py", "source_synth/refine.py")
FILE = re.compile(r"[a-z][a-z0-9_]{0,180}\.(?:adj|json|result\.json|verification\.json|explanation\.txt)\Z")
FORMULARIES = {"meningitis": "treatment/antibiotics/formulary.json", "bacteremia": "diagnosis/bacteremia/bsi-formulary.json"}


def code_identity():
    return {**{name: core.digest(read(HERE / name)) for name in OWN_CODE},
            **{"../" + name: core.digest(read(HERE.parent / name)) for name in DEPENDENCIES}}


LOADED_CODE = code_identity()


def check_code():
    if code_identity() != LOADED_CODE:
        raise core.Invalid("MYCIN implementation changed after loading")
    return LOADED_CODE


def decode(raw):
    def unique(pairs):
        result = {}
        for key, value in pairs:
            if key in result:
                raise core.Invalid("duplicate JSON field")
            result[key] = value
        return result
    return json.loads(raw, object_pairs_hook=unique,
                      parse_constant=lambda _: (_ for _ in ()).throw(core.Invalid("nonfinite JSON")))


def source_adapter(root):
    root = root.resolve(strict=True)
    def selected(name):
        relative = Path(name)
        if relative.is_absolute() or ".." in relative.parts or "\\" in name:
            raise core.Invalid("unsafe clinical source path")
        path = root / relative
        if not path.resolve(strict=True).is_relative_to(root) or any(p.is_symlink() for p in path.parents if p != root):
            raise core.Invalid("clinical source escaped selected root")
        return read(path)
    return selected


def recorded_event(store, reader, catalog, source, *, question=None, replace=False, reader_mode="single_pass"):
    if not isinstance(source, bytes) or not 1 <= len(source) <= 128:
        raise core.Invalid("one MYCIN event must contain 1..128 UTF-8 bytes; no silent truncation")
    text = source.decode().strip()
    field = question["field"] if question else None
    if replace and question is None:
        raise core.Invalid("correction requires a recorded field question")
    if reader_mode not in {"single_pass", "clause_refine"}:
        raise core.Invalid("unsupported reader mode")
    meta = {"source": store.put(source), "question": question, "replace_fields": [field] if replace else [],
            "status": None, "field": field, "reader": reader, "reader_mode": reader_mode}
    # A declared domain value wins over the status words: infection_source has a
    # real value "unknown", which must be recordable so the question is settled.
    if question and text in question["allowed_values"]:
        meta.update({"kind": "typed_answer", "model_calls": 0})
        raw = domain.typed_completion(source, field, text, catalog)
    elif question and text in {"unknown", "unavailable"}:
        meta.update({"kind": "typed_status", "model_calls": 0, "status": text,
                     "status_span": core.anchor(source, text, 0)})
        raw = {"items": [], "discards": [{"quote": text, "occurrence": 0,
                                         "reason": "Explicit typed status in saved question context; not a clinical finding"}]}
    else:
        from pointer.model_assets import load_reader
        from pointer.experiment import extract
        parameters, config, vocabulary, manifest, _ = load_reader(store, reader)
        raw, withheld = extract(parameters, config, vocabulary, source, manifest["training"]["selected_threshold"])
        meta.update({"kind": "compact_prose_reader", "model_calls": 1, "withheld_by_reader": withheld})
        if reader_mode == "clause_refine":
            from source_synth.refine import refine
            first = raw
            def infer(source_slice):
                return extract(parameters, config, vocabulary, source_slice, manifest["training"]["selected_threshold"])
            raw, trace = refine(source, first, infer)
            meta.update({"first_pass": store.put(core.canonical(first)), "refinement": store.put(core.canonical(trace)),
                         "model_calls": trace["model_calls"]})
    table = make_table(catalog)
    if meta["kind"] == "compact_prose_reader":
        grounded, report = normalize(source, raw, table)
    else:
        grounded, report = raw, {"algorithm": "recorded_question_context", "model_calls": 0}
    meta.update({"raw": store.put(core.canonical(raw)), "grounded": store.put(core.canonical(grounded)),
                 "normalization": store.put(core.canonical(report)),
                 "interpretation": store.put(core.canonical(core.validate(source, grounded)))})
    meta["id"] = core.digest(core.canonical(meta))
    return meta


def restore_events(store, rows, catalog):
    if not isinstance(rows, list) or not 1 <= len(rows) <= 16:
        raise core.Invalid("consultation supports 1..16 immutable source events")
    events = []
    table = make_table(catalog)
    for event in rows:
        if not isinstance(event, dict) or type(event.get("model_calls")) is not int or not 0 <= event["model_calls"] <= 129:
            raise core.Invalid("invalid recorded neural pass count")
        expected = {k: v for k, v in event.items() if k != "id"}
        if core.digest(core.canonical(expected)) != event["id"]:
            raise core.Invalid("source event identity changed")
        source = store.get(event["source"])
        if not 1 <= len(source) <= 128:
            raise core.Invalid("source event byte budget exceeded")
        raw = decode(store.get(event["raw"]))
        question = event["question"]
        if event["kind"] == "compact_prose_reader":
            if event.get("reader_mode", "single_pass") == "clause_refine":
                from source_synth.refine import replay as replay_refinement
                trace = decode(store.get(event["refinement"]))
                repeated = replay_refinement(source, decode(store.get(event["first_pass"])), trace)
                if repeated != raw or event["model_calls"] != trace["model_calls"]:
                    raise core.Invalid("clause-local inference trace does not replay")
            elif event.get("reader_mode", "single_pass") != "single_pass" or event["model_calls"] != 1:
                raise core.Invalid("unsupported prose method or inference count")
            grounded, report = normalize(source, raw, table)
        elif event["kind"] == "typed_answer":
            if not question or source.decode().strip() not in question["allowed_values"]:
                raise core.Invalid("typed answer outside recorded context")
            grounded = domain.typed_completion(source, question["field"], source.decode().strip(), catalog)
            if grounded != raw:
                raise core.Invalid("typed answer differs from recorded source")
            report = {"algorithm": "recorded_question_context", "model_calls": 0}
        elif event["kind"] == "typed_status":
            if (not question or event["status"] not in {"unknown", "unavailable"}
                    or source.decode().strip() != event["status"]
                    or event["status_span"] != core.anchor(source, event["status"], 0)):
                raise core.Invalid("typed status differs from recorded source")
            grounded = {"items": [], "discards": [{"quote": event["status"], "occurrence": 0,
                         "reason": "Explicit typed status in saved question context; not a clinical finding"}]}
            if grounded != raw:
                raise core.Invalid("typed status differs from recorded frames")
            report = {"algorithm": "recorded_question_context", "model_calls": 0}
        else:
            raise core.Invalid("unsupported source event")
        if event["kind"] != "compact_prose_reader" and event["model_calls"] != 0:
            raise core.Invalid("typed interpretation cannot claim neural passes")
        interpreted = core.validate(source, grounded)
        for name, value in (("grounded", grounded), ("normalization", report), ("interpretation", interpreted)):
            if core.canonical(value) != store.get(event[name]):
                raise core.Invalid("upstream interpretation does not replay: " + name)
        if event["replace_fields"] and (not question or event["replace_fields"] != [question["field"]]):
            raise core.Invalid("replacement outside recorded question context")
        events.append({**event, "interpretation": interpreted})
    return events


class NativeRuns:
    """Selected private workspace and bounded child-process binding."""
    def __init__(self, root, store, native):
        self.root, self.store, self.runner = root, store, Runner(native)
        self.files = {}
        self.count, self.bytes = 0, 0

    def __call__(self, name, program, verified):
        self.count += 1
        self.bytes += len(program)
        if self.count > 128 or len(program) > 256 * 1024 or self.bytes > 4 * 1024 * 1024:
            raise core.Invalid("consultation-wide native work budget exceeded")
        if not FILE.fullmatch(name + ".adj") or name + ".adj" in self.files:
            raise core.Invalid("unsafe or repeated native program name")
        files = {name + ".adj": program}
        write_files(self.root, files)
        path = str(self.root / (name + ".adj"))
        result = self.runner.call("cli", path)
        files[name + ".result.json"] = result
        if verified:
            proof = self.runner.call("verify", "--snapshots", str(self.store.objects), path)
            report = decode(proof)
            if not report.get("fully_verified") or not report.get("verified") or report.get("truncated_queries"):
                raise core.Invalid("native source/derivation verification incomplete")
            files[name + ".verification.json"] = proof
            files[name + ".explanation.txt"] = self.runner.call("cli", "--explain", path)
        write_files(self.root, {k: v for k, v in files.items() if k != name + ".adj"})
        self.files.update(files)
        if sum(len(raw) for raw in self.files.values()) > 64 * 1024 * 1024:
            raise core.Invalid("consultation-wide native output budget exceeded")
        return {**decode(result), "program_sha256": core.digest(program), "result_sha256": core.digest(result)}


def transition(child, parent, report):
    if type(child.get("new_model_calls")) is not int or not 0 <= child["new_model_calls"] <= 129:
        raise core.Invalid("invalid child neural pass count")
    immutable = ("format", "domain", "code", "binaries", "catalog", "table", "mapping_source", "formulary", "formulary_sources", "profile", "reader", "reader_mode")
    if any(child[k] != parent[k] for k in immutable) or child["depth"] != parent["depth"] + 1:
        raise core.Invalid("parent-to-child configuration changed outside a rulebook revision")
    old, new = parent["events"], child["events"]
    if new == old:
        if child["new_model_calls"] != 0:
            raise core.Invalid("rulebook revision called a model")
        return
    if (len(new) != len(old) + 1 or new[:-1] != old or child["registry"] != parent["registry"]
            or child["new_model_calls"] != new[-1]["model_calls"]):
        raise core.Invalid("source history was rewritten or combined with a revision")
    event = new[-1]
    if event["reader"] != child["reader"]:
        raise core.Invalid("event reader differs from consultation")
    if event["reader_mode"] != child["reader_mode"]:
        raise core.Invalid("event inference mode differs from consultation")
    if event["question"] is not None and event["question"] not in report["questions"]:
        raise core.Invalid("answer context was not an actual immediate-parent question")
    if event["kind"] != "compact_prose_reader" and event["question"] is None:
        raise core.Invalid("typed event lacks a recorded parent question")


def regenerate(config, store, root, native):
    if (config["format"] != "mycin_consultation_v1" or config["domain"] not in FORMULARIES
            or config["code"] != check_code() or config["binaries"] != native.identity):
        raise core.Invalid("unsupported consultation or implementation/native pin")
    depth, parent = config["depth"], config["parent"]
    if type(depth) is not int or not 0 <= depth <= 15:
        raise core.Invalid("invalid consultation lineage depth")
    def accounting(record):
        events = record["events"]
        if (type(record.get("new_model_calls")) is not int or not 0 <= record["new_model_calls"] <= 129
                or not isinstance(events, list) or not 1 <= len(events) <= 16
                or any(not isinstance(e, dict) or type(e.get("model_calls")) is not int
                       or not 0 <= e["model_calls"] <= 129 for e in events)):
            raise core.Invalid("invalid consultation inference accounting")
        if record["depth"] == 0 and (len(events) != 1 or events[0]["kind"] != "compact_prose_reader"
                or events[0]["question"] is not None or events[0]["replace_fields"]
                or record["new_model_calls"] != events[0]["model_calls"]):
            raise core.Invalid("root source context/inference count differs")
    accounting(config)
    child = config
    for expected_depth in range(depth - 1, -1, -1):
        ancestor = decode(store.get(parent))
        if ancestor.get("format") != "mycin_session_manifest_v1":
            raise core.Invalid("invalid parent manifest")
        for identity in ancestor["files"].values():
            store.get(identity)
        previous = decode(store.get(ancestor["files"]["config.json"]))
        accounting(previous)
        if type(previous.get("depth")) is not int or previous["depth"] != expected_depth:
            raise core.Invalid("lineage depth differs from archived parent")
        transition(child, previous, decode(store.get(ancestor["files"]["report.json"])))
        child = previous
        parent = previous["parent"]
    if parent is not None:
        raise core.Invalid("lineage root has an unexpected parent")
    registry = decode(store.get(config["registry"]))
    # Rebuild every clinical import from the archived upstream source, rather
    # than trusting a saved compiled program merely because its hash matches.
    def archived(name):
        identity = registry["correction_source"] if name == "proofs/cost_to_correct.py" else registry["libraries"][name]["upstream"]
        return store.get(identity)
    repeated = knowledge.capture(archived, store.put, corrected=registry["corrected_dependency_demo"])
    if core.canonical(repeated) != store.get(config["registry"]):
        raise core.Invalid("clinical source compilation does not replay")
    catalog = decode(store.get(config["catalog"]))
    domain.validate_catalog_bindings(catalog)
    if core.canonical(make_table(catalog)) != store.get(config["table"]):
        raise core.Invalid("terminology asset differs from catalog")
    events = restore_events(store, config["events"], catalog)
    if (config["reader_mode"] not in {"single_pass", "clause_refine"}
            or any(e["reader_mode"] != config["reader_mode"] for e in events)):
        raise core.Invalid("consultation reader mode differs from recorded events")
    formulary = decode(store.get(config["formulary"]))
    sources = config["formulary_sources"]
    repeated_formulary = knowledge.prepare_formulary(decode(store.get(sources["draft"])),
                         decode(store.get(sources["gated"])) if sources["gated"] else None)
    if core.canonical(repeated_formulary) != store.get(config["formulary"]):
        raise core.Invalid("formulary transformation does not replay")
    profile = decode(store.get(config["profile"])) if config["profile"] else None
    runs = NativeRuns(root, store, native)
    report = engine.consultation(config, events, registry, catalog, formulary, profile, runs, store.put)
    report.update({"new_model_calls": config["new_model_calls"], "lifetime_model_calls": sum(e["model_calls"] for e in events),
                   "parent": config["parent"], "reader": config["reader"], "registry": config["registry"]})
    return report, runs.files


def finish(root, store, config, native):
    report, files = regenerate(config, store, root, native)
    files.update({"config.json": core.canonical(config), "report.json": core.canonical(report)})
    write_files(root, {k: v for k, v in files.items() if k in {"config.json", "report.json"}})
    objects = sorted(p.name for p in store.objects.iterdir())
    if len(objects) > 1024:
        raise core.Invalid("consultation CAS exceeds object budget")
    for identity in objects:
        store.get(identity)
    manifest = {"format": "mycin_session_manifest_v1", "code": check_code(), "binaries": native.identity,
                "objects": objects, "files": {name: core.digest(raw) for name, raw in files.items()}}
    write_files(root, {"manifest.json": core.canonical(manifest)})
    return report


def create(note, output, student, native, *, clinical_root, domain_name="meningitis", profile_path=None, corrected=True, catalog_path=None,
           reader_mode="single_pass"):
    check_code()
    if domain_name not in FORMULARIES:
        raise core.Invalid("unsupported MYCIN domain")
    if reader_mode not in {"single_pass", "clause_refine"}:
        raise core.Invalid("unsupported reader mode")
    source = read(note)
    catalog_raw = read(catalog_path if catalog_path is not None else HERE / "catalog.json")
    catalog = decode(catalog_raw)
    domain.validate_catalog_bindings(catalog)
    read_source = source_adapter(clinical_root)
    output.mkdir(parents=True, exist_ok=False, mode=0o700)
    store = Store(output / "cas")
    registry = knowledge.capture(read_source, store.put, corrected=corrected)
    # Bind the copied mapping to its actual historical authoring source.
    mapping_source = read_source("diagnosis/organisms/identify.py")
    tree = ast.parse(mapping_source)
    mapping = [ast.literal_eval(n.value) for n in tree.body if isinstance(n, ast.Assign)
               and any(isinstance(t, ast.Name) and t.id == "ORG_TO_FORMULARY" for t in n.targets)]
    if mapping != [therapy.ORG_MAPPING]:
        raise core.Invalid("legacy organism mapping changed")
    from pointer.model_assets import install_reader
    reader = install_reader(store, student, "mycin_research")
    profile_raw = read(profile_path) if profile_path else None
    draft_raw = read_source(FORMULARIES[domain_name])
    formulary_sources = {"draft": store.put(draft_raw), "gated": None, "registry": None}
    gated = None
    if domain_name == "meningitis":
        registry_raw = read_source("treatment/antibiotics/cas/registry.json")
        legacy = decode(registry_raw)["root"]
        if not isinstance(legacy, str) or not re.fullmatch(r"[0-9a-f]{16}", legacy):
            raise core.Invalid("invalid legacy formulary root")
        gated_raw = read_source(f"treatment/antibiotics/cas/objects/{legacy}.json")
        gated = decode(gated_raw)
        formulary_sources.update({"gated": store.put(gated_raw), "registry": store.put(registry_raw)})
    formulary = knowledge.prepare_formulary(decode(draft_raw), gated)
    config = {"format": "mycin_consultation_v1", "domain": domain_name, "code": check_code(), "binaries": native.identity,
              "registry": store.put(core.canonical(registry)), "catalog": store.put(catalog_raw),
              "table": store.put(core.canonical(make_table(catalog))), "mapping_source": store.put(mapping_source),
              "formulary": store.put(core.canonical(formulary)), "formulary_sources": formulary_sources,
              "profile": store.put(profile_raw) if profile_raw is not None else None,
              "reader": reader, "reader_mode": reader_mode, "events": [], "parent": None, "depth": 0, "new_model_calls": 1}
    event = recorded_event(store, reader, catalog, source, reader_mode=reader_mode)
    config["events"], config["new_model_calls"] = [event], event["model_calls"]
    return finish(output, store, config, native)


def inspect(root, native):
    root = root.resolve(strict=True)
    manifest = decode(read(root / "manifest.json"))
    if (set(manifest) != {"format", "code", "binaries", "objects", "files"}
            or manifest["format"] != "mycin_session_manifest_v1" or manifest["code"] != check_code()
            or manifest["binaries"] != native.identity):
        raise core.Invalid("session implementation or executable identity differs")
    if (not isinstance(manifest["objects"], list) or len(manifest["objects"]) > 1024
            or len(set(manifest["objects"])) != len(manifest["objects"])
            or not isinstance(manifest["files"], dict) or not 2 <= len(manifest["files"]) <= 512):
        raise core.Invalid("session manifest budget exceeded")
    store = Store(root / "cas")
    total = 0
    for identity in manifest["objects"]:
        total += len(store.get(identity))
        if total > 64 * 1024 * 1024:
            raise core.Invalid("session CAS byte budget exceeded")
    if set(p.name for p in store.objects.iterdir()) != set(manifest["objects"]):
        raise core.Invalid("CAS object inventory differs")
    files = {}
    for name, identity in manifest["files"].items():
        if not FILE.fullmatch(name) or not HEX.fullmatch(identity):
            raise core.Invalid("unsafe session filename or digest")
        files[name] = read(root / name)
        total += len(files[name])
        if core.digest(files[name]) != identity or total > 96 * 1024 * 1024:
            raise core.Invalid("session bytes changed or exceeded budget")
    if not {"config.json", "report.json"}.issubset(files):
        raise core.Invalid("incomplete session")
    return manifest, store, files


def replay(root, native):
    manifest, original, files = inspect(root, native)
    with tempfile.TemporaryDirectory(prefix="mycin-replay-", dir=root.resolve().parent) as directory:
        scratch = Path(directory)
        store = Store(scratch / "cas")
        for identity in manifest["objects"]:
            store.put(original.get(identity))
        report, repeated = regenerate(decode(files["config.json"]), store, scratch, native)
        repeated.update({"config.json": files["config.json"], "report.json": core.canonical(report)})
        if repeated != files or set(p.name for p in store.objects.iterdir()) != set(manifest["objects"]):
            raise core.Invalid("consultation replay differs")
    return {"replayed": True, "model_calls": 0, "neural_runtime_loaded": any(x in sys.modules for x in ("numpy", "jax", "torch")),
            "manifest_sha256": core.digest(core.canonical(manifest)), "programs": sum(n.endswith(".adj") for n in files),
            "upstream_interpretation_rechecked": True, "clinical_validation": False}


def extend(parent, output, native, *, note=None, question_id=None, replace=False, revision=None):
    replay(parent, native)
    manifest, previous, files = inspect(parent, native)
    config = decode(files["config.json"])
    if type(config["depth"]) is not int or not 0 <= config["depth"] < 15:
        raise core.Invalid("consultation lineage limit reached")
    question = None
    if question_id is not None:
        choices = [q for q in decode(files["report.json"])["questions"] if q["id"] == question_id]
        if len(choices) != 1:
            raise core.Invalid("answer requires a current recorded question id")
        question = choices[0]
    if revision is not None and note is not None:
        raise core.Invalid("revision and new source must be separate auditable turns")
    if note is None and revision is None:
        raise core.Invalid("new source or rulebook revision required")
    if replace and (question is None or note is None):
        raise core.Invalid("explicit correction requires a field question and source")
    output.mkdir(parents=True, exist_ok=False, mode=0o700)
    store = Store(output / "cas")
    for identity in manifest["objects"]:
        store.put(previous.get(identity))
    for raw in files.values():
        store.put(raw)
    store.put(core.canonical(manifest))
    config.update({"parent": core.digest(core.canonical(manifest)), "depth": config["depth"] + 1, "new_model_calls": 0})
    if revision is not None:
        old = decode(store.get(config["registry"]))
        def selected(name):
            if name == "proofs/cost_to_correct.py":
                identity = old["correction_source"]
                if identity is None:
                    raise core.Invalid("baseline-only lineage lacks an archived correction; start from corrected assets")
                return store.get(identity)
            return store.get(old["libraries"][name]["upstream"])
        registry = knowledge.capture(selected, store.put, corrected=revision == "dependency-corrected")
        config["registry"] = store.put(core.canonical(registry))
    if note is not None:
        event = recorded_event(store, config["reader"], decode(store.get(config["catalog"])), read(note),
                               question=question, replace=replace, reader_mode=config["reader_mode"])
        config["events"].append(event)
        config["new_model_calls"] = event["model_calls"]
    return finish(output, store, config, native)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, required=True)
    parser.add_argument("--verify", type=Path, required=True)
    commands = parser.add_subparsers(dest="command", required=True)
    make = commands.add_parser("create")
    for name in ("note", "output", "student", "clinical_root"):
        make.add_argument(name, type=Path)
    make.add_argument("--domain", choices=list(FORMULARIES), default="meningitis", dest="domain_name")
    make.add_argument("--profile", type=Path, dest="profile_path")
    make.add_argument("--catalog", type=Path, dest="catalog_path")
    make.add_argument("--reader-mode", choices=["single_pass", "clause_refine"], default="single_pass")
    again = commands.add_parser("replay")
    again.add_argument("root", type=Path)
    add = commands.add_parser("add")
    add.add_argument("parent", type=Path)
    add.add_argument("note", type=Path)
    add.add_argument("output", type=Path)
    add.add_argument("--question-id")
    add.add_argument("--replace", action="store_true")
    revise = commands.add_parser("revise")
    revise.add_argument("parent", type=Path)
    revise.add_argument("output", type=Path)
    revise.add_argument("revision", choices=["baseline", "dependency-corrected"])
    args = vars(parser.parse_args(argv))
    command = args.pop("command")
    native = Native(args.pop("cli"), args.pop("verify"))
    if command == "create":
        result = create(**args, native=native)
    elif command == "replay":
        result = replay(**args, native=native)
    else:
        result = extend(**args, native=native)
    if command != "replay":
        result = {"status": result["status"], "new_model_calls": result["new_model_calls"],
                  "therapy_status": result["therapy"]["status"], "therapy_blockers": result["therapy"]["reasons"],
                  "questions": [{k: q[k] for k in ("id", "field", "text", "allowed_values", "reason")}
                                for q in result["questions"][:5]], "clinical_validation": False}
    print(json.dumps(result, allow_nan=False), flush=True)
    return result


if __name__ == "__main__":
    main()
