"""Compose process sleeping with an explicit virtual deadline queue."""

from __future__ import annotations

import math
from decimal import Decimal

from process_table import ProcessTable, ProcessTableError
from virtual_deadline_queue import QueueError, TimerQueue

MAX_SAFE_INTEGER = 9_007_199_254_740_991
MAX_JSON_DEPTH = 64
MAX_JSON_NODES = 100_000
MAX_STRING_UNITS = 1_000_000
MAX_HISTORY = 10_000
PROFILE_ID = "process-sleeper-wakeup-v1"

type JsonValue = (
    None | bool | int | float | str | list[JsonValue] | dict[str, JsonValue]
)


class SleeperWakeupError(ValueError):
    """A malformed constructor or composed snapshot with a stable code."""

    def __init__(self, code: str) -> None:
        super().__init__(code)
        self.code = code


class _InvalidJson(ValueError):
    """Internal marker for values outside the shared finite JSON boundary."""


def _utf16_units(value: str) -> int:
    return len(value.encode("utf-16-le", errors="surrogatepass")) // 2


def _copy_json(
    value: object,
    *,
    depth: int = 0,
    nodes: list[int] | None = None,
    active: set[int] | None = None,
) -> JsonValue:
    """Return detached bounded JSON data without trusting Python object types."""
    if nodes is None:
        nodes = [0]
    if active is None:
        active = set()
    if depth > MAX_JSON_DEPTH:
        raise _InvalidJson("maximum nesting depth exceeded")
    nodes[0] += 1
    if nodes[0] > MAX_JSON_NODES:
        raise _InvalidJson("maximum node count exceeded")

    value_type = type(value)
    if value is None or value_type is bool:
        return value  # type: ignore[return-value]
    if value_type is int:
        try:
            if not math.isfinite(float(value)):
                raise _InvalidJson("integer is not finite as binary64")
        except OverflowError as error:
            raise _InvalidJson("integer is not finite as binary64") from error
        return value
    if value_type is float:
        if not math.isfinite(value):
            raise _InvalidJson("number must be finite")
        return 0.0 if value == 0.0 else value
    if value_type is Decimal:
        if not value.is_finite():
            raise _InvalidJson("number must be finite")
        try:
            numeric = float(value)
        except (OverflowError, ValueError) as error:
            raise _InvalidJson("number is not finite as binary64") from error
        if not math.isfinite(numeric):
            raise _InvalidJson("number is not finite as binary64")
        # Preserve the exact token until operation fields are checked.
        return value  # type: ignore[return-value]
    if value_type is str:
        if _utf16_units(value) > MAX_STRING_UNITS:
            raise _InvalidJson("string exceeds maximum UTF-16 length")
        return value
    if value_type is list:
        if len(value) > MAX_JSON_NODES:
            raise _InvalidJson("array exceeds maximum node count")
        identity = id(value)
        if identity in active:
            raise _InvalidJson("cyclic arrays are not JSON")
        active.add(identity)
        try:
            return [
                _copy_json(item, depth=depth + 1, nodes=nodes, active=active)
                for item in value
            ]
        finally:
            active.remove(identity)
    if value_type is dict:
        if len(value) > MAX_JSON_NODES:
            raise _InvalidJson("object exceeds maximum node count")
        if any(type(key) is not str for key in value):
            raise _InvalidJson("object keys must be strings")
        identity = id(value)
        if identity in active:
            raise _InvalidJson("cyclic objects are not JSON")
        active.add(identity)
        try:
            result: dict[str, JsonValue] = {}
            for key in sorted(value):
                if _utf16_units(key) > MAX_STRING_UNITS:
                    raise _InvalidJson("object key exceeds maximum length")
                result[key] = _copy_json(
                    value[key], depth=depth + 1, nodes=nodes, active=active
                )
            return result
        finally:
            active.remove(identity)
    raise _InvalidJson("value is not plain JSON data")


