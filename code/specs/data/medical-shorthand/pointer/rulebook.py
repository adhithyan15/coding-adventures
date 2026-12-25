"""A bounded typed rulebook IR, with byte-grounded deterministic ADJ lowering.

This compiler knows nothing about antibiotics or medicine. The assets declare
their predicates. Positive Datalog over atoms is this version's deliberately
small executable interface; quantities, arithmetic and default negation require
a future typed extension, not arbitrary strings smuggled into a program.
"""
from __future__ import annotations

import re
from itertools import product

import core

VARIABLE = re.compile(r"\$[A-Z][A-Za-z0-9_]{0,39}\Z")
RESERVED = {"finding": 6, "asked": 4, "uninterpreted": 1, "needs_clarification": 5,
            "open_question": 4, "needs_review": 1}


def relation(value: object, signatures: dict, *, ground=False, prefix="", input_views=None) -> str:
    if not isinstance(value, dict) or set(value) != {"predicate", "args"}:
        raise core.Invalid("relation must contain predicate and args")
    name, args = value["predicate"], value["args"]
    if not isinstance(name, str) or name not in signatures or not isinstance(args, list) or len(args) != signatures[name]:
        raise core.Invalid("relation differs from declared signature")
    for term in args:
        if not isinstance(term, str) or not (core.ATOM.fullmatch(term) or (not ground and VARIABLE.fullmatch(term))):
            raise core.Invalid("only typed atoms and safe variables are supported")
    rendered = (input_views or {}).get(name, name if name in RESERVED else prefix + name)
    return rendered + "(" + ", ".join(args) + ")"


def interface_snapshot(spec: dict) -> bytes | None:
    if not spec.get("input_constraints"):
        return None
    return core.canonical({"interface": "filtered_rulebook_inputs_v1", "package": spec["name"],
                           "input_constraints": spec["input_constraints"]})


def normalized_sources(spec: dict, sources: dict[str, bytes]) -> dict[str, bytes]:
    result = dict(sources)
    snapshot = interface_snapshot(spec)
    if snapshot is not None:
        if "input_interface" in result and result["input_interface"] != snapshot:
            raise core.Invalid("input interface source differs from its declaration")
        result["input_interface"] = snapshot
    return result


def variables(value: dict) -> set[str]:
    return {x for x in value["args"] if VARIABLE.fullmatch(x)}


