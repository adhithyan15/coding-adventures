#!/usr/bin/env python3
"""Check the Board VM device API contract fixture (BVM26, item K1).

The idea
========

``api.json`` is a list, written as data, of what a program in any of the five
languages (Python, Ruby, Elixir, Lua, AWK) may say to a device: which options a
device takes, which channels it reports, which errors exist, what a schedule
tick looks like.  Every language package will be tested against that one file,
so a mistake in it is a mistake in five places.  This program is the gate.

It checks three things, in order, like three sieves of finer mesh:

1. **Shape** - does the file match ``api.schema.json``?  Is every key spelled
   right and every value the right type?
2. **Meaning** - the rules a schema cannot say.  "Every number has a unit",
   "every actuator must be told its load, and there is no default", and so on.
   Each rule is one small function below, named ``I01`` to ``I23``.
3. **The spec** - do the error kinds, operators, kinds, drivers, tick fields,
   channels, options, limits, units, state shapes, requirements, what each
   operation raises and the refusals agree with the tables in
   ``code/specs/BVM26-device-abstractions.md``?
4. **The protocols underneath** - does every session error kind of BVM04h and
   every board error code of BVM01 have a meaning here?  Those two lists are
   read from their own specs, so a kind or code added there fails this check
   until the contract says what it means.

Failing closed
==============

A checker that skips what it does not understand says "pass" about things it
never looked at.  So everything unknown here is a *problem*: a schema keyword
this file does not implement, a duplicated JSON key, a spec table that cannot
be found, a rule that crashes on a malformed document.

Host services
=============

The functions take *text*, not paths.  Only ``main`` reads files, through a
``read_text`` function handed to it, and only the ``__main__`` block supplies
the real one.

Run it::

    python3 check_api.py
"""

from __future__ import annotations

import functools
import json
import math
import re
import sys
import unicodedata
from collections.abc import Callable, Iterator
from pathlib import Path

# ---------------------------------------------------------------------------
# Reading JSON strictly
# ---------------------------------------------------------------------------
# Python's ``json`` keeps the *last* of two identical keys and throws the first
# away without a word.  A second ``"load"`` could quietly replace a first one,
# so duplicates are errors here.  ``NaN`` is not JSON at all and is refused too.


def _no_duplicates(pairs: list[tuple[str, object]]) -> dict[str, object]:
    out: dict[str, object] = {}
    for key, value in pairs:
        if key in out:
            raise ValueError(f"duplicate key {key!r}")
        out[key] = value
    return out


def _no_constants(word: str) -> object:
    raise ValueError(f"{word} is not JSON")


def _finite(text: str) -> float:
    """A JSON number with a fraction or exponent, refused when it overflows.

    ``1e999`` is valid JSON, and Python reads it as infinity.  No value in
    this fixture is infinite, and a comparison against infinity is always
    true or always false, so it is refused rather than compared.
    """
    value = float(text)
    if not math.isfinite(value):
        raise ValueError(f"{text} is not a finite number")
    return value


# The fixture and its schema nest about ten deep.  The limit is stated here
# because interpreters disagree: some parsers recurse and give up near a
# thousand levels, others (Python 3.14) do not give up at all.
MAX_DEPTH = 800


def _too_deep(text: str) -> bool:
    """Whether brackets outside strings nest more than ``MAX_DEPTH`` deep."""
    depth = 0
    in_string = escaped = False
    for char in text:
        if in_string:
            if escaped:
                escaped = False
            elif char == "\\":
                escaped = True
            elif char == '"':
                in_string = False
        elif char == '"':
            in_string = True
        elif char in "[{":
            depth += 1
            if depth > MAX_DEPTH:
                return True
        elif char in "]}":
            depth -= 1
    return False


def load_json(text: str) -> object:
    """Parse ``text``; raise ``ValueError`` on anything ambiguous.

    Text nested so deeply that the parser runs out of stack is refused the
    same way: ``RecursionError`` is not a ``ValueError``, and letting it
    escape would turn a hostile file into a crash instead of a "no".
    """
    if _too_deep(text):
        raise ValueError("nested too deeply to read")
    try:
        return json.loads(
            text,
            object_pairs_hook=_no_duplicates,
            parse_constant=_no_constants,
            parse_float=_finite,
        )
    except RecursionError:
        raise ValueError("nested too deeply to read") from None


# ---------------------------------------------------------------------------
# A small JSON Schema validator
# ---------------------------------------------------------------------------
# The standard library has none, so this implements exactly the keywords the
# schema uses.  ``KEYWORDS`` is the whole list: ``schema_problems`` walks every
# subschema first and rejects any keyword outside it, so a rule can never be
# written into the schema and silently ignored.

_ANNOTATIONS = {"$schema", "$id", "title", "description", "$defs"}
KEYWORDS = _ANNOTATIONS | {
    "$ref", "type", "const", "enum", "pattern", "minLength", "minimum",
    "items", "minItems", "required", "properties", "additionalProperties",
    "anyOf",
}  # fmt: skip


def schema_problems(schema: object, where: str = "#") -> list[str]:
    """Every keyword, anywhere in ``schema``, must be one we implement."""
    if not isinstance(schema, dict):
        return [f"schema {where}: a subschema must be an object"]
    problems = [
        f"schema {where}: unsupported keyword {key!r}"
        for key in schema
        if key not in KEYWORDS
    ]
    for key in ("properties", "$defs"):
        for name, sub in schema.get(key, {}).items():
            problems += schema_problems(sub, f"{where}/{key}/{name}")
    if "items" in schema:
        problems += schema_problems(schema["items"], f"{where}/items")
    for index, sub in enumerate(schema.get("anyOf", [])):
        problems += schema_problems(sub, f"{where}/anyOf/{index}")
    if schema.get("additionalProperties", False) is not False:
        problems.append(f"schema {where}: additionalProperties may only be false")
    return problems


def _is_type(value: object, kind: str) -> bool:
    # In Python ``True`` is an ``int``; in JSON it is not a number.
    if kind == "integer":
        return isinstance(value, int) and not isinstance(value, bool)
    types = {"object": dict, "array": list, "string": str, "boolean": bool}
    if kind == "null":
        return value is None
    return isinstance(value, types[kind])


def _same(a: object, b: object) -> bool:
    """Equality that does not think ``True == 1``."""
    return type(a) is type(b) and a == b


def validate(value: object, schema: dict, root: dict, path: str = "$") -> list[str]:
    """Return the ways ``value`` fails ``schema`` (``[]`` means it passes)."""
    problems: list[str] = []
    if "$ref" in schema:
        # Only local references of the form #/$defs/<name> are used.
        target = root["$defs"][schema["$ref"].removeprefix("#/$defs/")]
        problems += validate(value, target, root, path)
    if "type" in schema and not _is_type(value, schema["type"]):
        return problems + [f"{path}: expected {schema['type']}"]
    if "const" in schema and not _same(value, schema["const"]):
        problems.append(f"{path}: must be {schema['const']!r}")
    if "enum" in schema and not any(_same(value, v) for v in schema["enum"]):
        problems.append(f"{path}: {value!r} is not one of {schema['enum']}")
    if "anyOf" in schema and all(
        validate(value, sub, root, path) for sub in schema["anyOf"]
    ):
        problems.append(f"{path}: matches none of the allowed forms")
    if isinstance(value, str):
        if "pattern" in schema and not re.search(schema["pattern"], value):
            problems.append(f"{path}: {value!r} does not match {schema['pattern']}")
        if len(value) < schema.get("minLength", 0):
            problems.append(f"{path}: too short")
    if _is_type(value, "integer") and value < schema.get("minimum", value):
        problems.append(f"{path}: below {schema['minimum']}")
    if isinstance(value, list):
        if len(value) < schema.get("minItems", 0):
            problems.append(f"{path}: needs at least {schema['minItems']} items")
        if "items" in schema:
            for index, item in enumerate(value):
                problems += validate(item, schema["items"], root, f"{path}[{index}]")
    if isinstance(value, dict):
        known = schema.get("properties", {})
        problems += [
            f"{path}: missing {name!r}"
            for name in schema.get("required", [])
            if name not in value
        ]
        for name, item in value.items():
            if name in known:
                problems += validate(item, known[name], root, f"{path}.{name}")
            elif schema.get("additionalProperties") is False:
                problems.append(f"{path}: unknown key {name!r}")
    return problems


# ---------------------------------------------------------------------------
# Meaning: the invariants
# ---------------------------------------------------------------------------
# Each takes the whole document and yields a sentence per violation.  They run
# only after the shape check has passed, so they may index freely.

NUMERIC = {"integer", "decimal", "count", "periods"}

# A name's ending announces its unit, so the two must agree.
SUFFIX_UNITS = {
    "_ms": "ms", "_mv": "mV", "_c": "degC", "_g": "g",
    "_permille": "permille", "_dps": "dps", "_hz": "Hz",
    "_pa": "Pa", "_rh": "percentRH", "_raw": "raw",
}  # fmt: skip

# Keys whose value is the name of an error kind.
ERROR_REFS = {
    "error", "refusal", "poll_gave_up", "over_cap", "too_long", "disallowed",
    "over_limit", "bound_refused", "other_transaction",
    "refused_when_actuator_claimed", "on_gpio_handle", "on_actuator",
    "count_omitted", "no_names", "unknown_name", "actuator_scheduled",
    "missing_channel", "same_names", "wrong_suffix", "bool_channel",
    "unlisted_channel", "other_unit_or_scale", "forever_in_foreground",
    "before_open", "after_close", "then", "reset_fails", "session_kinds_are",
    "board_codes_are", "number_exhausted", "not_a_boolean",
}  # fmt: skip

# Keys whose value is a *list* of error kinds.
ERROR_LISTS = {"raises", "retried", "errors", "exchange_raises"}

# How a device option may be required: always, or on one of two named
# conditions.  "Optional" is not on the list: an option changes a number, so
# it is never left to a default.
REQUIRED_WORDS = {
    "yes": True,
    "on a PWM handle": "on_pwm_handle",
    "unless the board's table gives it": "unless_board_table",
}


