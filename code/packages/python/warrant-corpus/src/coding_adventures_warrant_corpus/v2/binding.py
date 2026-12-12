"""The Warrant v2 binding reader (VER04r sections 7.1 and 16.19).

A binding is inert UTF-8 text.  Its reader has three observable phases: bounded
raw bytes, line syntax, then checks that need the complete file, corpus and host.
Keep those phases separate so a malformed early line cannot be hidden by a later
missing model declaration.
"""

from __future__ import annotations

import re
from typing import Any

from .errors import KitError, Refusal
from .wtypes import Ty, check_types_table, parse_type

MAX_BINDING_BYTES = 65_536
MAX_CONTEXT_NODES = 65_536
MAX_CONTEXT_TEXT = 1_048_576
MAX_CONTEXT_DEPTH = 64

REASONS = (
    "too-large", "invalid-utf8", "bom", "cr", "control-character",
    "syntax", "unknown-directive", "duplicate-directive", "bad-value", "op-key",
    "missing-directive", "level-unknown", "level-implication", "values-name",
    "values-representation", "values-missing", "type-unknown", "type-shape",
    "type-missing", "op-unknown", "op-missing", "export-missing",
    "export-unknown", "args", "ret", "width", "errors-form", "errors-missing",
    "errors-unexpected", "errors-case", "errors-incomplete",
    "discriminator-shared", "discriminator-bare", "discriminator-unknown",
    "err-any-multi", "panics-form", "inout-param", "inout-form", "fresh",
)

ONE_ARG = frozenset(
    {"lane", "package", "module", "import", "source", "seed", "depth", "levels"}
)
SINGLE_DIRECTIVES = ONE_ARG
TYPE_KEYS = frozenset({"host", "fields", "ctors"})
OP_KEYS = frozenset(
    {"export", "args", "ret", "width", "errors", "error", "err_any", "inout", "fresh"}
)
LEVELS = frozenset(
    {
        "ir.core",
        "ir.fixed",
        "ir.tuple",
        "ir.data",
        "ir.seq",
        "ir.list",
        "ir.inout.records",
    }
)
VALUE_NAMES = frozenset(
    {
        "Bool", "U8", "U16", "U32", "U64", "I8", "I16", "I32", "I64",
        "Nat", "Bytes", "List", "Option", "Tuple",
    }
)
TYPE_HEADS = frozenset(
    {
        "Bool", "Nat", "Int", "Bytes", "List", "Option", "Result", "()",
        "U8", "U16", "U32", "U64", "I8", "I16", "I32", "I64",
    }
)
BARE_DISCRIMINATORS = frozenset({"Error", "Exception", "BaseException"})
NAME = re.compile(r"[A-Za-z_][A-Za-z0-9_]*\Z")
LANE = re.compile(r"[a-z][a-z0-9]*\Z")
PACKAGE = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]*\Z")
SEED_DECIMAL = re.compile(r"[0-9]+(?:_[0-9]+)*\Z")
SEED_HEX = re.compile(r"[0-9a-fA-F]+(?:_[0-9a-fA-F]+)*\Z")


class BindingInvalid(Exception):
    """The binding bytes violate one of the closed R85 rules."""

    code = "BindingInvalid"

    def __init__(self, reason: str) -> None:
        if reason not in REASONS:
            raise ValueError("unknown binding reason")
        super().__init__(f"BindingInvalid: {reason}")
        self.reason = reason


class BindingArgumentError(KitError):
    """The supplied corpus or host context is malformed, not a binding refusal."""

    def __init__(self) -> None:
        super().__init__("invalid binding validation context")


def _invalid(reason: str) -> None:
    raise BindingInvalid(reason)


def _argument() -> None:
    raise BindingArgumentError()


def _text_units(value: str, remaining: int) -> int:
    """Count UTF-16 code units with a bounded scan and strict scalar validation.

    Python's ``len`` is a cheap lower bound: if even its code-point count is
    over budget, refuse without encoding or walking the string. Otherwise count
    one or two units per scalar and stop at the first unit beyond the allowance.
    """
    if len(value) > remaining:
        _argument()
    units = 0
    for character in value:
        scalar = ord(character)
        if 0xD800 <= scalar <= 0xDFFF:
            _argument()
        units += 2 if scalar > 0xFFFF else 1
        if units > remaining:
            _argument()
    return units