def _safe_integer(value: object, *, minimum: int) -> int | None:
    """Accept exact integral spellings while rejecting booleans and rounding."""
    value_type = type(value)
    if value_type is int:
        parsed = value
    elif value_type is float:
        if not math.isfinite(value) or not value.is_integer():
            return None
        parsed = int(value)
    elif value_type is Decimal:
        if not value.is_finite() or value != value.to_integral_value():
            return None
        try:
            parsed = int(value)
        except (OverflowError, ValueError):
            return None
    else:
        return None
    if not minimum <= parsed <= MAX_SAFE_INTEGER:
        return None
    return parsed


def _exact_keys(value: object, expected: set[str]) -> bool:
    return type(value) is dict and set(value) == expected


def _materialize_decimals(value: JsonValue) -> JsonValue:
    """Apply the shared binary64 model to non-integer JSON payload numbers."""
    if type(value) is Decimal:
        number = float(value)
        if not math.isfinite(number):
            raise _InvalidJson("number is not finite as binary64")
        return 0.0 if number == 0.0 else number
    if type(value) is list:
        return [_materialize_decimals(item) for item in value]
    if type(value) is dict:
        return {key: _materialize_decimals(item) for key, item in value.items()}
    return value


def _normalise_process_snapshot(value: object) -> dict[str, JsonValue]:
    """Canonicalize only HOS04a integer fields before its strict restore API."""
    if not _exact_keys(value, {"version", "config", "nextPid", "records"}):
        raise _InvalidJson("invalid process table snapshot shape")
    raw = value
    config = raw.get("config")
    records = raw.get("records")
    if not _exact_keys(config, {"capacity", "pidLimit"}) or type(records) is not list:
        raise _InvalidJson("invalid process table snapshot members")
    copied = _copy_json(raw)
    copied = _materialize_decimals(copied)
    assert type(copied) is dict and type(copied["config"]) is dict
    normalized = copied
    config_copy = normalized["config"]
    assert type(config_copy) is dict
    for field, minimum in (("capacity", 1), ("pidLimit", 1)):
        parsed = _safe_integer(config[field], minimum=minimum)
        if parsed is None:
            raise _InvalidJson(f"invalid process table {field}")
        config_copy[field] = parsed
    version = _safe_integer(raw["version"], minimum=1)
    if version is None:
        raise _InvalidJson("invalid process table version")
    normalized["version"] = version
    next_pid = raw["nextPid"]
    if next_pid is not None:
        parsed_next = _safe_integer(next_pid, minimum=1)
        if parsed_next is None:
            raise _InvalidJson("invalid next PID")
        normalized["nextPid"] = parsed_next
    normalized_records = normalized["records"]
    assert type(normalized_records) is list
    for raw_record, record in zip(records, normalized_records, strict=True):
        if not _exact_keys(raw_record, {"pid", "parentPid", "state", "exitResult"}):
            raise _InvalidJson("invalid process record shape")
        assert type(record) is dict
        pid = _safe_integer(raw_record["pid"], minimum=1)
        if pid is None:
            raise _InvalidJson("invalid PID")
        record["pid"] = pid
        parent = raw_record["parentPid"]
        if parent is not None:
            parsed_parent = _safe_integer(parent, minimum=1)
            if parsed_parent is None:
                raise _InvalidJson("invalid parent PID")
            record["parentPid"] = parsed_parent
    return normalized


def _json_equal(left: object, right: object) -> bool:
    """Compare JSON recursively without conflating booleans and numbers."""
    if type(left) is dict and type(right) is dict:
        return left.keys() == right.keys() and all(
            _json_equal(left[key], right[key]) for key in left
        )
    if type(left) is list and type(right) is list:
        return len(left) == len(right) and all(
            _json_equal(left_item, right_item)
            for left_item, right_item in zip(left, right, strict=True)
        )
    if type(left) is bool or type(right) is bool:
        return type(left) is bool and type(right) is bool and left == right
    numeric_types = (int, float, Decimal)
    if type(left) in numeric_types and type(right) in numeric_types:
        return left == right
    return type(left) is type(right) and left == right


