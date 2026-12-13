"""Pure bounded strict JSON policy shared by diagnostic data consumers.

Limits are explicit consumer policy with absolute ceilings. The small scanner
counts containers/separators outside strings before the standard JSON parser
allocates a tree. It does not replace JSON grammar validation or schema checks.
No file, process, network, environment or backend is acquired here.
"""

from __future__ import annotations

import json

MAX_BYTES = 16 * 1024 * 1024
MAX_DEPTH = 32
MAX_NODES = 100000
MAX_INTEGER_CHARS = 4300


class JSONError(Exception):
    """Fixed refusal without input text, provider data or paths."""


def _pairs(items):
    result = {}
    for key, value in items:
        if key in result:
            raise JSONError("diagnostic JSON has duplicate fields")
        result[key] = value
    return result


def _numeric(_):
    raise JSONError("diagnostic JSON numeric values are unsupported")


def _integer(token):
    # Do not rely on a process-global Python integer-conversion setting. All
    # supported schema counters are much smaller, and still need their own
    # semantic bounds after parsing. This cap also works if that setting is off.
    if len(token) > MAX_INTEGER_CHARS:
        raise JSONError("diagnostic JSON integer token exceeds bound")
    return int(token)


def decode_json(payload, *, max_bytes, max_depth, max_nodes):
    for value, ceiling in ((max_bytes, MAX_BYTES), (max_depth, MAX_DEPTH), (max_nodes, MAX_NODES)):
        if type(value) is not int or not 0 < value <= ceiling:
            raise JSONError("diagnostic JSON limits are unsupported")
    if type(payload) is not bytes or not payload or len(payload) > max_bytes:
        raise JSONError("diagnostic JSON bytes exceed profile bounds")
    try:
        text = payload.decode("utf-8")
        inside = escaped = False
        depth = nodes = 0
        for char in text:
            if inside:
                if escaped:
                    escaped = False
                elif char == "\\":
                    escaped = True
                elif char == '"':
                    inside = False
            elif char == '"':
                inside = True
            elif char in "[{":
                depth += 1
                nodes += 1
            elif char in "]}":
                depth -= 1
            elif char in ",:":
                nodes += 1
            if depth > max_depth or nodes > max_nodes:
                raise JSONError("diagnostic JSON structure exceeds profile bounds")
        return json.loads(text, object_pairs_hook=_pairs, parse_constant=_numeric,
                          parse_float=_numeric, parse_int=_integer)
    except (UnicodeError, ValueError, RecursionError):
        raise JSONError("diagnostic JSON is unsupported") from None