def _snapshot(value: object) -> object:
    """Copy bounded JSON data without accepting cycles, subclasses, or aliases to state.

    The JSON loader already rejects duplicate keys, floats, invalid Unicode and
    excessive depth.  The public validator also accepts direct Python callers,
    so it applies corresponding type and resource checks before looking up fields.
    Repeated non-cyclic references are copied independently; only active cycles
    are rejected.
    """
    active: set[int] = set()
    budget = {"nodes": 0, "text": 0}

    def visit(item: object, depth: int) -> object:
        budget["nodes"] += 1
        if budget["nodes"] > MAX_CONTEXT_NODES or depth > MAX_CONTEXT_DEPTH:
            _argument()
        if item is None or type(item) is bool:
            return item
        if type(item) is str:
            budget["text"] += _text_units(
                item, MAX_CONTEXT_TEXT - budget["text"]
            )
            return item
        if type(item) is int:
            if item < -(2**53 - 1) or item > 2**53 - 1:
                _argument()
            return item
        if type(item) not in (dict, list):
            _argument()
        ident = id(item)
        if ident in active:
            _argument()
        active.add(ident)
        try:
            if type(item) is list:
                if len(item) > MAX_CONTEXT_NODES:
                    _argument()
                return [visit(child, depth + 1) for child in item]
            copied: dict[str, object] = {}
            if len(item) > MAX_CONTEXT_NODES:
                _argument()
            for key, child in item.items():
                if type(key) is not str:
                    _argument()
                budget["text"] += _text_units(
                    key, MAX_CONTEXT_TEXT - budget["text"]
                )
                copied[key] = visit(child, depth + 1)
            return copied
        finally:
            active.remove(ident)

    return visit(value, 0)


def _record(value: object) -> dict[str, object]:
    if type(value) is not dict:
        _argument()
    return value


def _unique_names(value: object) -> list[str]:
    if type(value) is not list or any(
        type(name) is not str or not name for name in value
    ):
        _argument()
    names = value
    if len(set(names)) != len(names):
        _argument()
    return names


def _host_view(raw: object) -> dict[str, Any]:
    host = _record(raw)
    expected = {"values", "exports", "discriminators", "immutable"}
    if set(host) != expected:
        _argument()
    values = _record(host["values"])
    for name, reps in values.items():
        if name not in VALUE_NAMES:
            _argument()
        _unique_names(reps)
    return {
        "values": values,
        "exports": _unique_names(host["exports"]),
        "discriminators": _unique_names(host["discriminators"]),
        "immutable": _unique_names(host["immutable"]),
    }