def compile_spec(spec: object, sources: dict[str, bytes]) -> bytes:
    expected = {"name", "specialty", "revision", "applicability", "signatures", "rules", "queries"}
    if not isinstance(spec, dict) or set(spec) - {"vocabulary", "relation_domains", "inputs", "input_constraints", "source_trust"} != expected:
        raise core.Invalid("unsupported rulebook specification")
    vocabulary = spec.get("vocabulary")
    if vocabulary is not None:
        from .contract import check_schema
        check_schema(vocabulary)
    for key in ("name", "specialty", "revision"):
        if not isinstance(spec[key], str) or not core.ATOM.fullmatch(spec[key]):
            raise core.Invalid(f"invalid rulebook {key}")
    # The first double underscore separates the package from its predicate.
    # Keeping it out of package names makes that boundary unambiguous. The
    # input__ prefix below belongs solely to compiler-generated filtered views.
    if "__" in spec["name"]:
        raise core.Invalid("package names cannot contain the namespace delimiter")
    applicability = spec["applicability"]
    if (not isinstance(applicability, dict) or set(applicability) != {"population", "jurisdiction", "source_date", "limitations"}
            or any(not isinstance(v, str) or not 1 <= len(v.encode()) <= 4096 for v in applicability.values())):
        raise core.Invalid("explicit applicability metadata is required")
    signatures = spec["signatures"]
    if not isinstance(signatures, dict) or not 1 <= len(signatures) <= 128:
        raise core.Invalid("invalid relation signatures")
    for name, arity in signatures.items():
        if (not isinstance(name, str) or not core.ATOM.fullmatch(name) or type(arity) is not int or not 1 <= arity <= 16
                or (name in RESERVED and RESERVED[name] != arity)):
            raise core.Invalid("invalid or conflicting signature")
        if name.startswith("input__"):
            raise core.Invalid("input view names are reserved for the compiler")
    signatures = RESERVED | signatures
    inputs = spec.get("inputs")
    if inputs is not None and (not isinstance(inputs, list) or not inputs or inputs != sorted(set(inputs))
                               or any(not isinstance(x, str) or x not in signatures for x in inputs)):
        raise core.Invalid("invalid declared input interface")
    if inputs is not None and not set(inputs) <= set(RESERVED):
        raise core.Invalid("cross-package derived inputs require a future explicit interface")
    domains = spec.get("relation_domains", {})
    if not isinstance(domains, dict) or not set(domains) <= set(signatures) - set(RESERVED):
        raise core.Invalid("invalid finite output domains")
    for name, positions in domains.items():
        if (not isinstance(positions, list) or len(positions) != signatures[name]
                or any(not isinstance(values, list) or not 1 <= len(values) <= 4096
                       or any(not isinstance(x, str) or not core.ATOM.fullmatch(x) for x in values)
                       or values != sorted(set(values)) for values in positions)):
            raise core.Invalid("invalid finite relation argument domain")
    prefix = spec["name"] + "__"
    if any(len(prefix + name) > 80 for name in signatures if name not in RESERVED):
        raise core.Invalid("namespaced relation exceeds atom limit")
    constraints = spec.get("input_constraints", {})
    if not isinstance(constraints, dict) or (constraints and (inputs is None or not set(constraints) <= set(inputs))):
        raise core.Invalid("input constraints must target declared input relations")
    views = {}
    expansions = {}
    total_expansions = 0
    for name, positions in constraints.items():
        if not isinstance(positions, list) or len(positions) != signatures[name]:
            raise core.Invalid("input constraint arity differs")
        count = 1
        for values in positions:
            if values is None:
                continue
            if (not isinstance(values, list) or not 1 <= len(values) <= 64
                    or any(not isinstance(x, str) or not core.ATOM.fullmatch(x) for x in values)
                    or values != sorted(set(values))):
                raise core.Invalid("invalid input argument domain")
            count *= len(values)
        if count > 256 or len(prefix + "input__" + name) > 80:
            raise core.Invalid("input view expansion exceeds its budget")
        total_expansions += count
        if total_expansions > 256:
            raise core.Invalid("combined input view expansion exceeds its budget")
        views[name] = prefix + "input__" + name
        expansions[name] = positions
    sources = normalized_sources(spec, sources)
    if (not isinstance(sources, dict) or not 1 <= len(sources) <= 32
            or any(not core.ATOM.fullmatch(name) or not isinstance(raw, bytes) or not 1 <= len(raw) <= core.MAX_NOTE
                   for name, raw in sources.items())):
        raise core.Invalid("invalid source asset")
    for raw in sources.values():
        raw.decode()
    # A quote can be exact while its author is an unverified model. Preserve
    # legacy specifications, but let model-authored assets explicitly retain
    # inferred provenance instead of dressing generated claims as guidelines.
    source_trust = spec.get("source_trust", {})
    if (not isinstance(source_trust, dict) or not set(source_trust) <= set(sources)
            or any(value not in ("inferred", "authoritative") for value in source_trust.values())):
        raise core.Invalid("invalid per-source provenance trust")
    rules, queries = spec["rules"], spec["queries"]
    if not isinstance(rules, list) or not 1 <= len(rules) <= 256 or not isinstance(queries, list) or not 1 <= len(queries) <= 32:
        raise core.Invalid("bounded rules and queries are required")
    lines = []
    byte_count = 0
    def add(line):
        nonlocal byte_count
        byte_count += len(line.encode()) + 1
        if byte_count > 4 * 1024 * 1024:
            raise core.Invalid("compiled rulebook exceeds its byte budget")
        lines.append(line)
    if views:
        snapshot = sources["input_interface"]
        citation = core.citation(core.anchor(snapshot, snapshot.decode(), 0), spec["name"] + ":input_interface", "authoritative")
        for name, positions in expansions.items():
            choices = [values if values is not None else [f"$Slot{index}"] for index, values in enumerate(positions)]
            for args in product(*choices):
                head = views[name] + "(" + ", ".join(args) + ")"
                premise = relation({"predicate": name, "args": list(args)}, signatures)
                add(f"rule {{ head: {head}\n    when: {premise}\n    {citation}\n}}")
    for rule in rules:
        if not isinstance(rule, dict) or set(rule) != {"head", "when", "support"}:
            raise core.Invalid("rule needs head, when and support")
        head = relation(rule["head"], signatures, prefix=prefix)
        if rule["head"]["predicate"] in RESERVED:
            raise core.Invalid("assets cannot manufacture case findings or override workflow predicates")
        if inputs is not None and rule["head"]["predicate"] in inputs:
            raise core.Invalid("rulebook cannot overwrite its declared inputs")
        if rule["head"]["predicate"] in domains:
            if any(value not in choices for value, choices in zip(rule["head"]["args"], domains[rule["head"]["predicate"]], strict=True)):
                raise core.Invalid("finite-domain heads require declared literal outputs")
        body = rule["when"]
        if not isinstance(body, list) or len(body) > 8:
            raise core.Invalid("rule body exceeds positive-Datalog interface")
        terms = [relation(term, signatures, prefix=prefix, input_views=views) for term in body]
        if inputs is not None and any(term["predicate"] not in inputs for term in body):
            raise core.Invalid("rule body exceeds its declared input interface")
        if vocabulary is not None:
            for term in body:
                fields = (("subject", "predicate", "value", "polarity", "certainty", "time") if term["predicate"] == "finding"
                          else ("subject", "predicate", "value", "time") if term["predicate"] == "asked" else ())
                for field, value in zip(fields, term["args"]):
                    if not VARIABLE.fullmatch(value) and value not in vocabulary[field]:
                        raise core.Invalid("rule finding term is outside the shared reader vocabulary")
        bound = set().union(*(variables(term) for term in body))
        if not variables(rule["head"]) <= bound:
            raise core.Invalid("unbound rule head variable")
        support = rule["support"]
        if (not isinstance(support, dict) or set(support) != {"source", "quote", "occurrence"}
                or support["source"] not in sources):
            raise core.Invalid("rule source is absent")
        span = core.anchor(sources[support["source"]], support["quote"], support["occurrence"])
        citation = core.citation(span, spec["name"] + ":" + support["source"], source_trust.get(support["source"], "authoritative"))
        if terms:
            add(f"rule {{ head: {head}\n    when: {', '.join(terms)}\n    {citation}\n}}")
        else:
            if variables(rule["head"]):
                raise core.Invalid("ground rulebook fact required")
            add(f"relate {head}\n    {citation}")
    for query in queries:
        add("? " + relation(query, signatures, prefix=prefix))
    return ("\n".join(lines) + "\n").encode()


def program(spec: dict, sources: dict[str, bytes], interpreted: dict) -> bytes:
    # Case interpretation is always validated by the caller against its source.
    # The core adds both explicit gaps and questions with no inferred polarity.
    return core.emit(interpreted) + compile_spec(spec, sources)


def compiler_pair(source: bytes, completion: dict, spec: dict, sources: dict[str, bytes]) -> dict:
    interpreted = core.validate(source, completion)
    return {"input": interpreted, "rulebook_spec_sha256": core.digest(core.canonical(spec)),
            "output_adj": program(spec, sources, interpreted).decode(),
            "producer": "deterministic_typed_compiler", "clinical_validation": "not_established"}
