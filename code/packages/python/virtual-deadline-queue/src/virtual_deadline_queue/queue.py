"""A bounded virtual deadline queue with replayable, atomic transitions.

The queue owns only data. It never waits, reads a clock, calls a callback, or
decides what an expired timer should do. Its caller supplies absolute virtual
time and receives detached records in deterministic deadline order.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from decimal import Decimal

MAX_SAFE_INTEGER = 9_007_199_254_740_991
MAX_CAPACITY = 10_000
MAX_HISTORY_OPERATIONS = 10_000
MAX_JSON_DEPTH = 64
MAX_JSON_NODES = 100_000
MAX_STRING_UNITS = 1_000_000

type JsonValue = (
    None | bool | int | float | str | list[JsonValue] | dict[str, JsonValue]
)
type JsonInput = JsonValue | Decimal


class QueueError(ValueError):
    """A constructor or restore failure with a stable contract error code."""

    def __init__(self, code: str) -> None:
        super().__init__(code)
        self.code = code


class _InvalidJson(ValueError):
    """An untrusted value is outside the bounded JSON domain."""


@dataclass(frozen=True, slots=True)
class _Metrics:
    """Subtree cost used to check a whole snapshot without rescanning history."""

    nodes: int
    text_units: int
    depth: int


@dataclass(frozen=True, slots=True)
class _Timer:
    timer_id: int
    deadline: int
    payload: JsonValue
    metrics: _Metrics

    def value(self) -> dict[str, JsonValue]:
        return {
            "timerId": self.timer_id,
            "deadline": self.deadline,
            "payload": self.payload,
        }


@dataclass(frozen=True, slots=True)
class _HistoryEntry:
    request: dict[str, JsonValue]
    metrics: _Metrics


class _Aggregate:
    """Constant-time add/remove and bounded-depth maximum for child trees."""

    __slots__ = ("nodes", "text_units", "count", "_depth_counts")

    def __init__(self) -> None:
        self.nodes = 0
        self.text_units = 0
        self.count = 0
        self._depth_counts = [0] * (MAX_JSON_DEPTH + 1)

    def copy(self) -> _Aggregate:
        result = _Aggregate()
        result.nodes = self.nodes
        result.text_units = self.text_units
        result.count = self.count
        result._depth_counts = self._depth_counts.copy()
        return result

    def add(self, metrics: _Metrics) -> None:
        self.nodes += metrics.nodes
        self.text_units += metrics.text_units
        self.count += 1
        self._depth_counts[metrics.depth] += 1

    def remove(self, metrics: _Metrics) -> None:
        self.nodes -= metrics.nodes
        self.text_units -= metrics.text_units
        self.count -= 1
        self._depth_counts[metrics.depth] -= 1

    @property
    def max_depth(self) -> int:
        for depth in range(MAX_JSON_DEPTH, -1, -1):
            if self._depth_counts[depth]:
                return depth
        return 0


def _utf16_units(value: str) -> int:
    """Count code units, treating a lone surrogate as one unit."""
    return len(value.encode("utf-16-le", errors="surrogatepass")) // 2


def _normalize_json(
    value: object,
    *,
    depth: int = 0,
    nodes: list[int] | None = None,
    active: set[int] | None = None,
) -> tuple[JsonInput, _Metrics]:
    """Copy JSON values while enforcing per-value portable structural bounds."""
    if nodes is None:
        nodes = [0]
    if active is None:
        active = set()
    if depth > MAX_JSON_DEPTH:
        raise _InvalidJson("maximum depth exceeded")
    nodes[0] += 1
    if nodes[0] > MAX_JSON_NODES:
        raise _InvalidJson("maximum node count exceeded")

    value_type = type(value)
    if value is None or value_type is bool:
        return value, _Metrics(1, 0, 0)
    if value_type is int:
        try:
            numeric = float(value)
        except OverflowError as error:
            raise _InvalidJson("integer is not finite as binary64") from error
        if not math.isfinite(numeric):
            raise _InvalidJson("integer is not finite as binary64")
        if abs(value) <= MAX_SAFE_INTEGER:
            return value, _Metrics(1, 0, 0)
        return numeric, _Metrics(1, 0, 0)
    if value_type is float:
        if not math.isfinite(value):
            raise _InvalidJson("number must be finite")
        if value == 0:
            return 0, _Metrics(1, 0, 0)
        if value.is_integer() and abs(value) <= MAX_SAFE_INTEGER:
            return int(value), _Metrics(1, 0, 0)
        return value, _Metrics(1, 0, 0)
    if value_type is Decimal:
        if not value.is_finite():
            raise _InvalidJson("number must be finite")
        try:
            numeric = float(value)
        except OverflowError as error:
            raise _InvalidJson("number is not finite as binary64") from error
        if not math.isfinite(numeric):
            raise _InvalidJson("number is not finite as binary64")
        # Keep the exact decimal token until an operation field is validated.
        # This prevents a fractional token near MAX_SAFE_INTEGER from rounding
        # to an apparently integral float before the range check.
        return value, _Metrics(1, 0, 0)
    if value_type is str:
        units = _utf16_units(value)
        if units > MAX_STRING_UNITS:
            raise _InvalidJson("string exceeds maximum length")
        return value, _Metrics(1, units, 0)

    if value_type is list or value_type is dict:
        identity = id(value)
        if identity in active:
            raise _InvalidJson("cyclic values are not JSON")
        if len(value) > MAX_JSON_NODES:
            raise _InvalidJson("container exceeds maximum node count")
        active.add(identity)
        try:
            total_nodes = 1
            total_text = 0
            child_depth = 0
            if value_type is list:
                result_list: list[JsonInput] = []
                for item in value:
                    copied, metrics = _normalize_json(
                        item, depth=depth + 1, nodes=nodes, active=active
                    )
                    result_list.append(copied)
                    total_nodes += metrics.nodes
                    total_text += metrics.text_units
                    child_depth = max(child_depth, metrics.depth + 1)
                return result_list, _Metrics(total_nodes, total_text, child_depth)

            result_record: dict[str, JsonInput] = {}
            if any(type(key) is not str for key in value):
                raise _InvalidJson("record keys must be strings")
            for key in sorted(value):
                key_units = _utf16_units(key)
                if key_units > MAX_STRING_UNITS:
                    raise _InvalidJson("key exceeds maximum length")
                copied, metrics = _normalize_json(
                    value[key], depth=depth + 1, nodes=nodes, active=active
                )
                result_record[key] = copied
                total_nodes += metrics.nodes
                total_text += key_units + metrics.text_units
                child_depth = max(child_depth, metrics.depth + 1)
            return result_record, _Metrics(total_nodes, total_text, child_depth)
        finally:
            active.remove(identity)
    raise _InvalidJson("value is not a JSON value")


def _measure_json(value: JsonValue) -> _Metrics:
    """Measure a value that has already passed `_normalize_json`."""
    if value is None or type(value) in (bool, int, float):
        return _Metrics(1, 0, 0)
    if type(value) is str:
        return _Metrics(1, _utf16_units(value), 0)
    if type(value) is list:
        children = [_measure_json(item) for item in value]
        return _Metrics(
            1 + sum(item.nodes for item in children),
            sum(item.text_units for item in children),
            max((item.depth + 1 for item in children), default=0),
        )
    if type(value) is dict:
        children = [(key, _measure_json(item)) for key, item in value.items()]
        return _Metrics(
            1 + sum(item.nodes for _, item in children),
            sum(_utf16_units(key) + item.text_units for key, item in children),
            max((item.depth + 1 for _, item in children), default=0),
        )
    raise AssertionError("metrics require normalized JSON")


def _safe_integer(value: object, *, minimum: int) -> int | None:
    """Accept exact integral JSON numbers, but never Python booleans."""
    if type(value) is Decimal:
        if not value.is_finite() or value != value.to_integral_value():
            return None
        if value < minimum or value > MAX_SAFE_INTEGER:
            return None
        return int(value)
    if type(value) is int:
        return value if minimum <= value <= MAX_SAFE_INTEGER else None
    if type(value) is float and math.isfinite(value) and value.is_integer():
        integer = int(value)
        return integer if minimum <= integer <= MAX_SAFE_INTEGER else None
    return None


def _payload_binary64(value: JsonInput) -> JsonValue:
    """Normalize exact Decimal parser tokens to their JSON binary64 value."""
    if type(value) is Decimal:
        number = float(value)
        if not math.isfinite(number):
            raise _InvalidJson("number is not finite as binary64")
        if value.is_zero() or number == 0:
            return 0
        if number.is_integer() and abs(number) <= MAX_SAFE_INTEGER:
            return int(number)
        return number
    if type(value) is list:
        return [_payload_binary64(item) for item in value]
    if type(value) is dict:
        return {key: _payload_binary64(item) for key, item in value.items()}
    return value


def _snapshot_metrics(timers: _Aggregate, history: _Aggregate) -> tuple[int, int]:
    """Return complete snapshot node count and depth from cached subtrees."""
    timer_depth = 0 if not timers.count else timers.max_depth + 1
    history_depth = 0 if not history.count else history.max_depth + 1
    # Root record, four scalar fields, and two list roots are seven nodes.
    nodes = 7 + timers.nodes + history.nodes
    depth = 1 + max(timer_depth, history_depth)
    return nodes, depth


class TimerQueue:
    """Pure timer state with exact failure atomicity and portable snapshots.

    The only clock is the caller-supplied absolute `to` value in an advance
    request. Every returned dictionary and snapshot is a detached JSON copy.
    """

    __slots__ = (
        "_capacity",
        "_now",
        "_next_id",
        "_timers",
        "_history",
        "_timer_metrics",
        "_history_metrics",
    )

    def __init__(self, capacity: object) -> None:
        parsed = _safe_integer(capacity, minimum=1)
        if parsed is None or parsed > MAX_CAPACITY:
            raise QueueError("E_INVALID_CAPACITY")
        self._capacity = parsed
        self._now = 0
        self._next_id = 1
        self._timers: list[_Timer] = []
        self._history: list[_HistoryEntry] = []
        self._timer_metrics = _Aggregate()
        self._history_metrics = _Aggregate()
        self._check_candidate(self._timer_metrics, self._history_metrics)

    @property
    def now(self) -> int:
        """Current explicit virtual time."""
        return self._now

    @property
    def capacity(self) -> int:
        """Maximum number of simultaneously active timers."""
        return self._capacity

    def snapshot(self) -> dict[str, JsonValue]:
        """Return a detached, versioned snapshot of the complete queue state."""
        value: dict[str, JsonValue] = {
            "version": 1,
            "capacity": self._capacity,
            "now": self._now,
            "nextTimerId": self._next_id,
            "timers": [timer.value() for timer in self._timers],
            "history": [entry.request for entry in self._history],
        }
        copied, _ = _normalize_json(value)
        assert type(copied) is dict
        return copied

    def apply(self, request: object) -> dict[str, JsonValue]:
        """Apply one request and return `{ok: ...}` or an atomic error record."""
        try:
            copied, _ = _normalize_json(request)
            normalized = self._normalize_request(copied)
        except _InvalidJson:
            return {"error": "E_INVALID_REQUEST", "unchanged": True}

        kind = normalized["kind"]
        if kind == "schedule":
            result = self._schedule(normalized)
        elif kind == "cancel":
            result = self._cancel(normalized)
        else:
            result = self._advance(normalized)
        detached, _ = _normalize_json(result)
        assert type(detached) is dict
        return detached

    def _normalize_request(self, value: JsonInput) -> dict[str, JsonValue]:
        if type(value) is not dict or type(value.get("kind")) is not str:
            raise _InvalidJson("request must be a record with a kind")
        kind = value["kind"]
        if kind == "schedule":
            if set(value) != {"kind", "delay", "payload"}:
                raise _InvalidJson("schedule request has the wrong fields")
            delay = _safe_integer(value["delay"], minimum=1)
            if delay is None:
                raise _InvalidJson("delay must be a positive safe integer")
            return {
                "kind": kind,
                "delay": delay,
                "payload": _payload_binary64(value["payload"]),
            }
        if kind == "cancel":
            if set(value) != {"kind", "timerId"}:
                raise _InvalidJson("cancel request has the wrong fields")
            timer_id = _safe_integer(value["timerId"], minimum=1)
            if timer_id is None:
                raise _InvalidJson("timerId must be a positive safe integer")
            return {"kind": kind, "timerId": timer_id}
        if kind == "advance":
            if set(value) != {"kind", "to"}:
                raise _InvalidJson("advance request has the wrong fields")
            target = _safe_integer(value["to"], minimum=0)
            if target is None:
                raise _InvalidJson("to must be a nonnegative safe integer")
            return {"kind": kind, "to": target}
        raise _InvalidJson("unknown request kind")

    def _check_candidate(self, timers: _Aggregate, history: _Aggregate) -> None:
        nodes, depth = _snapshot_metrics(timers, history)
        if nodes > MAX_JSON_NODES or depth > MAX_JSON_DEPTH:
            raise _InvalidJson("candidate snapshot exceeds structural bounds")

    def _record_candidate(
        self,
        request: dict[str, JsonValue],
        timers: _Aggregate,
    ) -> tuple[_HistoryEntry, _Aggregate] | None:
        if len(self._history) >= MAX_HISTORY_OPERATIONS:
            return None
        metrics = _measure_json(request)
        history = self._history_metrics.copy()
        history.add(metrics)
        try:
            self._check_candidate(timers, history)
        except _InvalidJson:
            return None
        return _HistoryEntry(request, metrics), history

    @staticmethod
    def _measure_timer(timer_id: int, deadline: int, payload: JsonValue) -> _Metrics:
        record = {
            "timerId": timer_id,
            "deadline": deadline,
            "payload": payload,
        }
        return _measure_json(record)

    def _schedule(self, request: dict[str, JsonValue]) -> dict[str, JsonValue]:
        delay = request["delay"]
        assert type(delay) is int
        deadline = self._now + delay
        if deadline > MAX_SAFE_INTEGER:
            return {"error": "E_DEADLINE_EXHAUSTED", "unchanged": True}
        if len(self._timers) >= self._capacity:
            return {"error": "E_CAPACITY_EXHAUSTED", "unchanged": True}

        timer = _Timer(
            self._next_id,
            deadline,
            request["payload"],
            self._measure_timer(self._next_id, deadline, request["payload"]),
        )
        timers = self._timer_metrics.copy()
        timers.add(timer.metrics)
        candidate = self._record_candidate(request, timers)
        if candidate is None:
            return {"error": "E_LIMIT_EXCEEDED", "unchanged": True}
        history_entry, history_metrics = candidate

        self._timers.append(timer)
        self._timers.sort(key=lambda item: (item.deadline, item.timer_id))
        self._history.append(history_entry)
        self._timer_metrics = timers
        self._history_metrics = history_metrics
        self._next_id += 1
        return {"ok": {"timerId": timer.timer_id, "deadline": deadline}}

    def _cancel(self, request: dict[str, JsonValue]) -> dict[str, JsonValue]:
        timer_id = request["timerId"]
        assert type(timer_id) is int
        timer = next((item for item in self._timers if item.timer_id == timer_id), None)
        if timer is None:
            return {"error": "E_TIMER_UNKNOWN", "unchanged": True}

        timers = self._timer_metrics.copy()
        timers.remove(timer.metrics)
        candidate = self._record_candidate(request, timers)
        if candidate is None:
            return {"error": "E_LIMIT_EXCEEDED", "unchanged": True}
        history_entry, history_metrics = candidate

        self._timers = [item for item in self._timers if item.timer_id != timer_id]
        self._history.append(history_entry)
        self._timer_metrics = timers
        self._history_metrics = history_metrics
        return {"ok": {"timerId": timer_id, "cancelled": True}}

    def _advance(self, request: dict[str, JsonValue]) -> dict[str, JsonValue]:
        target = request["to"]
        assert type(target) is int
        if target < self._now:
            return {"error": "E_TIME_REVERSED", "unchanged": True}

        expired = [timer for timer in self._timers if timer.deadline <= target]
        timers = self._timer_metrics.copy()
        for timer in expired:
            timers.remove(timer.metrics)
        candidate = self._record_candidate(request, timers)
        if candidate is None:
            return {"error": "E_LIMIT_EXCEEDED", "unchanged": True}
        history_entry, history_metrics = candidate

        response = {
            "ok": {
                "now": target,
                "expired": [timer.value() for timer in expired],
            }
        }
        try:
            detached_response, _ = _normalize_json(response)
        except _InvalidJson:
            return {"error": "E_LIMIT_EXCEEDED", "unchanged": True}
        assert type(detached_response) is dict

        self._now = target
        expired_ids = {timer.timer_id for timer in expired}
        self._timers = [
            timer for timer in self._timers if timer.timer_id not in expired_ids
        ]
        self._history.append(history_entry)
        self._timer_metrics = timers
        self._history_metrics = history_metrics
        return detached_response

    @classmethod
    def restore(cls, snapshot: object) -> TimerQueue:
        """Validate and replay a snapshot before returning an independent queue."""
        try:
            copied, _ = _normalize_json(snapshot)
            if type(copied) is not dict or set(copied) != {
                "version",
                "capacity",
                "now",
                "nextTimerId",
                "timers",
                "history",
            }:
                raise _InvalidJson("snapshot envelope has the wrong fields")
            version = _safe_integer(copied["version"], minimum=1)
            capacity = _safe_integer(copied["capacity"], minimum=1)
            now = _safe_integer(copied["now"], minimum=0)
            next_id = _safe_integer(copied["nextTimerId"], minimum=1)
            if (
                version != 1
                or capacity is None
                or capacity > MAX_CAPACITY
                or now is None
                or next_id is None
                or type(copied["timers"]) is not list
                or type(copied["history"]) is not list
                or len(copied["history"]) > MAX_HISTORY_OPERATIONS
            ):
                raise _InvalidJson("snapshot metadata is invalid")
            for timer in copied["timers"]:
                if type(timer) is not dict or set(timer) != {
                    "timerId",
                    "deadline",
                    "payload",
                }:
                    raise _InvalidJson("timer record has the wrong fields")
                if (
                    _safe_integer(timer["timerId"], minimum=1) is None
                    or _safe_integer(timer["deadline"], minimum=0) is None
                ):
                    raise _InvalidJson(
                        "timer identifiers and deadlines must be exact integers"
                    )

            queue = cls(capacity)
            for request in copied["history"]:
                result = queue.apply(request)
                if "ok" not in result:
                    raise _InvalidJson("snapshot history contains a rejected request")
            if not _json_equal(queue.snapshot(), copied):
                raise _InvalidJson("snapshot does not match replayed history")
            return queue
        except _InvalidJson as error:
            raise QueueError("E_INVALID_SNAPSHOT") from error


def _json_equal(left: object, right: object) -> bool:
    """Compare JSON structurally while keeping booleans distinct from numbers."""
    if type(left) is dict and type(right) is dict:
        return left.keys() == right.keys() and all(
            _json_equal(left[key], right[key]) for key in left
        )
    if type(left) is list and type(right) is list:
        return len(left) == len(right) and all(
            _json_equal(a, b) for a, b in zip(left, right, strict=True)
        )
    if type(left) is bool or type(right) is bool:
        return type(left) is bool and type(right) is bool and left is right
    if type(left) in (int, float, Decimal) and type(right) in (int, float, Decimal):
        return float(left) == float(right)
    return type(left) is type(right) and left == right


__all__ = [
    "MAX_HISTORY_OPERATIONS",
    "MAX_JSON_DEPTH",
    "MAX_JSON_NODES",
    "MAX_SAFE_INTEGER",
    "QueueError",
    "TimerQueue",
]
