"""Pure scope projection and question construction; no clinical inference in Python.

Only literal categorical results and current, certain patient assertions become
MYCIN observations. A denied categorical result is not its opposite. A boolean
finding has an explicitly declared negative value; absence is never defaulted.
"""
from __future__ import annotations

import core
from synthetic_reader.data import validate_catalog


def validate_catalog_bindings(catalog):
    validate_catalog(catalog)
    bindings = catalog.get("mycin_bindings")
    if not isinstance(bindings, dict) or set(bindings) != {c["value"] for c in catalog["concepts"]}:
        raise core.Invalid("MYCIN bindings differ from catalog")
    for binding in bindings.values():
        if set(binding) != {"field", "value", "mode", "negative_value"}:
            raise core.Invalid("invalid MYCIN binding fields")
        for key in ("field", "value"):
            if not isinstance(binding[key], str) or not core.ATOM.fullmatch(binding[key]):
                raise core.Invalid("unsafe MYCIN atom")
        if binding["mode"] not in {"categorical", "boolean", "request", "unavailable"}:
            raise core.Invalid("invalid MYCIN binding mode")
        if binding["negative_value"] is not None and (binding["mode"] != "boolean" or binding["negative_value"] != "absent"):
            raise core.Invalid("only explicit boolean absence is invertible")


def project(events, catalog):
    validate_catalog_bindings(catalog)
    fields, withheld, statuses = {}, [], {}
    for event in events:
        if event.get("replace_fields"):
            replacements = event["replace_fields"]
            if not isinstance(replacements, list) or len(replacements) != 1:
                raise core.Invalid("a correction must resolve exactly one finding")
            probe = project([{**event, "replace_fields": []}], catalog)
            field = replacements[0]
            if (field not in probe["accepted"] and probe["statuses"].get(field) not in {"unknown", "unavailable"}):
                raise core.Invalid("correction does not resolve the requested current patient finding")
        # Explicit corrections retire one field's older interpretations, keeping
        # every original event and unrelated field in the audit trail.
        for field in event.get("replace_fields", []):
            if not core.ATOM.fullmatch(field):
                raise core.Invalid("invalid replacement field")
            fields.pop(field, None)
            statuses.pop(field, None)
            withheld = [item for item in withheld if item["field"] != field]
        if event.get("status"):
            statuses[event["field"]] = event["status"]
        for item in event["interpretation"]["items"]:
            binding = catalog["mycin_bindings"].get(item["value"])
            reason = None
            if binding is None or item["predicate"] != "mycin_observation":
                reason = "outside MYCIN terminology"
            elif item["subject"] != "patient":
                reason = "not current patient scope"
            elif binding["mode"] == "request" or item["kind"] == "query":
                reason = "requested finding, not an observation"
            elif item["time"] != "current":
                reason = "not current patient scope"
            elif item["kind"] != "fact" or item["certainty"] != "certain":
                reason = "uncertain interpretation"
            elif binding["mode"] == "unavailable" and item["polarity"] == "affirmed":
                statuses[binding["field"]] = "unavailable"
                reason = "result unavailable; not a negative result"
            elif item["polarity"] == "denied" and binding["mode"] != "boolean":
                reason = "denied categorical assertion; opposite not established"
            if reason is not None:
                withheld.append({"event": event["id"], "field": binding["field"] if binding else None,
                                 "reason": reason, "item": item})
                continue
            value = binding["negative_value"] if item["polarity"] == "denied" else binding["value"]
            if value is None:
                raise core.Invalid("missing explicit negative value")
            fields.setdefault(binding["field"], {}).setdefault(value, []).append({"event": event["id"], "item": item})
            statuses.pop(binding["field"], None)
    accepted, conflicts = {}, {}
    for field, values in fields.items():
        if len(values) == 1:
            value = next(iter(values))
            accepted[field] = {"value": value, "evidence": values[value]}
        else:
            conflicts[field] = values
    return {"accepted": accepted, "conflicts": conflicts, "withheld": withheld, "statuses": statuses}


def typed_completion(source, field, value, catalog):
    """A typed answer is interpreted from its recorded question context, not an LLM."""
    validate_catalog_bindings(catalog)
    if source.decode().strip() != value:
        raise core.Invalid("typed answer must match its original source bytes")
    options = [(key, binding) for key, binding in catalog["mycin_bindings"].items()
               if binding["field"] == field and binding["mode"] in {"categorical", "boolean"}
               and (binding["value"] == value or binding["negative_value"] == value)]
    if not options:
        raise core.Invalid("answer value outside recorded question domain")
    key, binding = sorted(options, key=lambda p: (p[1]["value"] != value, p[0]))[0]
    quote = source.decode().strip()
    return {"items": [{"kind": "fact", "subject": "patient", "predicate": "mycin_observation", "value": key,
                       "polarity": "denied" if binding["negative_value"] == value else "affirmed",
                       "certainty": "certain", "time": "current", "quote": quote, "occurrence": 0}], "discards": []}


def effect(result):
    ranked = result.get("ranked", [])
    if not ranked:
        return {"leader": None, "margin": 0.0, "evidence": 0}
    leading = ranked[0]
    second = ranked[1]["posterior"] if len(ranked) > 1 else 0
    count = sum(step.get("kind") in {"contribution", "interaction", "predicate"} for step in leading.get("proof", []))
    return {"leader": leading["hypothesis"], "margin": leading["posterior"] - second, "evidence": count}


def questions(projection, domains, baseline, trials, roots):
    result = []
    initial = effect(baseline)
    for field, values in sorted(domains.items()):
        if field in projection["accepted"] or projection["statuses"].get(field) == "unavailable":
            continue
        outcomes = [{"value": value, **effect(trials[(field, value)]),
                     "program_sha256": trials[(field, value)]["program_sha256"]} for value in values]
        impact = max((abs(o["margin"] - initial["margin"]) for o in outcomes), default=0)
        flips = any(o["leader"] != initial["leader"] for o in outcomes)
        reason = "contradictory source values" if field in projection["conflicts"] else (
            "uncertain or requested finding" if any(w["field"] == field for w in projection["withheld"]) else "not reported")
        key = core.digest(core.canonical({"field": field, "roots": roots, "observations": projection["accepted"]}))
        result.append({"id": key, "field": field, "allowed_values": values,
                       "text": f"Is a {field.replace('_', ' ')} result available? Report a value, unknown, or unavailable.",
                       "reason": reason, "outcomes": outcomes, "maximum_margin_change": impact,
                       "can_change_model_leader": flips,
                       "policy": "counterfactual model sensitivity, not expected information gain or a clinical test order"})
    return sorted(result, key=lambda q: (q["reason"] != "contradictory source values", not q["can_change_model_leader"],
                                         -q["maximum_margin_change"], q["field"]))