def _corpus_view(raw: object) -> tuple[dict, dict[str, dict[str, Any]]]:
    corpus = _record(raw)
    if set(corpus) != {"types", "ops"}:
        _argument()
    types = _record(corpus["types"])
    try:
        check_types_table(types, "corpus")
    except Refusal as error:
        raise BindingArgumentError() from error
    raw_ops = _record(corpus["ops"])
    ops: dict[str, dict[str, Any]] = {}
    for name, raw_row in raw_ops.items():
        if type(name) is not str or NAME.fullmatch(name) is None:
            _argument()
        row = _record(raw_row)
        allowed = {
            "params", "ret", "width_params", "inout", "fresh", "requires", "post_slot"
        }
        if set(row) - allowed:
            _argument()
        raw_widths = row.get("width_params", [])
        if type(raw_widths) is not list or any(
            type(item) is not str for item in raw_widths
        ):
            _argument()
        widths = raw_widths
        if len(set(widths)) != len(widths) or any(
            NAME.fullmatch(item) is None for item in widths
        ):
            _argument()
        raw_params = row.get("params")
        if type(raw_params) is not list:
            _argument()
        params: list[tuple[str, Ty]] = []
        for param in raw_params:
            if type(param) is not list or len(param) != 2:
                _argument()
            param_name, type_text = param
            if (
                type(param_name) is not str
                or NAME.fullmatch(param_name) is None
                or type(type_text) is not str
            ):
                _argument()
            try:
                parsed = parse_type(type_text, types, widths=frozenset(widths))
            except Refusal as error:
                raise BindingArgumentError() from error
            params.append((param_name, parsed))
        if len({name for name, _ in params}) != len(params):
            _argument()
        ret_text = row.get("ret")
        if type(ret_text) is not str:
            _argument()
        try:
            ret = parse_type(ret_text, types, widths=frozenset(widths))
        except Refusal as error:
            raise BindingArgumentError() from error
        raw_inout = row.get("inout", [])
        if type(raw_inout) is not list or any(
            type(name) is not str for name in raw_inout
        ):
            _argument()
        param_names = [name for name, _ in params]
        if (
            len(set(raw_inout)) != len(raw_inout)
            or any(name not in param_names for name in raw_inout)
            or [param_names.index(name) for name in raw_inout]
            != sorted(param_names.index(name) for name in raw_inout)
        ):
            _argument()
        raw_fresh = row.get("fresh", False)
        if type(raw_fresh) is not bool or (raw_fresh and raw_inout):
            _argument()
        ops[name] = {
            "params": params,
            "ret": ret,
            "widths": widths,
            "inout": raw_inout,
            "fresh": raw_fresh,
        }
    return types, ops


def _tokens(line: str, directive: str) -> list[str] | tuple[list[str], dict[str, str]]:
    if not line or line[0].isspace() or line[-1].isspace():
        _invalid("syntax")
    parts = line.split(" ")
    if any(part == "" for part in parts):
        _invalid("syntax")
    if directive in {"type", "op"}:
        if len(parts) < 2 or NAME.fullmatch(parts[1]) is None:
            _invalid("syntax")
        options: dict[str, str] = {}
        allowed = TYPE_KEYS if directive == "type" else OP_KEYS
        for token in parts[2:]:
            key, sep, value = token.partition("=")
            if not sep or not key or not value:
                _invalid("syntax")
            if key not in allowed or key in options:
                _invalid("type-shape" if directive == "type" else "op-key")
            options[key] = value
        return [parts[1]], options
    return parts[1:]


def _validate_single_line_form(directive: str, argument: str) -> None:
    """Check R79 argument syntax during the line phase, before missing fields."""
    if directive == "lane" and LANE.fullmatch(argument) is None:
        _invalid("bad-value")
    if directive == "package":
        lane_part, separator, package_part = argument.partition("/")
        if (
            not separator
            or LANE.fullmatch(lane_part) is None
            or PACKAGE.fullmatch(package_part) is None
        ):
            _invalid("bad-value")
    if directive == "module" and NAME.fullmatch(argument) is None:
        _invalid("bad-value")
    if directive == "source" and (
        argument.startswith("/")
        or "\\" in argument
        or ":" in argument
        or any(part in {"", ".."} for part in argument.split("/"))
    ):
        _invalid("bad-value")
    if directive == "seed":
        _parse_seed(argument)
    if directive == "depth" and argument not in {"full", "slim"}:
        _invalid("bad-value")
    if directive == "levels":
        levels = _comma(argument, "syntax")
        if len(set(levels)) != len(levels):
            _invalid("bad-value")


def _validate_values_line_form(args: list[str]) -> None:
    if not args:
        _invalid("syntax")
    for token in args:
        name, separator, representation = token.partition("=")
        if not separator or not name or not representation:
            _invalid("syntax")


