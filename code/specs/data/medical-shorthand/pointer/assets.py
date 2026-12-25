"""Local content-addressed knowledge assets and model-free CPU decision replay.

The compiled executable is the ADJ engine. Rulebooks are data assets; changing
one creates a new package identity, without rewriting model weights or old
decisions. This is an integrity/replay mechanism, not package authentication or
clinical approval. Version 1 packages remain research candidates.
"""
from __future__ import annotations

import json
import re
import tempfile
from pathlib import Path

import core
from runtime import Native, read, write_files
from . import rulebook
from .runner import Budget, Runner

HEX = re.compile(r"[0-9a-f]{64}\Z")
OUTPUTS = ("verification.json", "result.json", "explanation.txt")
CASE_INPUTS = ("source.bin", "completion.json", "interpretation.json", "program.adj", "review.json", "compiler-pair.json")


def implementation():
    here = Path(__file__).parent
    return {name: core.digest(read(here / name)) for name in ("assets.py", "rulebook.py", "runner.py", "limits.py", "contract.py")}


class Store:
    """Explicitly selected local filesystem adapter; no network or fallback."""
    def __init__(self, root: Path):
        if root.is_symlink():
            raise core.Invalid("CAS root must not be a symlink")
        root.mkdir(parents=True, exist_ok=True, mode=0o700)
        self.root = root.resolve()
        if self.root.stat().st_mode & 0o077:
            raise core.Invalid("CAS root must be private (0700)")
        self.objects = self.root / "objects"
        if self.objects.is_symlink():
            raise core.Invalid("CAS objects must not be a symlink")
        self.objects.mkdir(exist_ok=True, mode=0o700)
        if self.objects.stat().st_mode & 0o077:
            raise core.Invalid("CAS object directory must be private (0700)")
        self.written, self.reused = 0, 0
        # Capture BEFORE a caller can spend minutes in a reader/author model.
        self.compiler = implementation()

    def check_binding(self):
        if implementation() != self.compiler:
            raise core.Invalid("loaded asset compiler changed during drafting or inference")

    def get(self, digest: str) -> bytes:
        if not isinstance(digest, str) or not HEX.fullmatch(digest):
            raise core.Invalid("invalid asset digest")
        raw = read(self.objects / digest)
        if core.digest(raw) != digest:
            raise core.Invalid("CAS object changed")
        return raw

    def put(self, raw: bytes) -> str:
        if not isinstance(raw, bytes) or len(raw) > 32 * 1024 * 1024:
            raise core.Invalid("invalid CAS object")
        digest = core.digest(raw)
        if (self.objects / digest).exists():
            self.get(digest)
            self.reused += 1
        else:
            write_files(self.objects, {digest: raw})
            self.written += 1
        return digest

    def install(self, spec: dict, sources: dict[str, bytes], producer: dict, tests: list | None = None) -> str:
        self.check_binding()
        sources = rulebook.normalized_sources(spec, sources)
        compiled = rulebook.compile_spec(spec, sources)
        tests = [] if tests is None else tests
        validate_tests(spec, tests)
        package = {"format": 1, "status": "candidate", "spec": spec, "producer": producer,
                   "sources": {name: self.put(raw) for name, raw in sources.items()},
                   "compiled_adj": self.put(compiled), "tests": self.put(core.canonical(tests)),
                   "compiler": self.compiler}
        self.check_binding()
        return self.put(core.canonical(package))

    def load(self, digest: str) -> tuple[dict, dict[str, bytes]]:
        self.check_binding()
        package = json.loads(self.get(digest))
        if (not isinstance(package, dict) or set(package) != {"format", "status", "spec", "producer", "sources", "compiled_adj", "tests", "compiler"}
                or package["format"] != 1 or package["status"] != "candidate"
                or package["compiler"] != self.compiler
                or not isinstance(package["sources"], dict) or len(package["sources"]) > 32):
            raise core.Invalid("unsupported package or compiler identity")
        sources = {name: self.get(value) for name, value in package["sources"].items()}
        compiled = rulebook.compile_spec(package["spec"], sources)
        if compiled != self.get(package["compiled_adj"]):
            raise core.Invalid("stored compiled asset differs from typed specification")
        validate_tests(package["spec"], json.loads(self.get(package["tests"])))
        return package, sources