def walk(value: object, path: str = "$") -> Iterator[tuple[str, dict]]:
    """Yield every object in the document with its path."""
    if isinstance(value, dict):
        yield path, value
        for key, item in value.items():
            yield from walk(item, f"{path}.{key}")
    elif isinstance(value, list):
        for index, item in enumerate(value):
            yield from walk(item, f"{path}[{index}]")


def _named(items: list[dict], name: str) -> dict | None:
    return next((item for item in items if item["name"] == name), None)


def i01_unique_names(doc: dict) -> Iterator[str]:
    """No list may hold two entries with the same name (or id)."""
    for path, obj in walk(doc):
        for key, items in obj.items():
            if not isinstance(items, list):
                continue
            seen: set[str] = set()
            for item in items:
                if isinstance(item, dict):
                    label = item.get("name", item.get("id"))
                    if label is None:
                        continue
                    if label in seen:
                        yield f"{path}.{key}: {label!r} appears twice"
                    seen.add(label)


def i02_open_items(doc: dict) -> Iterator[str]:
    """An ``open`` mark must point at a listed question, and none is orphaned.

    ``open`` is how the fixture says "the spec does not say".  Without this
    rule it could become a way to leave a hole nobody is tracking.
    """
    listed = {item["id"] for item in doc["open_items"]}
    used: set[str] = set()
    for path, obj in walk(doc):
        if "open" in obj:
            used.add(obj["open"])
            if obj["open"] not in listed:
                yield f"{path}: unknown open item {obj['open']!r}"
    for item in sorted(listed - used):
        yield f"$.open_items: {item!r} is referenced nowhere"


def i03_units(doc: dict) -> Iterator[str]:
    """Every number has a unit (or a tracked question about it)."""
    declared = {unit["name"] for unit in doc["units"]}
    for path, obj in walk(doc):
        unit = obj.get("unit")
        # A channel is recognised by its ``scale``: it is a number too.
        if (obj.get("type") in NUMERIC or "scale" in obj) and unit is None:
            yield f"{path}: a number without a unit"
        if isinstance(unit, str):
            if unit not in declared:
                yield f"{path}: unit {unit!r} is not declared"
            name = obj.get("name", "")
            for suffix, wanted in SUFFIX_UNITS.items():
                if name.endswith(suffix) and unit != wanted:
                    yield f"{path}: {name!r} must be in {wanted}, not {unit}"


def i04_units_used(doc: dict) -> Iterator[str]:
    """A declared unit that nothing uses is a typo waiting to happen."""
    used = {obj["unit"] for _, obj in walk(doc) if isinstance(obj.get("unit"), str)}
    for unit in doc["units"]:
        if unit["name"] not in used:
            yield f"$.units: {unit['name']!r} is never used"


def i05_scales(doc: dict) -> Iterator[str]:
    """A channel's scale is a power of ten (BVM26, threshold bounds)."""
    for path, obj in walk(doc):
        scale = obj.get("scale")
        if isinstance(scale, int) and not re.fullmatch(r"10*", str(scale)):
            yield f"{path}: scale {scale} is not a power of ten"


def i06_ranges(doc: dict) -> Iterator[str]:
    """Every input has limits: out of range is refused, not clamped.

    A number has a ``range``; a run of bytes has a ``length``.
    """
    for path, obj in walk(doc):
        is_input = "required" in obj or ".args[" in path
        if is_input and obj.get("type") in NUMERIC and "range" not in obj:
            yield f"{path}: a numeric input without a range"
        if is_input and obj.get("type") == "bytes" and "length" not in obj:
            yield f"{path}: a bytes input without a length"
        for key in ("range", "length"):
            limits = obj.get(key, {})
            if "min" in limits and limits["min"] > limits["max"]:
                yield f"{path}: {key} is empty"


def i07_load(doc: dict) -> Iterator[str]:
    """Every actuator declares ``load``; there is no default."""
    classes = {
        c["name"]: (c["requires_feature"], c["requires_port"])
        for c in doc["actuator"]["load_classes"]
    }
    if classes != {
        "indicator": (None, None),
        "power": ("link_loss_release", doc["actuator"]["open_without_glitch"]),
    }:
        yield "$.actuator.load_classes: must be indicator, and power gated twice"
    for device in doc["devices"]:
        if device["role"] != "actuator":
            continue
        where = f"device {device['name']}"
        load = _named(device["options"], "load")
        if load is None:
            yield f"{where}: an actuator without a load option"
            continue
        if load.get("required") is not True:
            yield f"{where}: load must be required"
        if "default" in load:
            yield f"{where}: load must have no default"
        if load.get("range") != {"values": ["indicator", "power"]}:
            yield f"{where}: load must be indicator or power"


def i08_actuators(doc: dict) -> Iterator[str]:
    """Only actuators can be driven, and ``led`` is one.

    Without this a device could dodge the ``load`` rule by calling itself a
    sensor while still offering ``set``.
    """
    led = _named(doc["devices"], "led")
    if led is None or led["role"] != "actuator":
        yield "device led must exist and be an actuator"
    for device in doc["devices"]:
        drives = _named(device["methods"], "set") is not None
        loaded = _named(device["options"], "load") is not None
        if device["role"] != "actuator" and (drives or loaded):
            yield f"device {device['name']}: set or load on a non-actuator"
        if device["role"] == "actuator" and not drives:
            yield f"device {device['name']}: an actuator without set"


def i09_defaults_and_safe(doc: dict) -> Iterator[str]:
    """A default belongs only to an optional input; actuators declare ``safe``."""
    for path, obj in walk(doc):
        if "default" in obj:
            if obj.get("required") is not False:
                yield f"{path}: a default on an input that is not optional"
            limits = obj.get("range", {})
            values = limits.get("values", limits.get("one_of"))
            if values is not None and obj["default"] not in values:
                yield f"{path}: the default is not an allowed value"
            if "min" in limits and not (
                limits["min"] <= obj["default"] <= limits["max"]
            ):
                yield f"{path}: the default is outside the range"
    for device in doc["devices"]:
        if device["role"] == "actuator":
            safe = _named(device["options"], "safe")
            if safe is None or safe.get("required") is not True:
                yield f"device {device['name']}: safe state must be required"
            elif safe.get("range") != {"values": ["off", "on"]}:
                yield f"device {device['name']}: safe must be off or on"


STATE_FIELDS = {
    "driven": ["value", "confirmed_ms", "age_ms"],
    "unknown": ["confirmed_ms", "age_ms"],
    "not_driven": ["confirmed_ms", "age_ms"],
}


def i10_state_shape(doc: dict) -> Iterator[str]:
    """State is never a bare value: every variant says when it was confirmed.

    ``driven(value, confirmed_ms, age_ms)``, ``unknown(confirmed_ms, age_ms)``
    and ``not_driven(confirmed_ms, age_ms)``.  Only ``driven`` has a value, and
    it is a boolean for every actuator, a dimmed one included.
    """
    variants = {
        v["name"]: [f["name"] for f in v["fields"]]
        for v in doc["actuator"]["state"]["variants"]
    }
    if set(variants) != set(STATE_FIELDS):
        yield "$.actuator.state: variants must be driven, unknown, not_driven"
    for name, fields in STATE_FIELDS.items():
        if variants.get(name) != fields:
            yield f"$.actuator.state.{name}: fields must be {fields}"
    for variant in doc["actuator"]["state"]["variants"]:
        for field in variant["fields"]:
            if field["name"] == "value" and field["type"] != "boolean":
                yield "$.actuator.state: a state value must be a boolean"
    # AWK keeps fields in one flat table, so a value left by an earlier
    # ``driven`` would still be there.  It must be cleared for exactly the
    # variants that have no value.
    valueless = sorted(
        name for name, fields in variants.items() if "value" not in fields
    )
    if sorted(doc["actuator"]["state"]["awk_value_cleared_for"]) != valueless:
        yield "$.actuator.state: AWK must clear the value for the variants without one"
    for device in doc["devices"]:
        if device["role"] == "actuator":
            properties = {p["name"]: p["type"] for p in device.get("properties", [])}
            if properties.get("state") != "actuator_state":
                yield f"device {device['name']}: state must be an actuator_state"
            if "last_commanded" not in properties:
                yield f"device {device['name']}: last_commanded is missing"


def i11_references(doc: dict) -> Iterator[str]:
    """Handles, kinds, channels and rule devices all point at real things."""
    handles = {h["name"] for h in doc["handles"]}
    kinds = {k["name"]: k["channels"] for k in doc["kinds"]}
    if doc["bus"]["transaction"]["on"] not in handles:
        yield "$.bus.transaction.on: unknown handle"
    units: dict[str, set[str]] = {}
    for device in doc["devices"]:
        channels = {c["name"]: c for c in device["channels"]}
        for handle in device["handles"]:
            if handle not in handles:
                yield f"device {device['name']}: unknown handle {handle!r}"
        for kind in device["kinds"]:
            if kind not in kinds:
                yield f"device {device['name']}: unknown kind {kind!r}"
            for channel in kinds.get(kind, []):
                if channel not in channels:
                    yield f"device {device['name']}: {kind} needs {channel!r}"
        for name, channel in channels.items():
            if isinstance(channel["unit"], str):
                units.setdefault(name, set()).add(channel["unit"])
    for name, found in units.items():
        if len(found) > 1:
            yield f"channel {name!r} has two units: {sorted(found)}"
    for accessor in doc["reading"]["accessors"]:
        if units.get(accessor["channel"]) != {accessor["unit"]}:
            yield f"accessor {accessor['name']!r} disagrees with its channel"
    for path, obj in walk(doc["rules"], "$.rules"):
        if "device" in obj:
            device = _named(doc["devices"], obj["device"])
            if device is None:
                yield f"{path}: unknown device {obj['device']!r}"
                continue
            if obj["name"] == "output" and device["role"] != "actuator":
                yield f"{path}: a rule output must be an actuator"
            if obj.get("handle", device["handles"][0]) not in device["handles"]:
                yield f"{path}: {obj['device']} has no handle {obj['handle']!r}"
    yield from _excluded_kinds(doc)


