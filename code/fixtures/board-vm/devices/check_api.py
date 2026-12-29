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
   Each rule is one small function below, named ``I01`` to ``I20``.
3. **The spec** - do the error kinds, operators, kinds, drivers, tick fields,
   channels, options, units, state shapes and requirements agree with the
   tables in ``code/specs/BVM26-device-abstractions.md``?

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

import json
import re
import sys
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


def load_json(text: str) -> object:
    """Parse ``text``; raise ``ValueError`` on anything ambiguous."""
    return json.loads(
        text, object_pairs_hook=_no_duplicates, parse_constant=_no_constants
    )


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
    "before_open", "after_close", "then",
}  # fmt: skip

# Keys whose value is a *list* of error kinds.
ERROR_LISTS = {"raises", "retried"}

# The kinds of the session protocol, from BVM04h section 7.  Lua and AWK read
# these words off a session line, so each must mean exactly one thing here,
# and no kind of ours may borrow one of their names.
BVM04H_KINDS = {
    "usage", "connect", "empty_request", "line_too_long", "invalid_utf8",
    "unknown_request", "bad_arguments", "bad_number", "out_of_range",
    "bad_hex", "too_many_words", "unknown_op", "unknown_capability",
    "bad_label", "duplicate_label", "unknown_label", "branch_out_of_range",
    "module_too_large", "invalid_module", "board", "transport", "protocol",
}  # fmt: skip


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
        c["name"]: c["requires_feature"] for c in doc["actuator"]["load_classes"]
    }
    if classes != {"indicator": None, "power": "link_loss_release"}:
        yield "$.actuator.load_classes: must be indicator, and power gated"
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


def i12_errors(doc: dict) -> Iterator[str]:
    """Error kinds are unambiguous and every mention of one exists."""
    kinds = doc["errors"]["kinds"]
    names = {kind["name"] for kind in kinds}
    owners: dict[str, str] = {}
    codes: set[int] = set()
    for kind in kinds:
        if kind["name"] in BVM04H_KINDS:
            yield f"kind {kind['name']!r} has the name of a session kind"
        for source in kind["session_kinds"]:
            # ``board`` is the one session kind split further, by board code.
            if source != "board" and source in owners:
                yield f"session kind {source!r}: {owners[source]} and {kind['name']}"
            owners[source] = kind["name"]
        if "board_code" in kind:
            if kind["board_code"] in codes:
                yield f"board code {kind['board_code']} is used twice"
            codes.add(kind["board_code"])
    for source in sorted(BVM04H_KINDS - set(owners)):
        yield f"session kind {source!r} maps to no kind"
    for source in sorted(set(owners) - BVM04H_KINDS):
        yield f"session kind {source!r} is not in BVM04h"
    internal = _named(kinds, "internal")
    if internal is None or internal["effect"] != "unknown":
        yield "internal must exist with effect unknown: a defect proves nothing"
    fields = {field["name"] for field in doc["errors"]["fields"]}
    for name in doc["errors"]["always_present"]:
        if name not in fields:
            yield f"$.errors.always_present: {name!r} is not a field"
    for path, obj in walk(doc):
        for key, value in obj.items():
            if key in ERROR_LISTS:
                refs = value
            elif key in ERROR_REFS and isinstance(value, str):
                refs = [value]
            else:
                continue
            for ref in refs:
                if ref not in names:
                    yield f"{path}.{key}: unknown error {ref!r}"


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
}


# ---------------------------------------------------------------------------
# Agreement with the spec
# ---------------------------------------------------------------------------
# The spec keeps its lists as Markdown tables.  A table is found by the exact
# text of its header row, and its first column is read from the backticked
# words.  A table that has moved or been renamed is a failure, never a skip.


def table(spec: str, header: str) -> list[list[str]] | None:
    """Rows (as cells) of the table whose header row starts with ``header``."""
    lines = spec.splitlines()
    for index, line in enumerate(lines):
        if line.startswith(header):
            rows = []
            for row in lines[index + 2 :]:
                if not row.startswith("|"):
                    break
                # ``\|`` would split a cell; none of these tables uses it.
                rows.append([cell.strip() for cell in row.strip("|").split("|")])
            return rows
    return None


def _ticked(cell: str) -> list[str]:
    return re.findall(r"`([^`]+)`", cell)


def tick_keys(spec: str) -> set[str] | None:
    """The field names in the spec's ``tick = { ... }`` sketch.

    The first line holds bare names (``number, scheduled_ms,``); each later
    one starts ``name:``; the sketch ends at the line with the closing brace.
    """
    lines = iter(spec.splitlines())
    for line in lines:
        if line.startswith("tick = {"):
            keys = set(re.findall(r"\w+", line.partition("{")[2]))
            for row in lines:
                key = re.match(r"\s+(\w+):", row)
                if key:
                    keys.add(key.group(1))
                if "}" in row:
                    return keys
    return None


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
        " ".join(_ticked(row[0]) + _ticked(row[1]) + _ticked(row[3])) for row in rows
    }
    found_rows = set()
    for device in doc["devices"]:
        for option in device["options"]:
            limits = option["range"]
            values = limits.get("values", limits.get("one_of"))
            if values is None:
                values = [limits.get("min"), limits.get("max")]
            words = [device["name"], option["name"], *map(str, values)]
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
        " ".join(_ticked(r[0]) + sorted(_ticked(r[1]))) for r in rows
    }
    found_rows = {
        " ".join([entry["device"], *sorted(entry["features"])])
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
    return problems


# ---------------------------------------------------------------------------
# Putting it together
# ---------------------------------------------------------------------------


def check(api_text: str, schema_text: str, spec_text: str) -> list[str]:
    """All the problems with the fixture; ``[]`` means it passed."""
    documents = []
    for name, text in (("api.json", api_text), ("api.schema.json", schema_text)):
        try:
            documents.append(load_json(text))
        except ValueError as error:
            return [f"json: {name}: {error}"]
    doc, schema = documents
    problems = schema_problems(schema)
    if problems:
        return problems
    problems = [f"schema: {p}" for p in validate(doc, schema, schema)]
    if problems:
        return problems  # the rules below assume the shape is right
    for code, rule in INVARIANTS.items():
        try:
            problems += [f"{code}: {p}" for p in rule(doc)]
        except Exception as error:  # noqa: BLE001 - a crash is a failure
            problems.append(f"{code}: the rule could not run: {error!r}")
    try:
        problems += spec_problems(doc, spec_text)
    except Exception as error:  # noqa: BLE001 - a crash is a failure
        problems.append(f"spec: the comparison could not run: {error!r}")
    return problems


HERE = Path(__file__).resolve().parent
PATHS = (
    HERE / "api.json",
    HERE / "api.schema.json",
    HERE.parents[2] / "specs" / "BVM26-device-abstractions.md",
)


def main(read_text: Callable[[Path], str], write: Callable[[str], object]) -> int:
    """Check the three files; return the process exit status."""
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