def _parse_lines(
    text: str,
) -> tuple[dict[str, str], list[list[str]], list[tuple[str, dict[str, str]]]]:
    singles: dict[str, str] = {}
    values: list[list[str]] = []
    multi: list[tuple[str, dict[str, str]]] = []
    seen_types: set[str] = set()
    seen_ops: set[str] = set()
    for line in text.split("\n"):
        if not line or line.startswith("#"):
            continue
        if any(ord(ch) > 0x7E or ord(ch) < 0x21 and ch != " " for ch in line):
            _invalid("syntax")
        first = line.split(" ", 1)[0]
        if not first:
            _invalid("syntax")
        if first in SINGLE_DIRECTIVES:
            args = _tokens(line, first)
            if len(args) != 1:
                _invalid("syntax")
            if first in singles:
                _invalid("duplicate-directive")
            _validate_single_line_form(first, args[0])
            singles[first] = args[0]
        elif first == "values":
            args = _tokens(line, first)
            _validate_values_line_form(args)
            if values:
                _invalid("duplicate-directive")
            values.append(args)
        elif first in {"type", "op"}:
            parsed = _tokens(line, first)
            assert isinstance(parsed, tuple)
            args, options = parsed
            name = args[0]
            seen = seen_types if first == "type" else seen_ops
            if name in seen:
                _invalid("duplicate-directive")
            seen.add(name)
            multi.append((first, {"_name": name, **options}))
        else:
            _invalid("unknown-directive")
    return singles, values, multi


def _comma(raw: str, reason: str) -> list[str]:
    parts = raw.split(",")
    if any(part == "" for part in parts):
        _invalid(reason)
    return parts


def _parse_seed(raw: str) -> str:
    hexadecimal = raw.startswith("0x")
    digits = raw[2:] if hexadecimal else raw
    if not (SEED_HEX if hexadecimal else SEED_DECIMAL).fullmatch(digits):
        _invalid("bad-value")
    compact = digits.replace("_", "").lstrip("0") or "0"
    if len(compact) > (16 if hexadecimal else 20):
        _invalid("bad-value")
    value = int(compact, 16 if hexadecimal else 10)
    if value >= 2**64:
        _invalid("bad-value")
    return str(value)


def _check_levels(raw: str) -> list[str]:
    levels = _comma(raw, "syntax")
    if len(set(levels)) != len(levels):
        _invalid("bad-value")
    if any(level not in LEVELS for level in levels):
        _invalid("level-unknown")
    present = set(levels)
    if (
        present & {"ir.fixed", "ir.tuple", "ir.seq", "ir.inout.records"}
        and "ir.core" not in present
    ) or ("ir.data" in present and "ir.tuple" not in present) or (
        "ir.list" in present and "ir.data" not in present
    ):
        _invalid("level-implication")
    return sorted(levels)


def _parse_values(lines: list[list[str]], host: dict[str, Any]) -> dict[str, str]:
    values: dict[str, str] = {}
    for args in lines:
        for token in args:
            name, sep, representation = token.partition("=")
            if not sep or not name or not representation:
                _invalid("syntax")
            if name not in VALUE_NAMES or name in values:
                _invalid("values-name")
            if representation not in host["values"].get(name, []):
                _invalid("values-representation")
            values[name] = representation
    return values


def _comma_option(options: dict[str, str], key: str, reason: str) -> list[str]:
    return _comma(options[key], reason) if key in options else []


def _parse_type_lines(
    lines: list[tuple[str, dict[str, str]]], types: dict, host: dict[str, Any]
) -> dict[str, dict[str, Any]]:
    normalized: dict[str, dict[str, Any]] = {}
    for directive, opts in lines:
        if directive != "type":
            continue
        name = opts["_name"]
        row = types.get(name)
        if type(row) is not dict or row.get("kind") not in {"record", "variant"}:
            _invalid("type-unknown")
        host_name = opts.get("host")
        fields = opts.get("fields")
        ctors = opts.get("ctors")
        if host_name is None or (fields is None) == (ctors is None):
            _invalid("type-shape")
        if host_name not in host["exports"]:
            _invalid("export-unknown")
        if row["kind"] == "record":
            if ctors is not None or fields is None:
                _invalid("type-shape")
            host_fields = _comma(fields, "type-shape")
            if (
                len(host_fields) != len(row["fields"])
                or any(NAME.fullmatch(field) is None for field in host_fields)
                or len(set(host_fields)) != len(host_fields)
            ):
                _invalid("type-shape")
            normalized[name] = {"host": host_name, "fields": host_fields}
        else:
            if fields is not None or ctors is None:
                _invalid("type-shape")
            host_ctors = _comma(ctors, "type-shape")
            corpus_ctors = [entry[0] for entry in row["ctors"]]
            if (
                any(NAME.fullmatch(ctor) is None for ctor in host_ctors)
                or len(set(host_ctors)) != len(host_ctors)
                or set(host_ctors) != set(corpus_ctors)
            ):
                _invalid("type-shape")
            normalized[name] = {"host": host_name, "ctors": corpus_ctors}
    return normalized