def _excluded_kinds(doc: dict) -> Iterator[str]:
    """A kind a device must not be: a real kind, and not one it also is."""
    known = {kind["name"] for kind in doc["kinds"]}
    for device in doc["devices"]:
        for kind in device.get("not_kinds", []):
            if kind not in known:
                yield f"device {device['name']}: unknown excluded kind {kind!r}"
            if kind in device["kinds"]:
                yield f"device {device['name']}: is and must not be a {kind}"


def i12_errors(doc: dict) -> Iterator[str]:
    """Error kinds are unambiguous and every mention of one exists."""
    kinds = doc["errors"]["kinds"]
    names = {kind["name"] for kind in kinds}
    owners: dict[str, str] = {}
    for kind in kinds:
        for source in kind["session_kinds"]:
            if source in owners:
                yield f"session kind {source!r}: {owners[source]} and {kind['name']}"
            owners[source] = kind["name"]
    if "board" in owners:
        # ``board`` is not one thing: it is split by code, in board_codes.
        yield f"session kind 'board' belongs to the code table, not {owners['board']}"
    seen: dict[int, dict[str, str]] = {}
    for row in doc["errors"]["board_codes"]:
        # One row for each (code, answer).  A row for ``upload`` or ``run``
        # overrides the code's ``any`` row, so it must say something else.
        answers = seen.setdefault(row["code"], {})
        if row["answer_to"] in answers:
            yield f"board code {row['code']:#06x} has overlapping rows"
        answers[row["answer_to"]] = row["kind"]
        if row["kind"] not in names:
            yield f"board code {row['code']:#06x}: unknown error {row['kind']!r}"
    for code, answers in seen.items():
        specific = [kind for answer, kind in answers.items() if answer != "any"]
        if answers.get("any") in specific:
            yield f"board code {code:#06x}: a specific row repeats the any row"
    yield from _answers_and_statuses(doc, names, seen)
    if doc["errors"]["board_code_default"] not in names:
        yield "$.errors.board_code_default: unknown error"
    internal = _named(kinds, "internal")
    if internal is None or internal["effect"] != "unknown":
        yield "internal must exist with effect unknown: a defect proves nothing"
    yield from _after(doc, internal or {})
    fields = {field["name"] for field in doc["errors"]["fields"]}
    for name in doc["errors"]["always_present"]:
        if name not in fields:
            yield f"$.errors.always_present: {name!r} is not a field"
    for path, obj in walk(doc):
        for key, value in obj.items():
            if key in ERROR_LISTS and isinstance(value, list):
                refs = value
            elif key in ERROR_REFS and isinstance(value, str):
                refs = [value]
            else:
                continue
            for ref in refs:
                if ref not in names:
                    yield f"{path}.{key}: unknown error {ref!r}"


def _answers_and_statuses(
    doc: dict, names: set[str], codes: dict[int, dict[str, str]]
) -> Iterator[str]:
    """Answer classes, run statuses, and the raw-authority exception.

    ``any`` must contain the other two classes, or "overrides" would mean
    nothing.  A run has exactly one good status.  A status that maps to
    ``board_refused`` says the board released everything, so the actuators
    must be marked not driven (``after_fault``).  Raw authority may only
    excuse what would otherwise be the library's own defect.
    """
    errors = doc["errors"]
    classes = {entry["name"]: entry["requests"] for entry in errors["answers"]}
    if sorted(classes) != ["any", "run", "upload"] or len(errors["answers"]) != 3:
        yield "$.errors.answers: exactly upload, run and any"
    for name, requests in classes.items():
        if len(requests) != len(set(requests)):
            yield f"$.errors.answers: {name} lists a request twice"
        if not set(requests) <= set(classes.get("any", [])):
            yield f"$.errors.answers: {name} has a request that any lacks"
    if set(classes.get("upload", [])) & set(classes.get("run", [])):
        yield "$.errors.answers: a request is both an upload and a run"
    good = [row["status"] for row in errors["run_statuses"] if row["outcome"] == "ok"]
    if good != ["halted"]:
        yield "$.errors.run_statuses: halted is the one good status"
    values = [row["value"] for row in errors["run_statuses"]]
    if len(values) != len(set(values)):
        yield "$.errors.run_statuses: a value is listed twice"
    for row in errors["run_statuses"]:
        where = f"run status {row['status']}"
        if row["outcome"] != "ok" and row["outcome"] not in names:
            yield f"{where}: unknown error {row['outcome']!r}"
        if (row["outcome"] == "board_refused") != row.get("after_fault", False):
            yield f"{where}: after-fault handling goes with board_refused, only"
    raw = errors["raw_authority"]
    internal = _named(errors["kinds"], "internal") or {"session_kinds": []}
    for kind in raw["session_kinds"]:
        if kind not in internal["session_kinds"]:
            yield f"raw authority: {kind!r} is not one of internal's session kinds"
    for code in raw["board_codes"]:
        if "internal" not in codes.get(code, {}).values():
            yield f"raw authority: board code {code:#06x} is never internal"


def _after(doc: dict, internal: dict) -> Iterator[str]:
    """What follows the kinds that end a board's work.

    The dangerous case is ``internal``: the handles close, so the user reads
    "nothing of mine is driven", while a kept output may still be on.  So a
    kind that closes the handles of a board it can still talk to must send
    ``RESET_VM`` first, and any reset that fails makes the board unsafe.
    Only ``link`` sends nothing: it has nothing to send on.
    """
    rows = doc["errors"]["after"]
    names = [row["kind"] for row in rows]
    if len(names) != len(set(names)):
        yield "$.errors.after: a kind is listed twice"
    for row in rows:
        where = f"after {row['kind']}"
        if row["kind"] not in {kind["name"] for kind in doc["errors"]["kinds"]}:
            yield f"{where}: unknown error"
        resets = row["sends"] == "RESET_VM"
        if resets != (row["kind"] != "link"):
            yield f"{where}: only link sends nothing, and link cannot send"
        if resets != ("reset_fails" in row):
            yield f"{where}: says what a failed reset means exactly when it resets"
    for name in ("board_fault", "internal", "link"):
        if name not in names:
            yield f"$.errors.after: {name} is missing"
    row = _named([{**r, "name": r["kind"]} for r in rows], "internal") or {}
    if (
        internal.get("then") != row.get("handles_then")
        or row.get("sends") != "RESET_VM"
    ):
        yield "internal must send RESET_VM and then close the handles"
    reset = _named(doc["errors"]["fields"], "reset") or {}
    if reset.get("range") != {"values": ["ok", "failed"]}:
        yield "$.errors.fields: reset reports ok or failed"


def i13_policies(doc: dict) -> Iterator[str]:
    """``on_error``: plain ``skip`` never with an actuator."""
    policy = doc["system"]["on_error"]
    option = _named(doc["system"]["options"], "on_error")
    if policy["without_actuator"] != ["stop", "skip"]:
        yield "$.system.on_error.without_actuator: must be stop, skip"
    if policy["with_actuator"] != ["stop", "skip_and_restore", "skip_and_safe"]:
        yield "$.system.on_error.with_actuator: wrong policies"
    both = set(policy["without_actuator"]) | set(policy["with_actuator"])
    if option is None or option.get("default") != "stop":
        yield "$.system.options: on_error must default to stop"
    elif set(option.get("range", {}).get("values", [])) != both:
        yield "$.system.options: on_error values disagree with the policies"


def i14_schedule(doc: dict) -> Iterator[str]:
    """``schedule`` and ``every`` exist and yield ticks."""
    methods = doc["system"]["methods"]
    wanted = {
        "schedule": ["periods", "count"],
        "every": ["period_ms", "names", "count"],
    }
    for name, args in wanted.items():
        method = _named(methods, name)
        if method is None or method.get("returns") != "tick":
            yield f"$.system.methods: {name} must exist and return a tick"
        elif [a["name"] for a in method["args"]] != args:
            yield f"$.system.methods.{name}: arguments must be {args}"
        elif not all(a.get("required") is True for a in method["args"]):
            yield f"$.system.methods.{name}: every argument is required"


def _span(obj: dict) -> tuple[int, int] | None:
    limits = obj.get("range", {})
    return (limits["min"], limits["max"]) if "min" in limits else None


def i15_channels(doc: dict) -> Iterator[str]:
    """Every channel declares its scale and range, and means one thing.

    A Reading is ``(integer, unit, scale)``.  The same channel name must give
    the same unit *and* scale from every part, or swapping a part would move a
    decimal point silently.  The integer must fit 32 signed bits, so it is
    exact in Lua and AWK.  Each channel has exactly one typed accessor, named
    by the unit's suffix.
    """
    suffixes: dict[str, str | None] = {}
    seen_suffixes: set[str] = set()
    for unit in doc["units"]:
        suffix = unit["suffix"]
        suffixes[unit["name"]] = suffix
        if suffix is None:
            continue
        if suffix in seen_suffixes:
            yield f"$.units: suffix {suffix!r} is used twice"
        seen_suffixes.add(suffix)
        if SUFFIX_UNITS.get(suffix) != unit["name"]:
            yield f"$.units: suffix {suffix!r} is not {unit['name']}'s in the checker"
    limit = 2 ** (doc["reading"]["integer_bits"] - 1)
    scales: dict[str, set[object]] = {}
    wanted: dict[str, str] = {}
    for device in doc["devices"]:
        for channel in device["channels"]:
            where = f"device {device['name']}: channel {channel['name']!r}"
            unit, scale, span = channel["unit"], channel["scale"], _span(channel)
            if isinstance(scale, int):
                scales.setdefault(channel["name"], set()).add(scale)
            if not isinstance(unit, str):
                continue
            if unit == "bool":
                if scale != 1 or span != (0, 1):
                    yield f"{where}: a bool channel has scale 1 and range 0..1"
                wanted[channel["name"]] = channel["name"]
            elif suffixes.get(unit) is None:
                yield f"{where}: unit {unit!r} has no suffix, so no accessor or bound"
            else:
                wanted[channel["name"]] = channel["name"] + suffixes[unit]
            if span is not None and not (-limit <= span[0] <= span[1] < limit):
                yield f"{where}: the range does not fit a signed 32-bit integer"
    for name, found in scales.items():
        if len(found) > 1:
            yield f"channel {name!r} has two scales: {sorted(found, key=str)}"
    accessors = {a["channel"]: a["name"] for a in doc["reading"]["accessors"]}
    if len(accessors) != len(doc["reading"]["accessors"]):
        yield "$.reading.accessors: one channel has two accessors"
    for channel, accessor in wanted.items():
        if accessors.get(channel) != accessor:
            yield f"channel {channel!r} needs the accessor {accessor!r}"
    for channel in sorted(set(accessors) - set(wanted)):
        yield f"accessor {accessors[channel]!r} names no channel"


