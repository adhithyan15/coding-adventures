"""Literal alias grounding as an explicit CPU stage, independent of weights.

The neural reader owns spans, assertion state, subject and time. This stage
owns only canonical entity IDs and allowed relation types from a saved table.
No reference labels are accepted. Unknown/multiple entities are withheld.
"""
from __future__ import annotations

import re

import core
from .data import validate_catalog


def make_table(catalog: dict) -> dict:
    validate_catalog(catalog)
    entries, types = set(), {}
    for concept in catalog["concepts"]:
        value = concept["value"]
        types.setdefault(value, set()).add(concept["predicate"])
        entries.update((alias, value) for alias in concept["aliases"])
    table = {"version": 1, "status": "assistant_draft_unreviewed", "algorithm": "literal_alias_v1",
             "entries": [{"alias": a, "value": v} for a, v in sorted(entries)],
             "types": {v: sorted(predicates) for v, predicates in sorted(types.items())}}
    validate_table(table)
    return table


def validate_table(table: dict) -> None:
    if (not isinstance(table, dict) or set(table) != {"version", "status", "algorithm", "entries", "types"}
            or table["version"] != 1 or table["status"] != "assistant_draft_unreviewed"
            or table["algorithm"] != "literal_alias_v1"):
        raise core.Invalid("unsupported alias table/provenance")
    if not isinstance(table["entries"], list) or not 1 <= len(table["entries"]) <= 1024:
        raise core.Invalid("alias table exceeds entry budget")
    seen = set()
    for entry in table["entries"]:
        if not isinstance(entry, dict) or set(entry) != {"alias", "value"}:
            raise core.Invalid("invalid alias entry")
        core.text(entry["alias"], "alias", 100)
        if not isinstance(entry["value"], str) or not core.ATOM.fullmatch(entry["value"]):
            raise core.Invalid("invalid canonical value")
        key = (entry["alias"], entry["value"])
        if key in seen:
            raise core.Invalid("duplicate alias entry")
        seen.add(key)
    if not isinstance(table["types"], dict) or set(table["types"]) != {v for _, v in seen}:
        raise core.Invalid("alias relation types differ from values")
    for predicates in table["types"].values():
        if (not isinstance(predicates, list) or not 1 <= len(predicates) <= 8
                or any(not isinstance(p, str) or not core.ATOM.fullmatch(p) for p in predicates)
                or predicates != sorted(set(predicates))):
            raise core.Invalid("invalid allowed relation types")


def normalize(source: bytes, raw: dict, table: dict) -> tuple[dict, dict]:
    validate_table(table)
    if not 1 <= len(source) <= 2048:
        raise core.Invalid("alias grounding supports at most 2048 source bytes")
    validated = core.validate(source, raw)
    if raw["discards"]:
        raise core.Invalid("alias grounding cannot approve neural text discards")
    occupied = bytearray(len(source))
    patterns = [(re.compile(r"(?<!\w)" + re.escape(e["alias"]) + r"(?!\w)"), e["value"])
                for e in table["entries"]]
    result = {"items": [], "discards": []}
    resolutions, withheld = [], []
    total_matches = 0
    for original, item in zip(raw["items"], validated["items"], strict=True):
        span = item["span"]
        if any(occupied[span["start"]:span["end"]]):
            raise core.Invalid("normalizer requires nonoverlapping neural spans")
        occupied[span["start"]:span["end"]] = b"\1" * (span["end"] - span["start"])
        matches = []
        for pattern, value in patterns:
            for match in pattern.finditer(original["quote"]):
                matches.append((match.start(), match.end(), value))
                total_matches += 1
                if total_matches > 1024:
                    raise core.Invalid("alias match budget exceeded")
        # E.g. "amox allergy" is more specific than its nested "amox".
        # Two disjoint entities, or equal-length ambiguous aliases, stay open.
        matches = [m for m in matches if not any(n[0] <= m[0] and m[1] <= n[1]
                   and (n[0], n[1]) != (m[0], m[1]) for n in matches)]
        values = {m[2] for m in matches}
        if len(values) != 1:
            withheld.append({"span": span, "reason": "unknown alias" if not values else "ambiguous multiple entities"})
            continue
        value = next(iter(values))
        types = table["types"][value]
        if original["predicate"] in types:
            predicate = original["predicate"]
        elif len(types) == 1:
            predicate = types[0]
        else:
            withheld.append({"span": span, "reason": "ambiguous relation type", "value": value})
            continue
        evidence = []
        for start, end, _ in matches:
            quote = original["quote"][start:end]
            offset = span["start"] + len(original["quote"][:start].encode())
            evidence.append({"quote": quote, "start": offset, "end": offset + len(quote.encode()),
                             "snapshot": core.digest(source)})
        resolved = {**original, "predicate": predicate, "value": value}
        result["items"].append(resolved)
        resolutions.append({"span": span, "neural": {k: original[k] for k in ("predicate", "value")},
                            "grounded": {"predicate": predicate, "value": value}, "alias_evidence": evidence,
                            "changed": predicate != original["predicate"] or value != original["value"]})
    core.validate(source, result)
    return result, {"table_sha256": core.digest(core.canonical(table)), "resolutions": resolutions, "withheld": withheld,
                    "preserved": ["span", "kind", "polarity", "certainty", "subject", "time"],
                    "clinical_validation": False}