def _collect_type(
    ty: Ty,
    types: dict,
    needed_values: set[str],
    needed_types: set[str],
    visited: set[str],
) -> None:
    head = ty.head
    if head == "Result":
        _collect_type(ty.args[0], types, needed_values, needed_types, visited)
        return
    if head in {"List", "Option"}:
        needed_values.add(head)
        _collect_type(ty.args[0], types, needed_values, needed_types, visited)
        return
    if head == "()":
        needed_values.add("Tuple")
        for child in ty.args:
            _collect_type(child, types, needed_values, needed_types, visited)
        return
    if head in TYPE_HEADS - {"Result", "List", "Option", "()"}:
        if head != "Int":
            needed_values.add(head)
        return
    if head in visited:
        return
    row = types.get(head)
    if type(row) is not dict or row.get("kind") not in {"record", "variant"}:
        _invalid("type-unknown")
    visited.add(head)
    needed_types.add(head)
    type_texts = (
        [field[1] for field in row["fields"]]
        if row["kind"] == "record"
        else [text for _ctor, payload in row["ctors"] for text in payload]
    )
    for text in type_texts:
        _collect_type(
            parse_type(text, types), types, needed_values, needed_types, visited
        )


def _mapping(
    ty: Ty, values: dict[str, str], types: dict[str, dict[str, Any]]
) -> str | None:
    if ty.head not in TYPE_HEADS:
        return types.get(ty.head, {}).get("host")
    if ty.head == "Result" or ty.head == "Int":
        return None
    key = "Tuple" if ty.head == "()" else ty.head
    return values.get(key)


def _representation_allowed(
    ty: Ty,
    representation: str,
    host: dict[str, Any],
    type_bindings: dict[str, dict[str, Any]],
) -> bool:
    if ty.head not in TYPE_HEADS:
        return type_bindings.get(ty.head, {}).get("host") == representation
    if ty.head in {"Result", "Int"}:
        return False
    key = "Tuple" if ty.head == "()" else ty.head
    return representation in host["values"].get(key, [])


def _error_cases(ty: Ty, types: dict) -> list[str] | None:
    if ty.head != "Result" or len(ty.args) != 2:
        return None
    error_name = ty.args[1].head
    row = types.get(error_name)
    if type(row) is not dict or row.get("kind") != "error":
        return None
    return row["cases"]


def _immutable_result(
    ty: Ty,
    override: str | None,
    host: dict[str, Any],
    values: dict[str, str],
    type_bindings: dict[str, dict[str, Any]],
) -> bool:
    if ty.head not in TYPE_HEADS:
        host_name = override or type_bindings.get(ty.head, {}).get("host")
        return host_name is not None and host_name in host["immutable"]
    if ty.head in {"Tuple", "List", "Option", "()"}:
        key = "Tuple" if ty.head == "()" else ty.head
        representation = override or values.get(key)
        if representation is None or representation not in host["immutable"]:
            return False
        if ty.head in {"Tuple", "()"}:
            return all(
                _immutable_result(child, None, host, values, type_bindings)
                for child in ty.args
            )
        return _immutable_result(ty.args[0], None, host, values, type_bindings)
    if ty.head in {"Result", "Int"}:
        return False
    key = ty.head
    representation = override or values.get(key)
    return representation is not None and representation in host["immutable"]