def i16_pwm(doc: dict) -> Iterator[str]:
    """A dimmable actuator fixes its brightness when it is built.

    The brightness is an option, required exactly on a PWM handle, and never
    zero (on would equal off).  The PWM handle must be one a board can refuse:
    it carries the ``pwm`` feature.
    """
    pwm = doc["actuator"]["pwm"]
    handle = _named(doc["handles"], pwm["handle"])
    if handle is None or handle["feature"] != "pwm":
        yield "$.actuator.pwm.handle: must be a handle with the pwm feature"
    for device in doc["devices"]:
        option = _named(device["options"], pwm["option"])
        takes_pwm = pwm["handle"] in device["handles"]
        where = f"device {device['name']}"
        if option is not None and not takes_pwm:
            yield f"{where}: {pwm['option']} without a PWM handle"
        if device["role"] != "actuator" or not takes_pwm:
            continue
        if option is None or option.get("required") != "on_pwm_handle":
            yield f"{where}: {pwm['option']} must be required on a PWM handle"
            continue
        span = _span(option)
        if span is None or span[0] < 1 or span[1] != 1000:
            yield f"{where}: {pwm['option']} must be 1..1000"
        if "default" in option:
            yield f"{where}: {pwm['option']} must have no default"


def i17_clock_and_schedule(doc: dict) -> Iterator[str]:
    """The clock is injected whole, and "forever" is said out loud.

    One clock object both tells the time and sleeps.  A schedule's count is
    required; forever has a spelling in every language; ticks count from 1.
    """
    clock = _named(doc["system"]["options"], "clock")
    if clock is None or clock.get("required") is not True or "default" in clock:
        yield "$.system.options: clock must be required, with no default"
    if [op["name"] for op in doc["system"]["clock"]] != ["now_ms", "sleep_ms"]:
        yield "$.system.clock: the clock's operations are now_ms and sleep_ms"
    schedule = doc["schedule"]
    spelled = [entry["language"] for entry in schedule["forever_spelling"]]
    if sorted(spelled) != sorted(doc["languages"]):
        yield "$.schedule.forever_spelling: one spelling for each language"
    for name in ("schedule", "every"):
        method = _named(doc["system"]["methods"], name) or {"args": []}
        count = _named(method["args"], "count") or {}
        if count.get("also") != [schedule["count_forever"]]:
            yield f"$.system.methods.{name}: count must also accept forever"
        if (_span(count) or (0, 0))[0] < 1:
            yield f"$.system.methods.{name}: count starts at 1"
    number = _named(doc["tick"]["fields"], "number") or {}
    if (_span(number) or (None,))[0] != schedule["tick_number_starts_at"]:
        yield "$.tick.fields: number must start where the schedule says"


def i18_operators(doc: dict) -> Iterator[str]:
    """One ``push``, one input.  Pairing operators take a tick.

    An operator that combined two streams would need two pushes.  Instead it
    takes a tick, which already holds several devices' readings, and is built
    with the two device names.
    """
    for operator in doc["operators"]["list"]:
        where = f"operator {operator['name']}"
        pairs = operator["output"] == "reading_pair"
        names = [a["name"] for a in operator["args"] if a["type"] == "string"]
        if pairs and (operator["input"] != "tick" or len(names) != 2):
            yield f"{where}: a pairing operator takes a tick and two names"
        if not pairs and operator["input"] == "tick":
            yield f"{where}: only a pairing operator takes a tick"
        if operator["input"] == "reading" and "channel" not in names:
            yield f"{where}: an operator on a Reading names its channel"
        takes_function = any(a["type"] == "function" for a in operator["args"])
        if takes_function and "awk" not in operator.get("not_in", []):
            yield f"{where}: AWK cannot pass a function"
        if operator["output"] == "boolean" and "bounds" not in operator:
            yield f"{where}: a boolean operator declares its bounds"


def i19_requirements(doc: dict) -> Iterator[str]:
    """Each driver's features are exactly what its handles need (plus time)."""
    features = {h["name"]: h["feature"] for h in doc["handles"]}
    requirements = doc["driver_requirements"]
    listed = [entry["device"] for entry in requirements["drivers"]]
    if sorted(listed) != sorted(device["name"] for device in doc["devices"]):
        yield "$.driver_requirements: one entry for each device, no more"
    for entry in requirements["drivers"]:
        device = _named(doc["devices"], entry["device"])
        if device is None:
            continue
        where = f"requirements of {entry['device']}"
        needed = {features.get(handle) for handle in device["handles"]}
        if set(entry["features"]) - {"time"} != needed:
            yield f"{where}: features must be those of its handles"
        if entry.get("one_feature_per_handle", False) != (len(needed) > 1):
            yield f"{where}: say one_feature_per_handle exactly when handles differ"
        if entry["max_read_bytes"] > requirements["max_bytes"]:
            yield f"{where}: a read longer than a bytes value"


def i20_handles_and_bus(doc: dict) -> Iterator[str]:
    """Handle arguments are bounded, and the board's table narrows them.

    An address a handle accepts is one ``scan`` would probe.  A pull is named,
    never assumed.  A transaction can raise what its own limits name.
    """
    scan = doc["bus"]["scan"]
    for handle in doc["handles"]:
        where = f"handle {handle['name']}"
        for arg in handle["args"]:
            if arg["name"] in ("bus", "pin") and arg.get("limited_by") != "board_table":
                yield f"{where}: {arg['name']} must be limited by the board's table"
            if arg["name"] == "address" and _span(arg) != (
                scan["first_address"],
                scan["last_address"],
            ):
                yield f"{where}: address range must be the scan's"
            if arg.get("required") is not True or "default" in arg:
                yield f"{where}: {arg['name']} must be required, with no default"
        if handle["name"] == "gpio_input":
            pull = _named(handle["args"], "pull") or {}
            if pull.get("range") != {"values": ["up", "down", "none"]}:
                yield f"{where}: pull must be up, down or none"
    transaction = doc["bus"]["transaction"]
    for key in ("poll_gave_up", "over_cap", "too_long"):
        if transaction[key] not in transaction["raises"]:
            yield f"$.bus.transaction: {key} is not in raises"


def i21_options(doc: dict) -> Iterator[str]:
    """No device option is optional: each changes a number, so each is named.

    ``required`` is ``true``, or one of the two conditions with a name.
    """
    allowed = list(REQUIRED_WORDS.values())
    for device in doc["devices"]:
        for option in device["options"]:
            if not any(_same(option.get("required"), word) for word in allowed):
                yield f"device {device['name']}: {option['name']} must be required"
            if "default" in option:
                yield f"device {device['name']}: {option['name']} has a default"


def i22_raises(doc: dict) -> Iterator[str]:
    """What an operation raises: its own kinds, plus the exchange set.

    Every operation says whether it exchanges frames with the board.  If it
    does, it may raise any of ``exchange_raises`` and must not repeat them.
    An actuator's ``close`` exchanges (it can fail); a sensor's does not.
    ``retry`` re-reads only kinds that some sensor's ``read`` really raises.
    """
    common = set(doc["errors"]["exchange_raises"])
    for path, obj in walk(doc):
        if "raises" not in obj:
            continue
        if not isinstance(obj.get("exchanges"), bool):
            yield f"{path}: says what it raises but not whether it exchanges"
        elif obj["exchanges"] and common & set(obj["raises"]):
            yield f"{path}: repeats the exchange set in its own kinds"
    read_kinds: set[str] = set()
    for device in doc["devices"]:
        close = _named(device["methods"], "close") or {}
        drives = device["role"] == "actuator"
        if close.get("exchanges") is not drives:
            yield f"device {device['name']}: close exchanges only for an actuator"
        for method in device["methods"]:
            if method["name"] != "close" and method.get("exchanges") is not True:
                yield f"device {device['name']}: {method['name']} exchanges frames"
            if method["name"] == "read":
                read_kinds |= set(method["raises"])
    for kind in doc["system"]["retry"]["retried"]:
        if kind not in read_kinds:
            yield f"$.system.retry.retried: no read raises {kind!r}"
    # The declaration that lets a user's driver be retried is spelled in
    # every language, or the language is named as having none.
    declaration = doc["system"]["retry"]["idempotent_declaration"]
    spelled = [entry["language"] for entry in declaration["spelling"]]
    if sorted(spelled + declaration["not_in"]) != sorted(doc["languages"]):
        yield "$.system.retry.idempotent_declaration: every language, once"


def i24_any_codes_are_exchange_kinds(doc: dict) -> Iterator[str]:
    """A board code that can answer *any* request can end *any* exchange.

    So its kind belongs to the exchange set.  Without this a kind such as
    ``board_reset`` is raised by every operation and listed by none.
    """
    common = set(doc["errors"]["exchange_raises"])
    for row in doc["errors"]["board_codes"]:
        if row["answer_to"] == "any" and row["kind"] not in common:
            yield (
                f"board code {row['code']:#06x} answers any request, but "
                f"{row['kind']!r} is not in exchange_raises"
            )


# The only inputs a caller may leave out without a default taking their place.
OPTIONAL_WITHOUT_DEFAULT = {"retry"}


def i23_nothing_is_silently_optional(doc: dict) -> Iterator[str]:
    """An input is required, or it has a default, or it is on a short list.

    "Optional" with no default means the library picks a behaviour the caller
    never saw.  The one such input is ``retry``: leaving it out means no
    retries, which is the absence of a feature and not a hidden choice.
    """
    for path, obj in walk(doc):
        required = obj.get("required")
        if "type" not in obj or not isinstance(required, bool):
            continue
        free = obj["name"] in OPTIONAL_WITHOUT_DEFAULT
        if free and required:
            yield f"{path}: {obj['name']} is optional by design"
        if not free and not required and "default" not in obj:
            yield f"{path}: optional, with no default"