def assemble(store: Store, asset_ids: list[str], source: bytes, completion: bytes) -> tuple[bytes, dict]:
    if (not isinstance(asset_ids, list) or not 1 <= len(asset_ids) <= 16
            or len(set(asset_ids)) != len(asset_ids)):
        raise core.Invalid("need 1..16 distinct rulebook assets")
    interpreted = core.validate(source, json.loads(completion))
    program = core.emit(interpreted)
    if len(program) > 8 * 1024 * 1024:
        raise core.Invalid("combined program exceeds its byte budget")
    names = set()
    for identity in asset_ids:
        package, sources = store.load(identity)
        spec = package["spec"]
        if spec["name"] in names:
            raise core.Invalid("two versions of the same package cannot share a case")
        names.add(spec["name"])
        addition = rulebook.compile_spec(spec, sources)
        if len(program) + len(addition) > 8 * 1024 * 1024:
            raise core.Invalid("combined program exceeds its byte budget")
        program += addition
    return program, interpreted


def execute(native: Native, path: Path, store: Store) -> dict[str, bytes]:
    native.check_software()
    store.check_binding()
    runner = Runner(native)
    verification = runner.call("verify", "--snapshots", str(store.objects), str(path))
    report = json.loads(verification)
    if (report.get("verified") is not True or report.get("fully_verified") is not True
            or report.get("truncated_queries")):
        raise core.Invalid("CPU derivation or literal provenance verification incomplete")
    outputs = {"verification.json": verification, "result.json": runner.call("cli", str(path)),
               "explanation.txt": runner.call("cli", "--explain", str(path))}
    store.check_binding()
    return outputs


def create_case(root: Path, store: Store, asset_ids: list[str], source: bytes, completion: bytes,
                native: Native, producer: dict, *, allow_candidate=False, parent=None) -> dict:
    if not allow_candidate:
        raise core.Invalid("candidate rulebooks require explicit research override")
    store.check_binding()
    code = store.compiler
    program, interpreted = assemble(store, asset_ids, source, completion)
    store.put(source)
    store.put(core.POLICY)
    review = review_requirements(interpreted, [store.load(x)[0]["spec"] for x in asset_ids])
    files = {"source.bin": source, "completion.json": completion, "interpretation.json": core.canonical(interpreted),
             "program.adj": program, "review.json": core.canonical(review),
             "compiler-pair.json": core.canonical(compiler_pair(interpreted, asset_ids, program))}
    root.mkdir(parents=True, exist_ok=False, mode=0o700)
    write_files(root, files)
    outputs = execute(native, root / "program.adj", store)
    if assemble(store, asset_ids, source, completion)[0] != program or implementation() != code:
        raise core.Invalid("asset implementation changed during execution")
    for snapshot in (source, core.POLICY):
        store.get(core.digest(snapshot))
    write_files(root, outputs)
    record = {"format": 1, "assets": asset_ids, "producer": producer, "parent": parent,
              "status": "research_candidate_rules", "binaries": native.identity,
              "resource_budget": Budget().__dict__,
              "software": {"asset_adapter": code, "native_adapter": native.software},
              "files": {name: core.digest(raw) for name, raw in (files | outputs).items()}}
    write_files(root, {"record.json": core.canonical(record)})
    return {"case": str(root), "record_sha256": core.digest(core.canonical(record)),
            "assets": asset_ids, "complete": interpreted["complete"], "fully_verified": True,
            "clinical_validation": "not_established", "review": review, "model_calls_for_reasoning": 0}