def _validate_op(
    name: str,
    options: dict[str, str],
    op: dict[str, Any],
    types: dict,
    host: dict[str, Any],
    values: dict[str, str],
    type_bindings: dict[str, dict[str, Any]],
) -> dict[str, Any]:
    export = options.get("export")
    if export is None:
        _invalid("export-missing")
    if export not in host["exports"]:
        _invalid("export-unknown")
    normalized: dict[str, Any] = {"export": export}
    if "args" in options:
        args = _comma_option(options, "args", "args")
        if len(args) != len(op["params"]) or any(
            not _representation_allowed(param_ty, representation, host, type_bindings)
            for (_param_name, param_ty), representation in zip(
                op["params"], args, strict=True
            )
        ):
            _invalid("args")
        normalized["args"] = args
    result_ty = op["ret"].args[0] if op["ret"].head == "Result" else op["ret"]
    if "ret" in options:
        if not _representation_allowed(result_ty, options["ret"], host, type_bindings):
            _invalid("ret")
        normalized["ret"] = options["ret"]
    width = options.get("width")
    if bool(op["widths"]) != (width is not None) or (
        width is not None and width not in {"implicit", "runtime"}
    ):
        _invalid("width")
    if width is not None:
        normalized["width"] = width

    errors_keys = [key for key in ("errors", "error", "err_any") if key in options]
    cases = _error_cases(op["ret"], types)
    if len(errors_keys) > 1:
        _invalid("errors-form")
    if cases is not None and not errors_keys:
        _invalid("errors-missing")
    if cases is None and errors_keys:
        _invalid("errors-unexpected")
    if errors_keys:
        key = errors_keys[0]
        raw = options[key]
        assert cases is not None
        if key == "errors":
            mapped: dict[str, str] = {}
            discriminators: set[str] = set()
            for pair in _comma(raw, "errors-case"):
                case, sep, discriminator = pair.partition(":")
                if (
                    not sep
                    or not case
                    or not discriminator
                    or case not in cases
                    or case in mapped
                ):
                    _invalid("errors-case")
                if discriminator == "panics":
                    _invalid("panics-form")
                if discriminator in BARE_DISCRIMINATORS:
                    _invalid("discriminator-bare")
                if discriminator not in host["discriminators"]:
                    _invalid("discriminator-unknown")
                if discriminator in discriminators:
                    _invalid("discriminator-shared")
                mapped[case] = discriminator
                discriminators.add(discriminator)
            if len(mapped) != len(cases):
                _invalid("errors-incomplete")
            normalized["errors"] = {case: mapped[case] for case in sorted(mapped)}
        else:
            if raw not in cases:
                _invalid("errors-case")
            if key == "err_any":
                if len(cases) > 1:
                    _invalid("err-any-multi")
                normalized["err_any"] = raw
            else:
                if len(cases) > 1:
                    _invalid("panics-form")
                if "panics" not in host["discriminators"]:
                    _invalid("discriminator-unknown")
                normalized["error"] = raw

    declared_inout = op["inout"]
    if declared_inout and "inout" not in options:
        _invalid("inout-param")
    if "inout" in options:
        mapped: dict[str, str] = {}
        for pair in _comma(options["inout"], "inout-param"):
            param, sep, form = pair.partition(":")
            if (
                not sep
                or not param
                or not form
                or param not in declared_inout
                or param in mapped
            ):
                _invalid("inout-param")
            param_type = next(
                (ty for param_name, ty in op["params"] if param_name == param), None
            )
            if param_type is None:
                _invalid("inout-param")
            if form not in {"mutable", "growable", "cell", "returned"}:
                _invalid("inout-form")
            is_bytes = param_type.head == "Bytes"
            is_cell = param_type.head in TYPE_HEADS - {
                "Int", "Bytes", "List", "Option", "Result", "()"
            }
            if (
                (form in {"mutable", "growable"} and not is_bytes)
                or (form == "cell" and not is_cell)
            ):
                _invalid("inout-form")
            mapped[param] = form
        if set(mapped) != set(declared_inout):
            _invalid("inout-param")
        normalized["inout"] = {key: mapped[key] for key in sorted(mapped)}

    fresh = options.get("fresh")
    if fresh is not None and not op["fresh"]:
        _invalid("fresh")
    if fresh is not None and fresh not in {"probe", "immutable"}:
        _invalid("fresh")
    if op["fresh"]:
        fresh = fresh or "probe"
        if fresh == "immutable" and not _immutable_result(
            result_ty,
            options.get("ret") or _mapping(result_ty, values, type_bindings),
            host,
            values,
            type_bindings,
        ):
            _invalid("fresh")
        normalized["fresh"] = fresh
    return normalized