INVARIANTS: dict[str, Callable[[dict], Iterator[str]]] = {
    "I01": i01_unique_names,
    "I02": i02_open_items,
    "I03": i03_units,
    "I04": i04_units_used,
    "I05": i05_scales,
    "I06": i06_ranges,
    "I07": i07_load,
    "I08": i08_actuators,
    "I09": i09_defaults_and_safe,
    "I10": i10_state_shape,
    "I11": i11_references,
    "I12": i12_errors,
    "I13": i13_policies,
    "I14": i14_schedule,
    "I15": i15_channels,
    "I16": i16_pwm,
    "I17": i17_clock_and_schedule,
    "I18": i18_operators,
    "I19": i19_requirements,
    "I20": i20_handles_and_bus,
    "I21": i21_options,
    "I22": i22_raises,
    "I23": i23_nothing_is_silently_optional,
    "I24": i24_any_codes_are_exchange_kinds,
}


# ---------------------------------------------------------------------------
# Agreement with the spec
# ---------------------------------------------------------------------------
# The spec keeps its lists as Markdown tables.  A table is found by the exact
# text of its header row, and its first column is read from the backticked
# words.  A table that has moved or been renamed is a failure, never a skip.


# A fence line and nothing else: up to three spaces, a run of three or more
# backticks or tildes, an optional info word with no backtick in it.
_FENCE = re.compile(r" {0,3}(`{3,}|~{3,})([^`\s]*)[ ]*")


def lines_of(text: str) -> list[str]:
    """``text`` as lines, split on a line feed (with its carriage return).

    Not ``str.splitlines``: that also breaks at a form feed, U+2028, U+0085
    and a dozen other characters that Markdown does not treat as line ends.
    Splitting there would let a "line" the checker sees (say, a fence
    closer) sit in the middle of what a renderer reads as one line.
    ``unreadable`` refuses those characters outright; this keeps the
    checker's own idea of a line the plain one in any case.
    """
    return re.split(r"\r?\n", text)


def _fences(text: str) -> Iterator[tuple[int, str, bool, str]]:
    """Walk ``text``: (line number, line, inside a fence?, complaint or "").

    One strict reading of code fences, shared by ``unreadable`` (which
    reports the complaints) and ``visible`` (which blanks the fenced lines).
    A line whose first characters, after spaces, are three backticks or
    tildes must be a fence line and nothing else.  Outside a fence it opens
    one.  Inside, it must be the closer: the same character, at least as
    long, no info word.  Anything else is a complaint, because renderers
    disagree about it or read it as something other than a fence.
    """
    opener = ""
    for number, line in enumerate(lines_of(text), 1):
        starts = line.lstrip(" ")[:3] in ("```", "~~~")
        shape = _FENCE.fullmatch(line) if starts else None
        if not starts:
            yield number, line, bool(opener), ""
        elif shape is None:
            yield number, line, bool(opener), "not a well-formed fence line"
        elif not opener:
            opener = shape.group(1)
            yield number, line, True, ""
        elif (
            shape.group(1)[0] == opener[0]
            and len(shape.group(1)) >= len(opener)
            and not shape.group(2)
        ):
            opener = ""
            yield number, line, True, ""
        else:
            yield (
                number,
                line,
                True,
                "a fence line inside a fence that does not close it",
            )
    if opener:
        yield number, "", True, "a code fence is never closed"


# Line shapes ``unreadable`` refuses outside a fence.  Each is (pattern,
# what it is); the reasons are in the docstring below.
_MARKER = r"(?:(?:[-*+]|\d{1,9}[.)])[ \t]+|>[ \t]*)"
_REFUSED_LINES = (
    (re.compile(r" {0,3}<"), "a line of HTML"),
    (re.compile(rf"[ \t]*{_MARKER}+(?:```|~~~)"), "a code fence after a list or quote marker"),
    (re.compile(r" {0,3}(?:=+|-+)[ \t]*$"), "a setext heading underline or bare rule"),
    (re.compile(r" {1,3}#{1,6}(?:[ \t]|$)"), "an indented heading"),
    (re.compile(r" {0,3}#+\t"), "a heading marker followed by a tab"),
    (re.compile(r" {0,3}\[[^\]]*\]:"), "a link-reference definition"),
)  # fmt: skip
_HEADING = re.compile(r"#{1,6}(?: |$)")


def _odd_characters(text: str) -> Iterator[str]:
    """Characters that are, or act as, line breaks the checker does not split on.

    Every control character except line feed, carriage return and tab, plus
    the Unicode line and paragraph separators.  A carriage return is allowed
    only as part of CR LF.  These are refused anywhere, fences included,
    because some tools break a line at them and others do not.
    """
    for number, line in enumerate(lines_of(text), 1):
        for char in line:
            lone_return = char == "\r"
            control = unicodedata.category(char) == "Cc" and char != "\t"
            if lone_return or control or char in "\u2028\u2029":
                yield f"line {number}: the character U+{ord(char):04X}"
                break


def unreadable(text: str) -> list[str]:
    """What in a spec this checker will not read, each with its line.

    The checker reads Markdown with a few line rules, not a Markdown parser.
    Markdown has many ways to put text in a file that a reader of the page
    never sees, sees as code, or sees as a heading the rules would miss, and
    a parser's worth of edge cases in how they nest.  Chasing those one at a
    time does not end.  So the specs the checker reads may simply not
    contain them, and a spec that does is refused before any comparison:

    * an HTML comment: ``<!--`` anywhere, or ``-->`` outside a code fence
      (inside one it is an arrow in a diagram, and with no opener anywhere
      it cannot close a comment);
    * a line of HTML: one whose first character, after up to three spaces,
      is ``<`` (``<pre>``, ``<div hidden>``, ``<?``, ``<![CDATA[``);
    * a fence line that is not exactly an opener or its closer, a fence left
      open, and a fence opener after a list or quote marker (``- ```...``),
      which opens a fence these rules would not see;
    * odd line breaks (``_odd_characters``), anywhere;
    * a heading that is not a plain ``#`` line at the margin: a setext
      underline (a line of only ``=`` or ``-``; the specs use no bare
      rules, and table rows start with ``|``), one indented one to three
      spaces, or one whose ``#`` run is followed by a tab;
    * a link-reference definition (``[label]: ...``), which renders as
      nothing; ``[//]: # (...)`` comments are one kind;
    * an indented code block: a line indented four spaces or a tab that
      follows a blank line, a heading or a closed fence, outside a fence.
      That also refuses an indented paragraph inside a list item; none of
      the specs has one.
    """
    problems = list(_odd_characters(text))
    blank_before = True
    for number, line, fenced, complaint in _fences(text):
        found = [complaint] if complaint else []
        if "<!--" in line or (not fenced and "-->" in line):
            found.append("an HTML comment")
        if not fenced:
            found += [what for shape, what in _REFUSED_LINES if shape.match(line)]
            indented = line.startswith(("    ", "\t")) or line.lstrip(" ")[:1] == "\t"
            if indented and line.strip() and blank_before:
                found.append("an indented code block")
        # What an indented code block may follow: a blank line, a heading,
        # or the line that closed a fence (``fenced`` is true for that line
        # and false for the next).
        blank_before = not line.strip() or bool(_HEADING.match(line)) or fenced
        problems += [f"line {number}: {what}" for what in found]
    return problems


def visible(spec: str) -> list[str]:
    """The spec's lines as a reader of the rendered page sees them as prose.

    A line inside a code fence, and the fence lines themselves, are replaced
    by empty lines; line positions are kept.

    Why it matters: a heading, a table or a sentence copied into a fence is
    not what the spec says.  If the lookups below read such text, the real
    heading could be renamed and its sentences changed while a fenced copy
    of the old ones answered for them.  The other ways to hide text are not
    handled here: ``unreadable`` refuses a spec that uses them.
    """
    return list(_visible(spec))


@functools.lru_cache(maxsize=8)
def _visible(spec: str) -> tuple[str, ...]:
    """``visible``, remembered: every table and section lookup asks for it,
    of the same three texts.  A pure function of the text, so caching it
    changes nothing but the time taken.  The last item ``_fences`` yields
    for an unclosed fence is not a line, hence the cut to length."""
    lines = ["" if fenced else line for _, line, fenced, _ in _fences(spec)]
    return tuple(lines[: len(lines_of(spec))])


def table(spec: str, header: str) -> list[list[str]] | None:
    """Rows (as cells) of the table whose header row starts with ``header``.

    ``None`` when there is no such table.  Two tables with the same header are
    an error: reading the first and ignoring the second would let the second
    say anything.  Only ``visible`` lines are read.
    """
    lines = visible(spec)
    starts = [index for index, line in enumerate(lines) if line.startswith(header)]
    if len(starts) > 1:
        raise ValueError(f"the table {header!r} appears {len(starts)} times")
    if not starts:
        return None
    rows = []
    for row in lines[starts[0] + 2 :]:
        if not row.startswith("|"):
            break
        # ``\|`` would split a cell; none of these tables uses it.
        rows.append([cell.strip() for cell in row.strip("|").split("|")])
    return rows


def section(spec: str, heading: str) -> str | None:
    """The text under ``heading``, as one line, up to the next heading that
    is not deeper.  ``None`` unless the heading appears exactly once.

    Prose lookups are cut to the section that owns the sentence, so the same
    words elsewhere in the spec (an old copy, a quotation, a decoy) can
    neither satisfy a check nor hide a changed original.  Only ``visible``
    lines count, for the heading and for the text alike: a heading or a
    sentence inside a code fence or an HTML comment is neither.
    """
    lines = visible(spec)
    if lines.count(heading) != 1:
        return None
    level = len(heading) - len(heading.lstrip("#"))
    start = lines.index(heading) + 1
    body: list[str] = []
    for line in lines[start:]:
        marks = len(line) - len(line.lstrip("#"))
        if 0 < marks <= level and line[marks : marks + 1] == " ":
            break
        body.append(line)
    return " ".join(" ".join(body).split())