def inspect_case(root: Path, store: Store, native: Native):
    if root.is_symlink():
        raise core.Invalid("case root must not be a symlink")
    raw = read(root / "record.json")
    record = json.loads(raw)
    required = {"format", "assets", "producer", "parent", "status", "binaries", "software", "files", "resource_budget"}
    if (not isinstance(record, dict) or set(record) != required or record["format"] != 1
            or record["status"] != "research_candidate_rules" or record["binaries"] != native.identity
            or record["resource_budget"] != Budget().__dict__
            or record["software"] != {"asset_adapter": implementation(), "native_adapter": native.software}
            or set(record["files"]) != {*CASE_INPUTS, *OUTPUTS}):
        raise core.Invalid("case schema or executable/software pins differ")
    files = {name: read(root / name) for name in record["files"]}
    if any(core.digest(value) != record["files"][name] for name, value in files.items()):
        raise core.Invalid("case artifact changed")
    program, interpreted = assemble(store, record["assets"], files["source.bin"], files["completion.json"])
    if (program != files["program.adj"] or core.canonical(interpreted) != files["interpretation.json"]
            or core.canonical(review_requirements(interpreted, [store.load(x)[0]["spec"] for x in record["assets"]])) != files["review.json"]):
        raise core.Invalid("case differs from original inputs")
    if core.canonical(compiler_pair(interpreted, record["assets"], program)) != files["compiler-pair.json"]:
        raise core.Invalid("compiler pair differs from the executed interpretation")
    # Missing shared snapshots fail closed rather than being recreated in replay.
    for snapshot in (files["source.bin"], core.POLICY):
        if store.get(core.digest(snapshot)) != snapshot:
            raise core.Invalid("case snapshot differs")
    return record, files, core.digest(raw)


def replay_case(root: Path, store: Store, native: Native) -> dict:
    record, files, digest = inspect_case(root, store, native)
    with tempfile.TemporaryDirectory(prefix="asset-replay-", dir=root.parent) as directory:
        scratch = Path(directory)
        write_files(scratch, {"program.adj": files["program.adj"]})
        outputs = execute(native, scratch / "program.adj", store)
    for name, value in outputs.items():
        if value != files[name]:
            raise core.Invalid(f"native replay differs: {name}")
    return {"record_sha256": digest, "assets": record["assets"], "matched": list(OUTPUTS), "model_calls": 0}


def revise_case(original: Path, destination: Path, store: Store, native: Native, *, reason: str,
                completion: bytes | None = None, assets: list[str] | None = None) -> dict:
    core.text(reason, "correction reason", 4096)
    record, files, digest = inspect_case(original, store, native)
    parent = {"record_sha256": digest, "reason": reason,
              "kind": "interpretation_correction" if completion is not None else "rulebook_update"}
    return create_case(destination, store, record["assets"] if assets is None else assets, files["source.bin"],
                       files["completion.json"] if completion is None else completion, native,
                       {"kind": "recorded_case_revision", "original_producer": record["producer"]},
                       allow_candidate=True, parent=parent)


def review_requirements(interpreted: dict, specifications=()) -> dict:
    groups = {}
    uncertain, unanswered = [], []
    for index, item in enumerate(interpreted["items"]):
        key = tuple(item[k] for k in ("subject", "predicate", "value", "time"))
        if item["kind"] == "fact":
            groups.setdefault(key, set()).add(item["polarity"])
        elif item["kind"] == "uncertainty":
            uncertain.append(index)
    conflicts = [list(key) for key, polarities in groups.items() if len(polarities) > 1]
    vocabularies = [spec["vocabulary"] for spec in specifications if spec.get("vocabulary")]
    unrouted = [index for index, item in enumerate(interpreted["items"])
                if vocabularies and not any(all(item[field] in vocabulary[field] for field in ("subject", "predicate", "value"))
                                            for vocabulary in vocabularies)]
    for index, item in enumerate(interpreted["items"]):
        if item["kind"] != "query":
            continue
        scope = tuple(item[k] for k in ("subject", "predicate", "value"))
        answers = [polarities for key, polarities in groups.items()
                   if key[:3] == scope and (item["time"] == "unspecified" or key[3] == item["time"])]
        if not answers or len(set().union(*answers)) != 1:
            unanswered.append(index)
    extraction_review = bool(interpreted["uninterpreted"] or uncertain or unanswered or conflicts or unrouted)
    return {"uninterpreted": interpreted["uninterpreted"], "uncertain_items": uncertain,
            "unanswered_queries": unanswered, "contradictory_scopes": conflicts, "outside_package_vocabulary": unrouted,
            "extraction_requires_review": extraction_review, "rulebook_requires_review": True,
            "requires_review": True,
            "clinical_applicability": "package metadata recorded; not automatically established"}