def validate_v2_binding(
    raw_bytes: object, corpus: object, host: object
) -> dict[str, Any]:
    """Validate binding bytes against the supplied R85 corpus and host views.

    The API is pure: it does not import ``module`` or resolve ``source``. Those
    runtime checks are separate S6b runner/session responsibilities. Every
    expected binding rejection raises :class:`BindingInvalid`; malformed context
    is a :class:`BindingArgumentError` and never becomes a vector outcome.
    """
    corpus_copy = _snapshot(corpus)
    host_copy = _snapshot(host)
    types, ops = _corpus_view(corpus_copy)
    host_view = _host_view(host_copy)
    if type(raw_bytes) is not bytes:
        _argument()
    if len(raw_bytes) > MAX_BINDING_BYTES:
        _invalid("too-large")
    try:
        text = raw_bytes.decode("utf-8", errors="strict")
    except UnicodeDecodeError:
        _invalid("invalid-utf8")
    if text.startswith("\ufeff"):
        _invalid("bom")
    if "\r" in text:
        _invalid("cr")
    if any((ord(ch) < 0x20 and ch != "\n") or ord(ch) == 0x7F for ch in text):
        _invalid("control-character")

    singles, value_lines, multi = _parse_lines(text)
    for required in (
        "lane", "package", "module", "import", "source", "seed", "depth", "levels"
    ):
        if required not in singles:
            _invalid("missing-directive")
    lane = singles["lane"]
    package = singles["package"]
    module = singles["module"]
    import_name = singles["import"]
    source = singles["source"]
    depth = singles["depth"]
    seed = _parse_seed(singles["seed"])
    levels = _check_levels(singles["levels"])
    if LANE.fullmatch(lane) is None or "/" not in package:
        _invalid("bad-value")
    package_lane, _, package_name = package.partition("/")
    if package_lane != lane or PACKAGE.fullmatch(package_name) is None:
        _invalid("bad-value")
    if NAME.fullmatch(module) is None or not import_name:
        _invalid("bad-value")
    if (
        not source
        or source.startswith("/")
        or "\\" in source
        or ":" in source
        or any(part in {"", ".."} for part in source.split("/"))
    ):
        _invalid("bad-value")
    if depth not in {"slim", "full"}:
        _invalid("bad-value")

    values = _parse_values(value_lines, host_view)
    type_lines = [entry for entry in multi if entry[0] == "type"]
    op_lines: dict[str, dict[str, str]] = {}
    for directive, options in multi:
        if directive == "op":
            op_lines[options["_name"]] = {
                key: value for key, value in options.items() if key != "_name"
            }
    type_bindings = _parse_type_lines(type_lines, types, host_view)
    needed_values: set[str] = set()
    needed_types: set[str] = set()
    visited_types: set[str] = set()
    for op in ops.values():
        for _name, ty in op["params"]:
            _collect_type(ty, types, needed_values, needed_types, visited_types)
        result_ty = op["ret"].args[0] if op["ret"].head == "Result" else op["ret"]
        _collect_type(result_ty, types, needed_values, needed_types, visited_types)
    if needed_types - set(type_bindings):
        _invalid("type-missing")
    if needed_values - set(values):
        _invalid("values-missing")
    if set(op_lines) - set(ops):
        _invalid("op-unknown")
    if set(ops) - set(op_lines):
        _invalid("op-missing")
    normalized_ops = {
        name: _validate_op(
            name, op_lines[name], op, types, host_view, values, type_bindings
        )
        for name, op in ops.items()
    }
    return {
        "lane": lane,
        "package": package,
        "module": module,
        "import": import_name,
        "source": source,
        "depth": depth,
        "seed": seed,
        "levels": levels,
        "values": {key: values[key] for key in sorted(values)},
        "types": {key: type_bindings[key] for key in sorted(type_bindings)},
        "ops": {key: normalized_ops[key] for key in sorted(normalized_ops)},
    }
