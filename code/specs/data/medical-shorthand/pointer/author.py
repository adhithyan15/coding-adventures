"""Local LLM rulebook drafting into the checked typed asset language.

The model proposes logic and exact source quotes. It never emits executable
strings, selects a filesystem path, or grants clinical approval to its output.
Caller-supplied tests remain separate from model-generated candidate rules.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import core
from runtime import Native, read, write_files
from .assets import Store, run_tests

PROMPT = """Draft positive-Datalog rules from only the supplied source and interface.
Return JSON with key rules. Each rule has head (predicate,args), when (an array
of predicate,args relations), and support (source,quote,occurrence). source must
be guideline. quote must be an EXACT substring of the source. Use only supplied
predicates, atom arguments, and variables starting with $ and a capital letter.
Head variables must occur in the body. The reserved finding relation has arguments
subject,predicate,value,polarity,certainty,time. It describes interpreted evidence,
not universal medical truth. Restrict active patient conditions to patient,
affirmed,certain,current when the requested interface requires active conditions.
Do not add clinical knowledge absent from the source. Do not modify the supplied
queries or applicability. No arithmetic, quantities, negation-as-failure or code.
"""
LOADED_AUTHOR_SHA256 = core.digest(read(Path(__file__)))


def draft(producer, source: bytes, base: dict, record_response=None) -> tuple[dict, str]:
    schema = {"type": "object", "properties": {"rules": {"type": "array", "minItems": 1, "maxItems": 32,
              "items": {"type": "object", "properties": {
                  "head": {"type": "object", "properties": {"predicate": {"type": "string"},
                           "args": {"type": "array", "items": {"type": "string"}}},
                           "required": ["predicate", "args"], "additionalProperties": False},
                  "when": {"type": "array", "items": {"type": "object", "properties": {
                           "predicate": {"type": "string"}, "args": {"type": "array", "items": {"type": "string"}}},
                           "required": ["predicate", "args"], "additionalProperties": False}},
                  "support": {"type": "object", "properties": {"source": {"type": "string", "const": "guideline"},
                              "quote": {"type": "string"}, "occurrence": {"type": "integer", "minimum": 0}},
                              "required": ["source", "quote", "occurrence"], "additionalProperties": False}},
                  "required": ["head", "when", "support"], "additionalProperties": False}}},
              "required": ["rules"], "additionalProperties": False}
    raw = producer.complete(PROMPT, json.dumps({"source": source.decode(), "interface": base}, sort_keys=True), schema, 1200)
    if record_response is not None:
        record_response(raw)
    result = json.loads(raw)
    if set(result) != {"rules"}:
        raise core.Invalid("author changed the requested interface")
    return {**base, "rules": result["rules"]}, raw


def author(root: Path, store: Store, model, source: bytes, base: dict, tests: list, native: Native):
    if core.digest(read(Path(__file__))) != LOADED_AUTHOR_SHA256:
        raise core.Invalid("loaded author implementation changed")
    store.check_binding()
    root.mkdir(parents=True, exist_ok=False, mode=0o700)
    producer_identity = {**model.metadata, "prompt_sha256": core.digest(PROMPT.encode()),
                         "author_sha256": LOADED_AUTHOR_SHA256, "compiler": store.compiler}
    write_files(root, {"source.txt": source, "interface.json": core.canonical(base),
                       "tests.json": core.canonical(tests), "producer.json": core.canonical(producer_identity)})
    try:
        spec, _ = draft(model, source, base,
                        lambda raw: write_files(root, {"raw-completion.json": raw.encode()}))
        if core.digest(read(Path(__file__))) != LOADED_AUTHOR_SHA256:
            raise core.Invalid("author implementation changed during drafting")
        identity = store.install(spec, {"guideline": source}, producer_identity, tests)
        verification = run_tests(store, identity, root / "checks", native)
        result = {"asset": identity, "status": "candidate", "validation": verification}
    except (core.Invalid, ValueError, KeyError, TypeError) as error:
        result = {"status": "rejected", "reason": str(error),
                  "raw_completion_returned": (root / "raw-completion.json").is_file()}
    write_files(root, {"result.json": core.canonical(result)})
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("output", "cas", "source", "interface", "tests", "weights", "cli", "verify"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--threads", type=int, default=4)
    args = parser.parse_args()
    from model import LocalModel
    result = author(args.output, Store(args.cas), LocalModel(args.weights, "B", args.threads),
                    read(args.source), json.loads(read(args.interface)), json.loads(read(args.tests)),
                    Native(args.cli, args.verify))
    print(json.dumps(result, indent=2))