def _ticked(cell: str) -> list[str]:
    return re.findall(r"`([^`]+)`", cell)


def tick_keys(spec: str) -> set[str] | None:
    """The field names in the spec's ``tick = { ... }`` sketch.

    The first line holds bare names (``number, scheduled_ms,``); each later
    one starts ``name:``; the sketch ends at the line with the closing brace.

    The sketch is code, so it is the one thing read from *inside* a fence.
    To keep that from reading a stray copy, the whole spec may have exactly
    one line starting ``tick = {``, that line must be in a fence, and the
    heading above it must be the composition section's, which must itself
    appear once.  Anything else is ``None``: not found.
    """
    lines = lines_of(spec)
    shown = visible(spec)
    starts = [i for i, line in enumerate(lines) if line.lstrip().startswith("tick = {")]
    if len(starts) != 1 or not lines[starts[0]].startswith("tick = {"):
        return None
    start = starts[0]
    if shown[start] or shown.count(TICK_SECTION) != 1:
        return None  # not in a fence, or no single owning section
    headings = [line for line in shown[:start] if re.match(r"#{1,6} ", line)]
    if not headings or headings[-1] != TICK_SECTION:
        return None
    keys = set(re.findall(r"\w+", lines[start].partition("{")[2]))
    for index in range(start + 1, len(lines)):
        if shown[index] or lines[index].lstrip(" ")[:3] in ("```", "~~~"):
            return None  # the fence ended before the closing brace
        key = re.match(r"\s+(\w+):", lines[index])
        if key:
            keys.add(key.group(1))
        if "}" in lines[index]:
            return keys
    return None


TICK_SECTION = "### Composition"