def compiler_pair(interpreted: dict, asset_ids: list[str], program: bytes) -> dict:
    return {"interpretation": interpreted, "asset_ids": asset_ids, "program_adj": program.decode(),
            "producer": "deterministic_checked_compiler", "training_eligible": False}


def validate_tests(spec: dict, tests: list) -> None:
    from .contract import ATTRIBUTES
    if not isinstance(tests, list) or len(tests) > 128:
        raise core.Invalid("invalid package test suite")
    for case in tests:
        if (not isinstance(case, dict) or set(case) != {"name", "findings", "expected"}
                or not isinstance(case["name"], str) or not core.ATOM.fullmatch(case["name"])
                or not isinstance(case["findings"], list) or not 1 <= len(case["findings"]) <= 32
                or not isinstance(case["expected"], list) or len(case["expected"]) > 256):
            raise core.Invalid("invalid package test case")
        source, completion = test_input(case["findings"])
        core.validate(source, json.loads(completion))
        for finding in case["findings"]:
            if set(finding) != set(ATTRIBUTES):
                raise core.Invalid("test finding has unknown fields")
        for expected in case["expected"]:
            rulebook.relation(expected, rulebook.RESERVED | spec["signatures"], ground=True)
            if expected["predicate"] not in {q["predicate"] for q in spec["queries"]}:
                raise core.Invalid("expected test result has no enumerated query")


def test_input(findings: list[dict]) -> tuple[bytes, bytes]:
    # Test evidence is explicitly serialized STRUCTURED fixtures, not invented
    # clinical prose and never part of the reader's training data.
    source = b"\n".join(core.canonical(finding).rstrip(b"\n") for finding in findings)
    items = []
    for index, finding in enumerate(findings):
        quote = core.canonical(finding).decode().rstrip("\n")
        occurrence = sum(previous == finding for previous in findings[:index])
        items.append({**finding, "quote": quote, "occurrence": occurrence})
    return source, core.canonical({"items": items, "discards": []})


def run_tests(store: Store, identity: str, root: Path, native: Native) -> dict:
    package, _ = store.load(identity)
    tests = json.loads(store.get(package["tests"]))
    if not tests:
        return {"passed": False, "tests": [], "reason": "no independently supplied tests"}
    results = []
    for case in tests:
        source, completion = test_input(case["findings"])
        destination = root / case["name"]
        create_case(destination, store, [identity], source, completion, native,
                    {"kind": "structural_rulebook_test", "training_eligible": False}, allow_candidate=True)
        output = json.loads(read(destination / "result.json"))
        actual = set()
        for query in package["spec"]["queries"]:
            # Enumerated queries must have distinct variables in every slot.
            args = query["args"]
            if len(set(args)) != len(args) or any(not rulebook.VARIABLE.fullmatch(x) for x in args):
                raise core.Invalid("package tests require enumerating variable queries")
            name = package["spec"]["name"] + "__" + query["predicate"]
            rendered = name + "(" + ", ".join(x[1:] for x in args) + ")"
            answer = next((row for row in output.get("recall", []) if row["query"] == rendered), None)
            if answer is None:
                raise core.Invalid("native result omitted a package test query")
            for row in answer["answers"]:
                actual.add((query["predicate"], *(row["bindings"][x[1:]] for x in args)))
        expected = {(row["predicate"], *row["args"]) for row in case["expected"]}
        results.append({"name": case["name"], "passed": actual == expected,
                        "expected": sorted(expected), "actual": sorted(actual)})
    return {"passed": all(row["passed"] for row in results), "tests": results,
            "clinical_validation": "not_established_by_structural_tests"}