class SleeperWakeupProfile:
    """Pure detached reducer for process sleep and explicit clock advance."""

    __slots__ = ("_initial_process", "_initial_queue", "_process", "_queue", "_history")

    def __init__(self, process_snapshot: object, timer_snapshot: object) -> None:
        try:
            process_data = _normalise_process_snapshot(process_snapshot)
            queue_data = _copy_json(timer_snapshot)
            process = ProcessTable.from_snapshot(process_data)
            queue = TimerQueue.restore(queue_data)
        except (ProcessTableError, QueueError, _InvalidJson, TypeError) as error:
            raise SleeperWakeupError("E_INVALID_SNAPSHOT") from error
        queue_snapshot = queue.snapshot()
        if (
            queue.now != 0
            or queue_snapshot["timers"] != []
            or queue_snapshot["history"] != []
        ):
            raise SleeperWakeupError("E_INVALID_SNAPSHOT")
        self._initial_process = process.snapshot()
        self._initial_queue = queue.snapshot()
        self._process = process
        self._queue = queue
        self._history: list[dict[str, JsonValue]] = []
        self.snapshot()

    @classmethod
    def _from_state(
        cls,
        initial_process: dict[str, JsonValue],
        initial_queue: dict[str, JsonValue],
        process: ProcessTable,
        queue: TimerQueue,
        history: list[dict[str, JsonValue]],
    ) -> SleeperWakeupProfile:
        instance = cls.__new__(cls)
        instance._initial_process = initial_process
        instance._initial_queue = initial_queue
        instance._process = process
        instance._queue = queue
        instance._history = history
        return instance

    def snapshot(self) -> dict[str, JsonValue]:
        """Return a detached composed snapshot with exact contract field names."""
        value: dict[str, JsonValue] = {
            "version": 1,
            "profile": PROFILE_ID,
            "initial": {
                "processTable": self._initial_process,
                "timerQueue": self._initial_queue,
            },
            "current": {
                "processTable": self._process.snapshot(),
                "timerQueue": self._queue.snapshot(),
            },
            "history": self._history,
        }
        try:
            copied = _copy_json(value)
        except _InvalidJson as error:
            raise SleeperWakeupError("E_LIMIT_EXCEEDED") from error
        assert type(copied) is dict
        return copied

    def apply(self, request: object) -> dict[str, JsonValue]:
        """Apply one profile request; every rejection leaves full state intact."""
        try:
            normalized = self._normalize_request(request)
        except _InvalidJson:
            return {"error": "E_INVALID_REQUEST", "unchanged": True}

        try:
            self._validate_associations(self._process, self._queue)
        except _InvalidJson:
            return {"error": "E_INVALID_ASSOCIATION", "unchanged": True}

        candidate_process = ProcessTable.from_snapshot(self._process.snapshot())
        candidate_queue = TimerQueue.restore(self._queue.snapshot())
        if normalized["kind"] == "process.sleep":
            return self._sleep(normalized, candidate_process, candidate_queue)
        return self._advance(normalized, candidate_process, candidate_queue)

    @staticmethod
    def _normalize_request(request: object) -> dict[str, JsonValue]:
        if type(request) is not dict:
            raise _InvalidJson("request must be a plain object")
        raw = request
        kind = raw.get("kind")
        if type(kind) is not str:
            raise _InvalidJson("request kind must be a string")
        if kind == "process.sleep":
            if set(raw) != {"kind", "pid", "delay"}:
                raise _InvalidJson("sleep request has the wrong keys")
            pid = _safe_integer(raw["pid"], minimum=1)
            delay = _safe_integer(raw["delay"], minimum=1)
            if pid is None or delay is None:
                raise _InvalidJson("sleep PID and delay must be positive safe integers")
            return {"kind": kind, "pid": pid, "delay": delay}
        if kind == "clock.advance":
            if set(raw) != {"kind", "to"}:
                raise _InvalidJson("advance request has the wrong keys")
            target = _safe_integer(raw["to"], minimum=0)
            if target is None:
                raise _InvalidJson("advance target must be a nonnegative safe integer")
            return {"kind": kind, "to": target}
        raise _InvalidJson("unknown profile operation")

    def _sleep(
        self,
        request: dict[str, JsonValue],
        process: ProcessTable,
        queue: TimerQueue,
    ) -> dict[str, JsonValue]:
        pid = request["pid"]
        delay = request["delay"]
        assert type(pid) is int and type(delay) is int
        records = process.records
        record = next((item for item in records if item["pid"] == pid), None)
        if record is None:
            return {"error": "E_PID_UNKNOWN", "unchanged": True}
        state = record["state"]
        if state not in ("ready", "running"):
            return {"error": "E_PROCESS_NOT_SLEEPABLE", "unchanged": True}

        # The process candidate is staged first. Queue failure below discards it.
        try:
            process.apply({"kind": "setState", "pid": pid, "state": "blocked"})
        except ProcessTableError:
            return {"error": "E_INVALID_ASSOCIATION", "unchanged": True}
        queue_result = queue.apply(
            {
                "kind": "schedule",
                "delay": delay,
                "payload": {"kind": "process.sleep", "pid": pid},
            }
        )
        if "error" in queue_result:
            return queue_result
        scheduled = queue_result["ok"]
        assert type(scheduled) is dict
        timer_id = scheduled["timerId"]
        deadline = scheduled["deadline"]
        effects: list[JsonValue] = [
            {
                "kind": "process.blocked",
                "pid": pid,
                "from": state,
            },
            {
                "kind": "timer.scheduled",
                "timerId": timer_id,
                "deadline": deadline,
                "pid": pid,
            },
        ]
        return self._commit(
            request,
            process,
            queue,
            effects,
        )

    def _advance(
        self,
        request: dict[str, JsonValue],
        process: ProcessTable,
        queue: TimerQueue,
    ) -> dict[str, JsonValue]:
        target = request["to"]
        assert type(target) is int
        previous_time = queue.now
        result = queue.apply({"kind": "advance", "to": target})
        if "error" in result:
            return result
        response = result["ok"]
        assert type(response) is dict
        expired = response["expired"]
        assert type(expired) is list
        effects: list[JsonValue] = [
            {"kind": "clock.advanced", "from": previous_time, "to": target}
        ]
        for timer in expired:
            if type(timer) is not dict or set(timer) != {
                "timerId",
                "deadline",
                "payload",
            }:
                return {"error": "E_INVALID_ASSOCIATION", "unchanged": True}
            payload = timer["payload"]
            if (
                not _exact_keys(payload, {"kind", "pid"})
                or payload["kind"] != "process.sleep"
            ):
                return {"error": "E_INVALID_ASSOCIATION", "unchanged": True}
            pid = payload["pid"]
            record = next(
                (item for item in process.records if item["pid"] == pid), None
            )
            if record is None or record["state"] != "blocked":
                return {"error": "E_INVALID_ASSOCIATION", "unchanged": True}
            try:
                process.apply({"kind": "setState", "pid": pid, "state": "ready"})
            except ProcessTableError:
                return {"error": "E_INVALID_ASSOCIATION", "unchanged": True}
            effects.append(
                {
                    "kind": "process.woken",
                    "pid": pid,
                    "timerId": timer["timerId"],
                    "deadline": timer["deadline"],
                }
            )
        try:
            self._validate_associations(process, queue)
        except _InvalidJson:
            return {"error": "E_INVALID_ASSOCIATION", "unchanged": True}
        return self._commit(request, process, queue, effects)

    def _commit(
        self,
        request: dict[str, JsonValue],
        process: ProcessTable,
        queue: TimerQueue,
        effects: list[JsonValue],
    ) -> dict[str, JsonValue]:
        candidate_history = [*self._history, request]
        candidate_value: dict[str, JsonValue] = {
            "version": 1,
            "profile": PROFILE_ID,
            "initial": {
                "processTable": self._initial_process,
                "timerQueue": self._initial_queue,
            },
            "current": {
                "processTable": process.snapshot(),
                "timerQueue": queue.snapshot(),
            },
            "history": candidate_history,
        }
        result: dict[str, JsonValue] = {"ok": {"effects": effects}}
        try:
            copied_snapshot = _copy_json(candidate_value)
            copied_result = _copy_json(result)
        except _InvalidJson:
            return {"error": "E_LIMIT_EXCEEDED", "unchanged": True}
        assert type(copied_snapshot) is dict and type(copied_result) is dict
        if len(candidate_history) > MAX_HISTORY:
            return {"error": "E_LIMIT_EXCEEDED", "unchanged": True}
        self._process = process
        self._queue = queue
        self._history = candidate_history
        return copied_result

    @staticmethod
    def _validate_associations(process: ProcessTable, queue: TimerQueue) -> None:
        records = {record["pid"]: record for record in process.records}
        seen: set[int] = set()
        timers = queue.snapshot()["timers"]
        assert type(timers) is list
        for timer in timers:
            assert type(timer) is dict
            payload = timer["payload"]
            if (
                not _exact_keys(payload, {"kind", "pid"})
                or payload["kind"] != "process.sleep"
            ):
                raise _InvalidJson("timer payload is not a sleeper association")
            pid = payload["pid"]
            if type(pid) is not int or pid not in records or pid in seen:
                raise _InvalidJson("timer PID is unknown or duplicated")
            if records[pid]["state"] != "blocked":
                raise _InvalidJson("a sleeper process must be blocked")
            seen.add(pid)

    @classmethod
    def from_snapshot(cls, snapshot: object) -> SleeperWakeupProfile:
        """Validate components, links, history, and replay before accepting."""
        try:
            copied = _copy_json(snapshot)
            if not _exact_keys(
                copied, {"version", "profile", "initial", "current", "history"}
            ):
                raise _InvalidJson("profile snapshot has the wrong keys")
            assert type(copied) is dict
            version = _safe_integer(copied["version"], minimum=1)
            if version != 1 or copied["profile"] != PROFILE_ID:
                raise _InvalidJson("profile snapshot identity is invalid")
            initial = copied["initial"]
            current = copied["current"]
            history = copied["history"]
            if not _exact_keys(
                initial, {"processTable", "timerQueue"}
            ) or not _exact_keys(current, {"processTable", "timerQueue"}):
                raise _InvalidJson("component pair has the wrong keys")
            if type(history) is not list or len(history) > MAX_HISTORY:
                raise _InvalidJson("profile history is invalid")
            assert type(initial) is dict and type(current) is dict
            initial_process = _normalise_process_snapshot(initial["processTable"])
            initial_queue_json = _copy_json(initial["timerQueue"])
            initial_process_obj = ProcessTable.from_snapshot(initial_process)
            initial_queue_obj = TimerQueue.restore(initial_queue_json)
            if (
                initial_queue_obj.now != 0
                or initial_queue_obj.snapshot()["timers"] != []
                or initial_queue_obj.snapshot()["history"] != []
            ):
                raise _InvalidJson("initial timer queue must be empty at time zero")
            replay = cls._from_state(
                initial_process_obj.snapshot(),
                initial_queue_obj.snapshot(),
                initial_process_obj,
                initial_queue_obj,
                [],
            )
            for operation in history:
                result = replay.apply(operation)
                if "ok" not in result:
                    raise _InvalidJson("profile history contains a rejected operation")
            current_process = _normalise_process_snapshot(current["processTable"])
            current_queue = TimerQueue.restore(_copy_json(current["timerQueue"]))
            replay_current = replay.snapshot()["current"]
            assert type(replay_current) is dict
            expected_current = {
                "processTable": current_process,
                "timerQueue": current_queue.snapshot(),
            }
            if not _json_equal(replay_current, expected_current):
                raise _InvalidJson("profile history does not reproduce component state")
            if not _json_equal(replay._history, history):
                raise _InvalidJson("profile history is not canonical")
            current_process_obj = ProcessTable.from_snapshot(current_process)
            cls._validate_associations(current_process_obj, current_queue)
            restored = cls._from_state(
                initial_process_obj.snapshot(),
                initial_queue_obj.snapshot(),
                current_process_obj,
                current_queue,
                replay._history,
            )
            restored.snapshot()
            return restored
        except (
            ProcessTableError,
            QueueError,
            _InvalidJson,
            TypeError,
            KeyError,
            ValueError,
        ) as error:
            raise SleeperWakeupError("E_INVALID_SNAPSHOT") from error