def spec_problems(doc: dict, spec: str) -> list[str]:
    """Compare the fixture's lists with the spec's own tables."""
    problems: list[str] = []

    def compare(what: str, found: set[str], wanted: set[str] | None) -> None:
        if not wanted:
            problems.append(f"spec: cannot find the {what} list")
            return
        for name in sorted(wanted - found):
            problems.append(f"spec: {what} {name!r} is missing from the fixture")
        for name in sorted(found - wanted):
            problems.append(f"spec: {what} {name!r} is not in the spec")

    errors = table(spec, "| Kind | When | Effect |")
    # One row may name two kinds (``wrong_chip``, ``calibration``), and
    # ``internal`` is named in the prose under the table, not in it.
    rows = [
        (name, row[2], set(_ticked(row[3])))
        for row in errors or []
        for name in _ticked(row[0])
    ]
    wanted = {name for name, _, _ in rows} | {"internal"} if rows else None
    compare("error", {k["name"] for k in doc["errors"]["kinds"]}, wanted)
    for name, effect, sources in rows:
        kind = _named(doc["errors"]["kinds"], name)
        if kind is not None and kind["effect"] != effect:
            problems.append(f"spec: {name} has effect {effect}")
        if kind is not None and set(kind["session_kinds"]) != sources:
            problems.append(f"spec: {name} comes from {sorted(sources)}")

    operators = table(spec, "| Operator | Meaning |")
    # ``zip(a, b)`` / ``latest(a, b)`` share one cell.
    wanted = operators and {
        call.split("(")[0] for r in operators for call in _ticked(r[0])
    }
    compare("operator", {o["name"] for o in doc["operators"]["list"]}, wanted)

    kinds = table(spec, "| Kind | Channels |")
    wanted = kinds and {_ticked(r[0])[0] for r in kinds}
    compare("kind", {k["name"] for k in doc["kinds"]}, wanted)
    for row in kinds or []:
        kind = _named(doc["kinds"], _ticked(row[0])[0])
        if kind is not None and kind["channels"] != _ticked(row[1]):
            problems.append(f"spec: kind {kind['name']} has channels {row[1]}")

    drivers = table(spec, "| Driver | Part |")
    wanted = drivers and {_ticked(r[0])[0] for r in drivers}
    compare("device", {d["name"] for d in doc["devices"]}, wanted)

    compare("tick field", {f["name"] for f in doc["tick"]["fields"]}, tick_keys(spec))

    # Section 10: one row per channel, with its unit, scale and range.
    rows = table(spec, "| Device | Channel | Unit | Scale | Range |")
    wanted_rows = rows and {
        " ".join(tick for cell in row[:5] for tick in _ticked(cell)) for row in rows
    }
    found_rows = {
        f"{d['name']} {c['name']} {c['unit']} {c['scale']} "
        f"{c['range'].get('min')} {c['range'].get('max')}"
        for d in doc["devices"]
        for c in d["channels"]
    }
    compare("channel", found_rows, wanted_rows)

    # Section 10: one row per option, with its allowed values.
    rows = table(spec, "| Device | Option | Unit | Values | Required |")
    wanted_rows = rows and {
        " ".join(
            _ticked(row[0])
            + _ticked(row[1])
            + (_ticked(row[2]) or [row[2]])
            + _ticked(row[3])
            + [f"required={REQUIRED_WORDS.get(row[4], row[4])}"]
        )
        for row in rows
    }
    found_rows = set()
    for device in doc["devices"]:
        for option in device["options"]:
            limits = option["range"]
            values = limits.get("values", limits.get("one_of"))
            if values is None:
                values = [limits.get("min"), limits.get("max")]
            words = [device["name"], option["name"], option.get("unit", "none")]
            words += [*map(str, values), f"required={option.get('required')}"]
            found_rows.add(" ".join(words))
    compare("option", found_rows, wanted_rows)

    rows = table(spec, "| Unit | Suffix | Meaning |")
    wanted_rows = rows and {" ".join(_ticked(r[0]) + _ticked(r[1])) for r in rows}
    found_rows = {
        " ".join(filter(None, [unit["name"], unit["suffix"]]))
        for unit in doc["units"]
        if any(a["unit"] == unit["name"] for a in doc["reading"]["accessors"])
    }
    compare("channel unit", found_rows, wanted_rows)

    rows = table(spec, "| State | Fields |")
    wanted_rows = rows and {" ".join(_ticked(r[0]) + _ticked(r[1])) for r in rows}
    found_rows = {
        " ".join([v["name"], *(f["name"] for f in v["fields"])])
        for v in doc["actuator"]["state"]["variants"]
    }
    compare("state", found_rows, wanted_rows)

    rows = table(spec, "| Driver | Features |")
    wanted_rows = rows and {
        " ".join(_ticked(r[0]) + sorted(_ticked(r[1])) + _ticked(r[3])) for r in rows
    }
    found_rows = {
        " ".join(
            [entry["device"], *sorted(entry["features"]), str(entry["max_read_bytes"])]
        )
        for entry in doc["driver_requirements"]["drivers"]
    }
    compare("requirement", found_rows, wanted_rows)

    rows = table(spec, "| Operator | Input | Output |")
    words = {"anything": "any", "a Reading": "reading", "a tick": "tick"}
    wanted_rows = rows and {
        f"{_ticked(r[0])[0]} {words.get(' '.join(r[1].split()[:2]), r[1])}"
        for r in rows
    }
    found_rows = {f"{o['name']} {o['input']}" for o in doc["operators"]["list"]}
    compare("operator input", found_rows, wanted_rows)

    rows = table(spec, "| Rule | Each iteration |")
    # ``when(analog).above_raw(code).set(led)`` names three builders.
    wanted_rows = rows and {
        name for r in rows for name in re.findall(r"(\w+)\(", _ticked(r[0])[0])
    }
    compare("rule", {b["name"] for b in doc["rules"]["builders"]}, wanted_rows)

    def limit(owner: str, arg: dict) -> str:
        span = arg.get("range", arg.get("length", {}))
        return f"{owner} {arg['name']} {span.get('min')} {span.get('max')}"

    # The bus transaction's parts: ``write`` ``bytes`` | ``1``..``32``.
    transaction = doc["bus"]["transaction"]
    rows = table(spec, "| Part | Range | Why |")
    wanted_rows = rows and {" ".join(_ticked(r[0]) + _ticked(r[1])) for r in rows}
    found_rows = {
        limit(call["name"], arg)
        for call in transaction["steps"] + transaction["results"]
        for arg in call["args"]
    }
    compare("bus limit", found_rows, wanted_rows)

    # The schedule's rules: the rows that give a range.
    system = {m["name"]: m["args"] for m in doc["system"]["methods"]}
    rows = table(spec, "| | Rule |")
    wanted_rows = rows and {
        " ".join(_ticked(r[0]) + _ticked(r[1])[:2])
        for r in rows
        if _ticked(r[0]) and _ticked(r[1])[:1] == ["1"]
    }
    found_rows = set()
    for method, argument, called in (
        ("every", "period_ms", "period_ms"),
        ("schedule", "periods", "period_ms"),
        ("every", "count", "count"),
        ("schedule", "count", "count"),
    ):
        # A missing method or argument shows as a row of ``None``s, which the
        # spec does not have, so it is reported and not skipped.
        arg = _named(system.get(method, []), argument) or {}
        found_rows.add(limit(called, {**arg, "name": ""}).replace("  ", " "))
    number = _named(doc["tick"]["fields"], "number") or {}
    found_rows.add(limit("tick.number", {**number, "name": ""}).replace("  ", " "))
    compare("schedule limit", found_rows, wanted_rows)

    # Section 10: every other numeric limit, gathered in one table.
    rows = table(spec, "| Limit | Range | Where |")
    wanted_rows = rows and {" ".join(_ticked(r[0]) + _ticked(r[1])) for r in rows}
    operators = {o["name"]: o["args"] for o in doc["operators"]["list"]}
    builders = {b["name"]: b["args"] for b in doc["rules"]["builders"]}
    found_rows = {
        limit("handle", arg)
        for handle in doc["handles"]
        for arg in handle["args"]
        if "range" in arg and "values" not in arg["range"]
    }
    found_rows |= {limit("retry", f) for f in doc["system"]["retry"]["fields"]}
    found_rows |= {
        limit("system", o)
        for o in doc["system"]["options"]
        if "min" in o.get("range", {})
    }
    found_rows |= {
        limit("clock", {**arg, "name": op["name"]})
        for op in doc["system"]["clock"]
        for arg in op["args"]
    }
    numeric = {"integer", "count"}
    for owner, calls in (
        *operators.items(),
        *builders.items(),
        ("loop", doc["rules"]["loop"]["args"]),
    ):
        found_rows |= {limit(owner, arg) for arg in calls if arg["type"] in numeric}
    compare("limit", found_rows, wanted_rows)
    check_ms = _named(doc["system"]["options"], "clock_check_ms") or {}
    stated = [_ticked(r[2]) for r in rows or [] if "clock_check_ms" in r[0]]
    if stated != [[str(check_ms.get("default"))]]:
        problems.append("spec: the clock_check_ms default disagrees with section 10")

    # Section 5: what each operation raises, and whether it exchanges frames.
    rows = table(spec, "| Operation | Own kinds | Exchanges |")
    wanted_rows = rows and {
        " ".join(_ticked(r[0]) + sorted(_ticked(r[1])) + [r[2]]) for r in rows
    }
    calls = [(d["name"], m) for d in doc["devices"] for m in d["methods"]]
    calls += [("system", m) for m in doc["system"]["methods"]]
    calls += [("rule", m) for m in doc["rules"]["rule_methods"]]
    calls += [("board", doc["rules"]["deploy"])]
    calls += [("bus", {**transaction, "name": transaction["method"]})]
    calls += [("reading", m) for m in doc["reading"]["methods"]]
    found_rows = {
        " ".join(
            [owner, call["name"], *sorted(call.get("raises", ["?"]))]
            + ["yes" if call.get("exchanges") else "no"]
        )
        for owner, call in calls
    }
    compare("operation", found_rows, wanted_rows)

    rows = table(spec, "| Field | Holds |")
    wanted = rows and {name for r in rows for name in _ticked(r[0])}
    compare("error field", {f["name"] for f in doc["errors"]["fields"]}, wanted)

    # Section 5: the board code table.
    rows = table(spec, "| Code | BVM01 name | Answer to | Kind |")
    wanted_rows = rows and {
        f"{int(_ticked(r[0])[0], 16)} {_ticked(r[1])[0]} {r[2]} {_ticked(r[3])[0]}"
        for r in rows
    }
    found_rows = {
        f"{c['code']} {c['bvm01_name']} {c['answer_to']} {c['kind']}"
        for c in doc["errors"]["board_codes"]
    }
    compare("board code", found_rows, wanted_rows)

    def spelled(header: str) -> set[str] | None:
        """A table with a language in the first column, code in the second."""
        rows = table(spec, header)
        return rows and {f"{r[0].lower()} {', '.join(_ticked(r[1]))}" for r in rows}

    def texts(entries: list[dict]) -> set[str]:
        return {f"{entry['language']} {entry['text']}" for entry in entries}

    retry = doc["system"]["retry"]
    compare(
        "idempotent spelling",
        texts(retry["idempotent_declaration"]["spelling"]),
        spelled("| Language | Idempotent read |"),
    )
    state = doc["actuator"]["state"]
    compare(
        "state access", texts(state["access"]), spelled("| Language | Actuator state |")
    )

    def part(heading: str) -> str:
        """The owning section's text, or ``""`` (reported) when it is gone."""
        text = section(spec, heading)
        if text is None:
            problems.append(f"spec: the section {heading!r} must appear exactly once")
        return text or ""

    def said_once(heading: str, sentence: str) -> None:
        """``sentence`` must stand exactly once in the section that owns it.

        Presence anywhere is not enough: a copy elsewhere would let the real
        sentence change.  Twice in its own section is refused too, because
        only one of the two would be the one that was read.
        """
        count = part(heading).count(sentence)
        if count != 1:
            problems.append(
                f"spec: {heading!r} must say {sentence!r} exactly once, not {count} times"
            )

    states = "#### What an actuator's state means"
    said_once(states, f"Both use the session verb `{state['session_verb']}`")
    said_once(states, "When the LED is not open each **raises**")
    said_once(
        "## 7. Capabilities",
        f"verbs `device`, `read`, `set`, `{state['session_verb']}`,",
    )
    said_once("### Composition", "**AWK has no declaration**")
    # The idempotence declaration: what counts, and what does not carry over.
    declaration = retry["idempotent_declaration"]
    said_once("### Composition", "**Only the boolean `true` declares it.**")
    said_once(
        "### Composition", f"**Any other value is `{declaration['not_a_boolean']}`**"
    )
    said_once("### Composition", "**includes a re-run after a partial read**")
    said_once("### Composition", "**An absent field is undeclared**")
    said_once("### Composition", "in Lua that includes a field set to `nil`")
    said_once(
        "### Composition",
        "**A driver that overrides `read` does not inherit the declaration.**",
    )
    said_once("## 5. Errors", "library **first sends one best-effort `RESET_VM`**")

    # Strings that are decisions.  Each is compared with the spec's own
    # words, so a reworded fixture or a reworded spec is noticed.
    compare(
        "floor division",
        texts(doc["reading"]["floor_division"]),
        spelled("| Language | Floor division |"),
    )
    said_once(
        "### Device, reading and kinds",
        f"**Lua {doc['reading']['lua_needs']} or later**",
    )

    # The forever row: ``Python `count="forever"`, Ruby `count: :forever`, ...``.
    rows = [r for r in table(spec, "| | Rule |") or [] if r[0] == "forever"]
    wanted = {
        f"{language.lower()} {text}"
        for row in rows
        for language, text in re.findall(r"(\w+) `([^`]+)`", row[1])
    }
    compare("forever spelling", texts(doc["schedule"]["forever_spelling"]), wanted)

    def only(what: str, pattern: str, text: str) -> re.Match | None:
        """The one match of ``pattern`` in ``text``; reported unless exactly one.

        Taking the first of several would read whichever copy came first and
        ignore the rest, so a decoy placed earlier could stand in for a
        sentence that had changed.
        """
        matches = list(re.finditer(pattern, text))
        if len(matches) != 1:
            problems.append(
                f"spec: {what} must appear exactly once, not {len(matches)} times"
            )
            return None
        return matches[0]

    def between(heading: str, start: str, end: str) -> set[str] | None:
        """The backticked words between two phrases of one section's prose."""
        pattern = re.escape(start) + "(.*?)" + re.escape(end)
        found = only(f"the list after {start!r}", pattern, part(heading))
        return set(_ticked(found.group(1))) if found else None

    compare(
        "retried kind",
        set(retry["retried"]),
        between(
            "### Composition",
            "second read can cure is retried:",
            "(open question 19)",
        ),
    )
    compare(
        "exchange kind",
        set(doc["errors"]["exchange_raises"]),
        between(
            "#### What an operation may raise",
            "raise any of the exchange set:",
            "They are not repeated",
        ),
    )

    # ``bme280`` is a ``Thermometer``, ``lsm6dsox`` an ``Accelerometer``, ...
    kinds_text = part("### Device, reading and kinds")
    sentence = only(
        "the sentence that gives each device its kind",
        r"(`\w+` is an? `\w+`,.*?)\. \*\*",
        kinds_text,
    )
    wanted = sentence and {
        f"{device} {kind}"
        for device, kind in re.findall(
            r"`(\w+)` (?:is )?an? `(\w+)`", sentence.group(1)
        )
    }
    found = {f"{d['name']} {kind}" for d in doc["devices"] for kind in d["kinds"]}
    compare("device kind", found, wanted)
    # What a device must *not* be is a decision too.  The fixture lists it,
    # so a sentence that was removed or reworded shows as a missing entry
    # instead of a loop that ran zero times.
    wanted = {
        f"{device} {kind}"
        for device, kind in re.findall(
            r"\*\*`(\w+)` is not an? `(\w+)`\*\*", kinds_text
        )
    }
    found = {
        f"{d['name']} {kind}" for d in doc["devices"] for kind in d.get("not_kinds", [])
    }
    compare("excluded device kind", found, wanted)

    tested = only(
        "what each package tests about the declaration",
        r"Each language package tests the values (.*?) and the subclass that overrides",
        part("### Composition"),
    )
    values = _ticked(tested.group(1))[:2] if tested else []
    if [*values, "a subclass that overrides read"] != declaration["packages_test"]:
        problems.append("spec: what the packages test about idempotent disagrees")

    # The indicator-only rule for a safe state of "on".
    safe = doc["actuator"]["safe"]
    said_once(
        "#### PWM LEDs", f'allowed **only with `load="{safe["on_requires_load"]}"`**'
    )
    said_once("#### PWM LEDs", f'With `load="power"` it is `{safe["on_with_power"]}`')

    # The PWM table: the duty for on, for off, and for an active-low pin.
    pwm = doc["actuator"]["pwm"]
    # Every backticked word of the cell: a second one would be a second duty.
    cells = {r[0]: _ticked(r[2]) for r in table(spec, "| | GPIO handle |") or []}
    found = {
        f"on {pwm['on_duty']}",
        f"off {pwm['off_duty']}",
        f"active low {pwm['active_low']}",
    }
    wanted = cells and {
        f"on {' '.join(cells.get('`set(true)`', []))}",
        f"off {' '.join(cells.get('`set(false)`', []))}",
        f"""active low {" ".join(cells.get('`active="low"`', []))}""",
    }
    compare("PWM duty", found, wanted)

    # What a Reading carries: its fields (``raw`` among them) and methods.
    rows = table(spec, "| On a Reading | Gives |")
    # The last row is the sugar (``<channel><suffix>``), which I15 holds.
    names = [name for r in rows or [] if "<" not in r[0] for name in _ticked(r[0])]
    wanted = {name for name in names if re.fullmatch(r"\w+", name)}
    compare("reading field", {f["name"] for f in doc["reading"]["fields"]}, wanted)
    wanted = {name.split("(")[0] for name in names if name.endswith("(channel)")}
    compare("reading method", {m["name"] for m in doc["reading"]["methods"]}, wanted)

    rows = table(spec, "| Latch before direction covers | How |")
    wanted = rows and {_ticked(r[0])[0] for r in rows}
    compare("latch rule", set(doc["actuator"]["latch_before_direction_covers"]), wanted)

    # Section 5: which requests each answer class covers.
    rows = table(spec, "| Answer to | Requests |")
    cells = {_ticked(r[0])[0]: _ticked(r[1]) for r in rows or []}
    # The ``any`` row says "those four, and ...": it adds to the other two.
    others = [name for key, row in cells.items() if key != "any" for name in row]
    wanted_rows = rows and {
        f"{key} {' '.join(sorted(row + others if key == 'any' else row))}"
        for key, row in cells.items()
    }
    found_rows = {
        f"{entry['name']} {' '.join(sorted(entry['requests']))}"
        for entry in doc["errors"]["answers"]
    }
    compare("answer class", found_rows, wanted_rows)
    said_once("#### Board codes", "overrides the `any` row of the same code")

    # Section 5: what each status of a run report means.
    rows = table(spec, "| Run status | Outcome | Then |")
    wanted_rows = rows and {
        f"{_ticked(r[0])[0]} {_ticked(r[1])[0]} {'after a fault' in r[2] or 'the same' in r[2]}"
        for r in rows
    }
    found_rows = {
        f"{row['status']} {row['outcome']} {row.get('after_fault', False)}"
        for row in doc["errors"]["run_statuses"]
    }
    compare("run status", found_rows, wanted_rows)

    # Section 5: the raw-authority exception.
    rows = table(spec, "| Under raw authority | Kind |")
    raw = doc["errors"]["raw_authority"]
    wanted_rows = rows and {
        " ".join(sorted(_ticked(r[0])) + _ticked(r[1])[:1]) for r in rows
    }
    found_rows = {
        " ".join(sorted(raw["session_kinds"]) + [raw["session_kinds_are"]]),
        " ".join(
            sorted(f"{code:#06x}" for code in raw["board_codes"])
            + [raw["board_codes_are"]]
        ),
    }
    compare("raw-authority row", found_rows, wanted_rows)

    # Section 5: what follows board_fault, internal and link.
    rows = table(spec, "| After | Sent first | Handles then | If that reset fails |")
    wanted_rows = rows and {
        " ".join(_ticked(r[0]) + _ticked(r[1])[:1] + _ticked(r[2]) + _ticked(r[3]))
        for r in rows
    }
    found_rows = {
        " ".join(
            [row["kind"], row["sends"], row["handles_then"]]
            + [row.get("reset_fails", "nothing")]
        )
        for row in doc["errors"]["after"]
    }
    compare("recovery", found_rows, wanted_rows)

    default = doc["errors"]["board_code_default"]
    said_once("#### Board codes", f"**Anything else is `{default}`**")
    said_once("#### Board codes", "**Anything else is")

    # Section 6: every refusal that must send nothing.
    names = {kind["name"] for kind in doc["errors"]["kinds"]}
    rows = table(spec, "| From above (user code) | Expected |")
    wanted_rows = rows and {
        r[0].replace("`", "")
        + " -> "
        + " ".join(t for t in _ticked(r[1]) if t in names)
        for r in rows
    }
    found_rows = {f"{r['case']} -> {' '.join(r['errors'])}" for r in doc["refusals"]}
    compare("refusal", found_rows, wanted_rows)

    # Open question 15: while it is open, the bound is only a proposal.
    # The question is looked for in the owners' section only, and must be
    # there once: an earlier copy that still said 30 would otherwise answer
    # for a question whose figure had changed.
    owners = section(spec, "## Open questions for the owner")
    if owners is None:
        problems.append("spec: the owner questions section must appear exactly once")
    question = only(
        "open question 15 (the I2C bound)",
        r" 15\. \*\*The I²C operation bound\.\*\*(.*?) 16\. \*\*",
        " " + (owners or ""),
    )
    bound = transaction["i2c_operation_bound_ms"]
    if question is not None:
        planned = only(
            "the planned figure of question 15",
            r"plans \*\*(\d+) ms\*\*",
            question.group(1),
        )
        if not isinstance(bound, dict):
            problems.append("spec: question 15 is open, so the I2C bound is a proposal")
        elif planned is None or bound["proposed"] != int(planned.group(1)):
            problems.append("spec: the proposed I2C bound disagrees with question 15")
    return problems


