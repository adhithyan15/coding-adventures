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
from .rulebook import RESERVED, compile_spec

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


def authoring_schema(base: dict, source: bytes | None = None):
    if (not isinstance(base, dict) or "rules" in base or not isinstance(base.get("signatures"), dict)
            or not 1 <= len(base["signatures"]) <= 128):
        raise core.Invalid("invalid author interface")
    name, arity = next(iter(base["signatures"].items()))
    if type(arity) is not int or not 1 <= arity <= 16:
        raise core.Invalid("invalid author interface arity")
    domain_map = base.get("relation_domains", {})
    if not isinstance(domain_map, dict):
        raise core.Invalid("invalid author interface domains")
    domain = domain_map.get(name)
    literals = ["schema"] * arity
    if isinstance(domain, list) and len(domain) == arity and all(isinstance(x, list) and x for x in domain):
        literals = [choices[0] for choices in domain]
    # Exercise the SAME interface validator before allocating a grammar. This
    # temporary structural marker is not clinical knowledge or training prose.
    compile_spec({**base, "rules": [{"head": {"predicate": name, "args": literals}, "when": [],
                                    "support": {"source": "schema", "quote": "schema", "occurrence": 0}}]},
                 {"schema": b"schema"})
    signatures = RESERVED | base["signatures"]
    vocabulary = base.get("vocabulary", {})
    domains = base.get("relation_domains", {})
    def relation_schema(names, head=False):
        alternatives = []
        for name in names:
            fields = (("subject", "predicate", "value", "polarity", "certainty", "time") if name == "finding"
                      else ("subject", "predicate", "value", "time") if name == "asked" else ())
            positions = []
            for index in range(signatures[name]):
                scoped = base.get("input_constraints", {}).get(name)
                if scoped is not None and scoped[index] is not None:
                    argument = {"type": "string", "enum": scoped[index]}
                elif name in domains:
                    choices = domains[name][index] + ([] if head else [f"$Arg{index}"])
                    argument = {"type": "string", "enum": choices}
                elif fields and vocabulary:
                    field = fields[index]
                    argument = {"type": "string", "enum": vocabulary[field] + ["$" + field.title()]}
                else:
                    # The compiler enforces atom/variable syntax. Avoid vendor
                    # regex-to-GBNF escapes at this native decoding boundary.
                    argument = {"type": "string"}
                positions.append(argument)
            alternatives.append({"type": "object", "properties": {"predicate": {"type": "string", "const": name},
                                 "args": {"type": "array", "prefixItems": positions, "items": False,
                                          "minItems": signatures[name], "maxItems": signatures[name]}},
                                 "required": ["predicate", "args"], "additionalProperties": False})
        return alternatives[0] if len(alternatives) == 1 else {"oneOf": alternatives}
    return {"type": "object", "properties": {"rules": {"type": "array", "minItems": 1, "maxItems": 16,
              "items": {"type": "object", "properties": {
                  "head": relation_schema(base["signatures"], head=True),
                  "when": {"type": "array", "maxItems": 8,
                           "items": relation_schema({name: arity for name, arity in signatures.items()
                                                     if name in base.get("inputs", ("finding", "asked"))})},
                  "support": {"type": "object", "properties": {"source": {"type": "string", "const": "guideline"},
                              "quote": ({"type": "string", "const": source.decode()} if source is not None else {"type": "string"}),
                              "occurrence": {"type": "integer", "const": 0}},
                              "required": ["source", "quote", "occurrence"], "additionalProperties": False}},
                  "required": ["head", "when", "support"], "additionalProperties": False}}},
              "required": ["rules"], "additionalProperties": False}


def draft(producer, source: bytes, base: dict, record_response=None) -> tuple[dict, str]:
    if len(source) > 4096 or len(core.canonical(base)) > 16384:
        raise core.Invalid("authoring request exceeds the local context budget")
    schema = authoring_schema(base, source)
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
                         "author_sha256": LOADED_AUTHOR_SHA256, "compiler": store.compiler,
                         "schema_sha256": core.digest(core.canonical(authoring_schema(base, source)))}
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
    from .limits import disable_core_dumps
    disable_core_dumps()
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
