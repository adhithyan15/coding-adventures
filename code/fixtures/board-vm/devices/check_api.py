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
   Each rule is one small function below, named ``I01`` to ``I14``.
3. **The spec** - do the error kinds, operators, kinds, drivers and tick fields
   agree with the tables in ``code/specs/BVM26-device-abstractions.md``?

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
}  # fmt: skip

# Keys whose value is the name of an error kind.
ERROR_REFS = {
    "error", "refusal", "poll_gave_up", "over_cap", "too_long", "disallowed",
    "over_limit", "bound_refused", "other_transaction",
    "refused_when_actuator_claimed",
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
    """Every numeric input has a range: out of range is refused, not clamped."""
    for path, obj in walk(doc):
        is_input = "required" in obj or ".args[" in path or ".pwm_only[" in path
        if is_input and obj.get("type") in NUMERIC and "range" not in obj:
            yield f"{path}: a numeric input without a range"
        limits = obj.get("range", {})
        if "min" in limits and limits["min"] > limits["max"]:
            yield f"{path}: range is empty"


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
            values = obj.get("range", {}).get("values")
            if values is not None and obj["default"] not in values:
                yield f"{path}: the default is not an allowed value"
    for device in doc["devices"]:
        if device["role"] == "actuator":
            safe = _named(device["options"], "safe")
            if safe is None or safe.get("required") is not True:
                yield f"device {device['name']}: safe state must be required"


def i10_state_shape(doc: dict) -> Iterator[str]:
    """``driven(value, confirmed_ms, age_ms)``, ``unknown(...)``, ``not_driven``."""
    variants = {
        v["name"]: [f["name"] for f in v["fields"]]
        for v in doc["actuator"]["state"]["variants"]
    }
    wanted = {
        "driven": ["value", "confirmed_ms", "age_ms"],
        "unknown": ["confirmed_ms", "age_ms"],
    }
    if set(variants) != {*wanted, "not_driven"}:
        yield "$.actuator.state: variants must be driven, unknown, not_driven"
    for name, fields in wanted.items():
        if variants.get(name) != fields:
            yield f"$.actuator.state.{name}: fields must be {fields}"
    if "value" in variants.get("not_driven", []):
        yield "$.actuator.state.not_driven: must not claim a value"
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
            elif obj["name"] == "output" and device["role"] != "actuator":
                yield f"{path}: a rule output must be an actuator"


def i12_errors(doc: dict) -> Iterator[str]:
    """Error kinds are unambiguous and every mention of one exists."""
    kinds = doc["errors"]["kinds"]
    names = {kind["name"] for kind in kinds}
    owners: dict[str, str] = {}
    codes: set[int] = set()
    for kind in kinds:
        for source in kind["session_kinds"]:
            # ``board`` is the one session kind split further, by board code.
            if source != "board" and source in owners:
                yield f"session kind {source!r}: {owners[source]} and {kind['name']}"
            owners[source] = kind["name"]
        if "board_code" in kind:
            if kind["board_code"] in codes:
                yield f"board code {kind['board_code']} is used twice"
            codes.add(kind["board_code"])
    for path, obj in walk(doc):
        for key, value in obj.items():
            if key == "raises":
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
    rows = [(name, row[2]) for row in errors or [] for name in _ticked(row[0])]
    wanted = {name for name, _ in rows} | {"internal"} if rows else None
    compare("error", {k["name"] for k in doc["errors"]["kinds"]}, wanted)
    for name, effect in rows:
        kind = _named(doc["errors"]["kinds"], name)
        if kind is not None and kind["effect"] != effect:
            problems.append(f"spec: {name} has effect {effect}")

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