def protocol_problems(doc: dict, bvm04h: str, bvm01: str) -> list[str]:
    """Every session kind and every board code means something here.

    Lua and AWK read BVM04h's kinds off a session line, so each kind must map
    to exactly one of ours, and none of ours may borrow one of their names.
    The exception is ``board``, which carries one of BVM01's error codes: the
    board code table must list every code BVM01 has, under BVM01's name.
    """
    problems: list[str] = []
    rows = table(bvm04h, "| Kind | Cause |")
    session = {name for row in rows or [] for name in _ticked(row[0])}
    if "board" not in session:
        return ["protocol: cannot find the session kinds in BVM04h"]
    owners = {s: k["name"] for k in doc["errors"]["kinds"] for s in k["session_kinds"]}
    for kind in doc["errors"]["kinds"]:
        if kind["name"] in session:
            problems.append(f"protocol: kind {kind['name']!r} is a session kind's name")
    for name in sorted(session - {"board"} - set(owners)):
        problems.append(f"protocol: session kind {name!r} maps to no kind")
    for name in sorted(set(owners) - session):
        problems.append(f"protocol: session kind {name!r} is not in BVM04h")

    rows = table(bvm01, "| Code | Name |")
    codes = {int(_ticked(row[0])[0], 16): _ticked(row[1])[0] for row in rows or []}
    if not codes:
        return [*problems, "protocol: cannot find the error codes in BVM01"]
    listed = {row["code"]: row["bvm01_name"] for row in doc["errors"]["board_codes"]}
    for code, name in sorted(codes.items()):
        if listed.get(code) != name:
            problems.append(f"protocol: board code {code:#06x} ({name}) is not mapped")
    for code in sorted(set(listed) - set(codes)):
        problems.append(f"protocol: board code {code:#06x} is not in BVM01")

    # ``any`` is every request BVM01 lets a host send, no more and no fewer.
    rows = table(bvm01, "| Type | Name | Direction | Payload |")
    requests = {
        _ticked(row[1])[0]
        for row in rows or []
        if row[2] in ("host -> board", "either") and _ticked(row[1])[0] != "PONG"
    }
    if not requests:
        return [*problems, "protocol: cannot find the message types in BVM01"]
    classes = {e["name"]: set(e["requests"]) for e in doc["errors"]["answers"]}
    for name in sorted(requests ^ classes.get("any", set())):
        problems.append(f"protocol: request {name} and the any class disagree")

    # Every status a run report can carry has an outcome, under BVM01's value.
    rows = table(bvm01, "| Value | Name | Meaning |")
    statuses = {_ticked(row[1])[0]: int(_ticked(row[0])[0], 16) for row in rows or []}
    if not statuses:
        return [*problems, "protocol: cannot find the run statuses in BVM01"]
    mapped = {row["status"]: row["value"] for row in doc["errors"]["run_statuses"]}
    for name in sorted(set(statuses) | set(mapped)):
        if statuses.get(name) != mapped.get(name):
            problems.append(f"protocol: run status {name} disagrees with BVM01")
    return problems


# ---------------------------------------------------------------------------
# Putting it together
# ---------------------------------------------------------------------------


def check(
    api_text: str, schema_text: str, spec_text: str, bvm04h_text: str, bvm01_text: str
) -> list[str]:
    """All the problems with the fixture; ``[]`` means it passed."""
    documents = []
    for name, text in (("api.json", api_text), ("api.schema.json", schema_text)):
        try:
            documents.append(load_json(text))
        except (ValueError, RecursionError) as error:
            return [f"json: {name}: {error}"]
    doc, schema = documents
    # The two walks below recurse once per level of nesting.  A file nested
    # just shallowly enough to parse could still exhaust the stack here, so
    # that too is a "no" and not a crash.
    try:
        problems = schema_problems(schema)
        if problems:
            return problems
        problems = [f"schema: {p}" for p in validate(doc, schema, schema)]
    except RecursionError:
        return ["schema: nested too deeply to check"]
    if problems:
        return problems  # the rules below assume the shape is right
    for code, rule in INVARIANTS.items():
        try:
            problems += [f"{code}: {p}" for p in rule(doc)]
        except Exception as error:  # noqa: BLE001 - a crash is a failure
            problems.append(f"{code}: the rule could not run: {error!r}")
    # A spec with text the checker cannot read with confidence is refused,
    # and not compared: a comparison against a misread spec proves nothing.
    refused = {
        name: [f"{rule}: {name} {p} is not allowed" for p in unreadable(text)]
        for rule, name, text in (
            ("spec", "BVM26", spec_text),
            ("protocol", "BVM04h", bvm04h_text),
            ("protocol", "BVM01", bvm01_text),
        )
    }
    problems += [p for found in refused.values() for p in found]
    if not refused["BVM26"]:
        try:
            problems += spec_problems(doc, spec_text)
        except Exception as error:  # noqa: BLE001 - a crash is a failure
            problems.append(f"spec: the comparison could not run: {error!r}")
    if not (refused["BVM04h"] or refused["BVM01"]):
        try:
            problems += protocol_problems(doc, bvm04h_text, bvm01_text)
        except Exception as error:  # noqa: BLE001 - a crash is a failure
            problems.append(f"protocol: the comparison could not run: {error!r}")
    return problems


HERE = Path(__file__).resolve().parent
PATHS = (
    HERE / "api.json",
    HERE / "api.schema.json",
    HERE.parents[2] / "specs" / "BVM26-device-abstractions.md",
    HERE.parents[2] / "specs" / "BVM04h-board-vm-session-protocol.md",
    HERE.parents[2] / "specs" / "BVM01-board-vm-protocol.md",
)


def main(read_text: Callable[[Path], str], write: Callable[[str], object]) -> int:
    """Check the files in ``PATHS``; return the process exit status."""
    try:
        texts = [read_text(path) for path in PATHS]
    except (OSError, UnicodeError) as error:
        write(f"cannot read: {error}\n")
        return 1
    problems = check(*texts)
    for problem in problems:
        write(problem + "\n")
    write(f"{len(problems)} problem(s)\n" if problems else "api.json: ok\n")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(lambda path: path.read_text(encoding="utf-8"), sys.stdout.write))
