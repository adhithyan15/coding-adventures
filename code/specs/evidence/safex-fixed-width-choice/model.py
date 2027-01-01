"""Finite independent PEG/regular models; no source parser or matcher imports.

This is an application-side conformance recipe, not a production compiler.
Limits price the authored tree and each evaluator visit/byte comparison. The
regular interpreter carries input endpoints, never an expanded pattern language.
"""

from dataclasses import dataclass


@dataclass(frozen=True)
class Limits:
    depth: int = 16
    nodes: int = 256
    per_choice: int = 16
    arm_edges: int = 256
    literal_bytes: int = 4096
    members: int = 256
    text_bytes: int = 4096
    work: int = 1_000_000

    def __post_init__(self):
        caps = (16, 256, 16, 256, 4096, 256, 4096, 1_000_000)
        for name, cap in zip(self.__dataclass_fields__, caps, strict=True):
            value = getattr(self, name)
            if type(value) is not int or not 0 <= value <= cap:
                raise Refusal("invalid or enlarged model limit")


class Refusal(ValueError):
    """A malformed model, unsupported width or exhausted finite budget."""


class Work:
    def __init__(self, limit):
        if type(limit) is not int or limit < 0:
            raise Refusal("invalid work bound")
        self.used = 0
        self.limit = limit

    def charge(self, amount=1):
        if amount < 0 or amount > self.limit - self.used:
            raise Refusal("model work bound")
        self.used += amount


def validate(root, limits=Limits(), *, equal_width=True):
    """Admit a closed tree before evaluation; return its fixed byte width.

    The deliberately separate unequal-width mode exists only to demonstrate
    commitment counterexamples. It does not qualify a positive fixture.
    """
    totals = {"nodes": 0, "arm_edges": 0, "literal_bytes": 0, "members": 0}

    def add(name, amount):
        totals[name] += amount
        if totals[name] > getattr(limits, name):
            raise Refusal(name + " bound")

    def visit(node, depth):
        if depth > limits.depth:
            raise Refusal("depth bound")
        add("nodes", 1)
        if type(node) is not dict or len(node) != 1:
            raise Refusal("closed node schema")
        kind, value = next(iter(node.items()))
        if kind == "literal":
            if type(value) is not str or not value:
                raise Refusal("nonempty literal required")
            if len(value) > limits.literal_bytes - totals["literal_bytes"]:
                raise Refusal("literal_bytes bound")
            try:
                size = len(value.encode("utf8"))
            except UnicodeError as error:
                raise Refusal("invalid Unicode literal") from error
            add("literal_bytes", size)
            return size
        if kind == "members":
            if type(value) is not list or not value:
                raise Refusal("nonempty membership required")
            add("members", len(value))
            if any(type(n) is not int or not 0 <= n < 128 for n in value):
                raise Refusal("ASCII membership required")
            if value != sorted(set(value)):
                raise Refusal("canonical membership required")
            return 1
        if kind not in ("sequence", "choice") or type(value) is not list:
            raise Refusal("closed node kind")
        if not value or (kind == "choice" and len(value) < 2):
            raise Refusal("nonempty sequence or multi-arm choice required")
        if kind == "choice":
            if len(value) > limits.per_choice:
                raise Refusal("per-choice arm bound")
            add("arm_edges", len(value))
        # The aggregate node limit is checked before each recursive visit;
        # reject an oversized child vector before inspecting its elements.
        if len(value) > limits.nodes - totals["nodes"]:
            raise Refusal("node bound")
        widths = [visit(child, depth + 1) for child in value]
        if kind == "choice":
            if equal_width and len(set(widths)) != 1:
                raise Refusal("unequal choice widths")
            return widths[0]
        # Python integers do not wrap. The total admitted literal/member data
        # gives a separate finite upper bound on the resulting sum.
        return sum(widths)

    width = visit(root, 1)
    if width <= 0:
        raise Refusal("positive width required")
    return width


def peg(node, data, start, work):
    """A successful choice commits before its caller's continuation runs."""
    work.charge()
    kind, value = next(iter(node.items()))
    if kind == "literal":
        literal = value.encode("utf8")
        work.charge(len(literal))
        return start + len(literal) if data.startswith(literal, start) else None
    if kind == "members":
        work.charge(len(value))
        return start + 1 if start < len(data) and data[start] in value else None
    if kind == "sequence":
        cursor = start
        for child in value:
            cursor = peg(child, data, cursor, work)
            if cursor is None:
                return None
        return cursor
    for child in value:
        endpoint = peg(child, data, start, work)
        if endpoint is not None:
            return endpoint
    return None


def regular(node, data, start, work):
    """Keep possible endpoints so a continuation can retry a previous choice."""
    work.charge()
    kind, value = next(iter(node.items()))
    if kind == "literal":
        literal = value.encode("utf8")
        work.charge(len(literal))
        return {start + len(literal)} if data.startswith(literal, start) else set()
    if kind == "members":
        work.charge(len(value))
        return {start + 1} if start < len(data) and data[start] in value else set()
    if kind == "choice":
        result = set()
        for child in value:
            result.update(regular(child, data, start, work))
        return result
    endpoints = {start}
    for child in value:
        following = set()
        for endpoint in sorted(endpoints):
            following.update(regular(child, data, endpoint, work))
        endpoints = following
        if not endpoints:
            break
    return endpoints


def expected(root, text, work, limits=Limits()):
    """Three scopes, independently interpreted at UTF-8 boundaries.

    Callers validate the immutable tree once before invoking this function.
    Every positive fixture must make the two interpreters agree at every start.
    """
    if type(text) is not str or len(text) > limits.text_bytes:
        raise Refusal("text type or character bound")
    try:
        data = text.encode("utf8")
    except UnicodeError as error:
        raise Refusal("invalid Unicode text") from error
    if len(data) > limits.text_bytes:
        raise Refusal("text byte bound")
    boundaries = [0]
    for char in text:
        boundaries.append(boundaries[-1] + len(char.encode("utf8")))
    prefix = search = None
    for start in boundaries:
        committed = peg(root, data, start, work)
        possibilities = regular(root, data, start, work)
        expected_endpoints = set() if committed is None else {committed}
        if possibilities != expected_endpoints:
            raise Refusal("PEG/regular disagreement in positive fixture")
        span = None if committed is None else [start, committed]
        if start == 0:
            prefix = span
        if search is None and span is not None:
            search = span
    return {
        "at_start": prefix,
        "whole_text": prefix if prefix and prefix[1] == len(data) else None,
        "search": search,
    }
