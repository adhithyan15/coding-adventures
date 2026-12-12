"""Pure HOS04a identity table and deterministic state reducer.

The table owns only stable identity, a historical parent reference, a state
label, and an exit result. It deliberately has no scheduler or lifecycle
policy: callers decide whether a state change is meaningful and when to ask
for one. The only table-owned terminal rule is that an exited record remains
present until reset and cannot be changed again.

Every accepted operation follows the same three-stage path:

1. Normalize and bound the request before reading table state.
2. Build a detached candidate record set, effect, and full snapshot.
3. Validate both outputs, then replace the live record map once.

That final assignment is the commit point. Any earlier error returns a stable
code and leaves the live snapshot unchanged.
"""

from __future__ import annotations

import math
import sys
from dataclasses import dataclass
from typing import Literal

type JsonValue = (
    None | bool | int | float | str | list[JsonValue] | dict[str, JsonValue]
)
type ProcessState = Literal["created", "ready", "running", "blocked", "exited"]
type RecordState = Literal["created", "ready", "running", "blocked"]
type Snapshot = dict[str, JsonValue]
type Effect = dict[str, JsonValue]

MAX_CAPACITY = 10_000
MAX_PID = 9_007_199_254_740_991
MAX_JSON_DEPTH = 64
MAX_JSON_NODES = 100_000
MAX_STRING_UNITS = 1_000_000
MAX_FINITE_INTEGER = int(sys.float_info.max)
_MISSING = object()
_RECORD_STATES = frozenset({"created", "ready", "running", "blocked"})
_PROCESS_STATES = _RECORD_STATES | {"exited"}


class ProcessTableError(ValueError):
    """A stable process-table validation or semantic failure."""

    def __init__(self, code: str, message: str) -> None:
        super().__init__(message)
        self.code = code


@dataclass(frozen=True, slots=True)
class _Record:
    """Private immutable record shell; nested result data is never exposed."""

    pid: int
    parent_pid: int | None
    state: ProcessState
    exit_result: JsonValue


def _utf16_units(value: str) -> int:
    """Count HOS03 string units without rejecting lone surrogate code points."""
    return sum(2 if ord(character) > 0xFFFF else 1 for character in value)


def _copy_json(
    value: object,
    *,
    code: str,
    depth: int = 0,
    budget: list[int] | None = None,
) -> JsonValue:
    """Copy one plain finite JSON value under the HOS03 depth/node/text bounds."""
    if budget is None:
        budget = [0]
    if depth > MAX_JSON_DEPTH:
        raise ProcessTableError(code, "JSON value exceeds maximum depth")
    budget[0] += 1
    if budget[0] > MAX_JSON_NODES:
        raise ProcessTableError(code, "JSON value exceeds maximum node count")

    value_type = type(value)
    if value is None or value_type is bool:
        return value
    if value_type is int:
        # Compare before float conversion: math.isfinite(huge_int) itself can
        # raise OverflowError, before a validator gets to return its error code.
        if abs(value) > MAX_FINITE_INTEGER:
            raise ProcessTableError(code, "integer exceeds finite binary64 range")
        return value
    if value_type is float:
        if not math.isfinite(value):
            raise ProcessTableError(code, "JSON numbers must be finite")
        return 0.0 if value == 0.0 else value
    if value_type is str:
        if _utf16_units(value) > MAX_STRING_UNITS:
            raise ProcessTableError(code, "string exceeds maximum UTF-16 length")
        return value
    if value_type is list:
        if len(value) > MAX_JSON_NODES:
            raise ProcessTableError(code, "array exceeds maximum node count")
        return [
            _copy_json(item, code=code, depth=depth + 1, budget=budget)
            for item in value
        ]
    if value_type is dict:
        if len(value) > MAX_JSON_NODES:
            raise ProcessTableError(code, "object exceeds maximum node count")
        if any(type(key) is not str for key in value):
            raise ProcessTableError(code, "object keys must be strings")
        copied: dict[str, JsonValue] = {}
        for key in sorted(value):
            if _utf16_units(key) > MAX_STRING_UNITS:
                raise ProcessTableError(code, "object key exceeds maximum length")
            copied[key] = _copy_json(
                value[key], code=code, depth=depth + 1, budget=budget
            )
        return copied
    raise ProcessTableError(code, "value is not plain JSON data")


def _exact_keys(value: dict[str, JsonValue], expected: set[str]) -> bool:
    """Treat missing and extra request/snapshot members as malformed input."""
    return set(value) == expected


def _is_safe_positive_int(value: object) -> bool:
    """Return whether value is a positive safe integer, excluding bool."""
    return type(value) is int and 1 <= value <= MAX_PID


def _validate_config_value(value: object, field: str, code: str) -> int:
    """Validate one public constructor field without coercing its type."""
    if type(value) is not int:
        raise ProcessTableError(code, f"{field} must be an integer")
    if field == "capacity":
        if not 1 <= value <= MAX_CAPACITY:
            raise ProcessTableError(code, "capacity is outside the supported range")
    elif not 1 <= value <= MAX_PID:
        raise ProcessTableError(code, "pidLimit is outside the safe-integer range")
    return value


def _snapshot_from_records(
    capacity: int, pid_limit: int, next_pid: int | None, records: dict[int, _Record]
) -> Snapshot:
    """Materialize canonical PID order and detach every exit result."""
    return {
        "version": 1,
        "config": {"capacity": capacity, "pidLimit": pid_limit},
        "nextPid": next_pid,
        "records": [
            {
                "pid": record.pid,
                "parentPid": record.parent_pid,
                "state": record.state,
                "exitResult": _copy_json(record.exit_result, code="E_LIMIT_EXCEEDED"),
            }
            for _, record in sorted(records.items())
        ],
    }


def _validate_snapshot(
    snapshot: object,
) -> tuple[int, int, int | None, dict[int, _Record]]:
    """Validate and detach a complete snapshot before any table is created."""
    copied = _copy_json(snapshot, code="E_INVALID_SNAPSHOT")
    if type(copied) is not dict or not _exact_keys(
        copied, {"version", "config", "nextPid", "records"}
    ):
        raise ProcessTableError("E_INVALID_SNAPSHOT", "snapshot has an invalid shape")
    version = copied["version"]
    if type(version) is not int or version != 1:
        raise ProcessTableError("E_INVALID_SNAPSHOT", "snapshot version must be 1")
    config = copied["config"]
    if type(config) is not dict or not _exact_keys(config, {"capacity", "pidLimit"}):
        raise ProcessTableError(
            "E_INVALID_SNAPSHOT", "snapshot config has an invalid shape"
        )
    try:
        capacity = _validate_config_value(
            config["capacity"], "capacity", "E_INVALID_SNAPSHOT"
        )
    except ProcessTableError as error:
        raise ProcessTableError("E_INVALID_SNAPSHOT", str(error)) from error
    try:
        pid_limit = _validate_config_value(
            config["pidLimit"], "pidLimit", "E_INVALID_SNAPSHOT"
        )
    except ProcessTableError as error:
        raise ProcessTableError("E_INVALID_SNAPSHOT", str(error)) from error

    raw_records = copied["records"]
    if type(raw_records) is not list:
        raise ProcessTableError("E_INVALID_SNAPSHOT", "records must be an array")
    if len(raw_records) > capacity or len(raw_records) > pid_limit:
        raise ProcessTableError(
            "E_INVALID_SNAPSHOT", "record count exceeds a configured limit"
        )

    records: dict[int, _Record] = {}
    for expected_pid, raw_record in enumerate(raw_records, start=1):
        if type(raw_record) is not dict or not _exact_keys(
            raw_record, {"pid", "parentPid", "state", "exitResult"}
        ):
            raise ProcessTableError("E_INVALID_SNAPSHOT", "record has an invalid shape")
        pid = raw_record["pid"]
        if not _is_safe_positive_int(pid) or pid != expected_pid:
            raise ProcessTableError(
                "E_INVALID_SNAPSHOT", "record PIDs must be contiguous from 1"
            )
        parent_pid = raw_record["parentPid"]
        if parent_pid is not None and (
            not _is_safe_positive_int(parent_pid)
            or parent_pid >= pid
            or parent_pid not in records
        ):
            raise ProcessTableError(
                "E_INVALID_SNAPSHOT", "parent PID must be previously allocated"
            )
        state = raw_record["state"]
        if type(state) is not str or state not in _PROCESS_STATES:
            raise ProcessTableError("E_INVALID_SNAPSHOT", "record state is invalid")
        exit_result = raw_record["exitResult"]
        if state != "exited" and exit_result is not None:
            raise ProcessTableError(
                "E_INVALID_SNAPSHOT", "live record cannot have an exit result"
            )
        records[pid] = _Record(pid, parent_pid, state, exit_result)

    expected_next = None if len(records) >= pid_limit else len(records) + 1
    if copied["nextPid"] != expected_next or type(copied["nextPid"]) not in (
        int,
        type(None),
    ):
        raise ProcessTableError(
            "E_INVALID_SNAPSHOT", "nextPid disagrees with allocated records"
        )
    return capacity, pid_limit, expected_next, records


class ProcessTable:
    """A bounded in-memory table of process identities and state labels."""

    def __init__(
        self, capacity: object = _MISSING, pid_limit: object = _MISSING
    ) -> None:
        # Capacity has stable validation precedence when both arguments are bad.
        self._capacity = _validate_config_value(
            capacity, "capacity", "E_INVALID_CAPACITY"
        )
        self._pid_limit = _validate_config_value(
            pid_limit, "pidLimit", "E_INVALID_PID_LIMIT"
        )
        self._records: dict[int, _Record] = {}
        self._next_pid: int | None = 1

    @classmethod
    def from_snapshot(cls, snapshot: object) -> ProcessTable:
        """Restore only a fully validated, detached, canonical state."""
        capacity, pid_limit, next_pid, records = _validate_snapshot(snapshot)
        table = cls(capacity, pid_limit)
        table._records = records
        table._next_pid = next_pid
        return table

    @property
    def capacity(self) -> int:
        return self._capacity

    @property
    def pid_limit(self) -> int:
        return self._pid_limit

    @property
    def next_pid(self) -> int | None:
        return self._next_pid

    @property
    def records(self) -> list[dict[str, JsonValue]]:
        """Return an ordered detached record view, never a live internal map."""
        snapshot = _snapshot_from_records(
            self._capacity, self._pid_limit, self._next_pid, self._records
        )
        records = snapshot["records"]
        assert type(records) is list
        return records

    def snapshot(self) -> Snapshot:
        """Return a fresh canonical snapshot with records in ascending PID order."""
        return _snapshot_from_records(
            self._capacity, self._pid_limit, self._next_pid, self._records
        )

    def apply(self, request: object) -> Effect:
        """Apply one exact request or raise without changing table state."""
        normalized = _copy_json(request, code="E_INVALID_REQUEST")
        if type(normalized) is not dict or type(normalized.get("kind")) is not str:
            raise ProcessTableError(
                "E_INVALID_REQUEST", "request must be an object with a kind"
            )
        kind = normalized["kind"]

        if kind == "create":
            if not _exact_keys(normalized, {"kind", "parentPid"}):
                raise ProcessTableError(
                    "E_INVALID_REQUEST", "create request has an invalid shape"
                )
            parent_pid = normalized["parentPid"]
            if parent_pid is not None and not _is_safe_positive_int(parent_pid):
                raise ProcessTableError(
                    "E_INVALID_REQUEST",
                    "parentPid must be null or a positive safe integer",
                )
            if parent_pid is not None and parent_pid not in self._records:
                raise ProcessTableError(
                    "E_PARENT_UNKNOWN", "parentPid does not name a record"
                )
            if self._next_pid is None:
                raise ProcessTableError(
                    "E_PID_EXHAUSTED", "PID limit has been exhausted"
                )
            if len(self._records) >= self._capacity:
                raise ProcessTableError(
                    "E_CAPACITY_EXHAUSTED", "table capacity has been exhausted"
                )
            pid = self._next_pid
            candidate_records = self._records.copy()
            candidate_records[pid] = _Record(pid, parent_pid, "created", None)
            candidate_next = None if pid >= self._pid_limit else pid + 1
            effect: Effect = {
                "kind": "process.created",
                "pid": pid,
                "parentPid": parent_pid,
                "state": "created",
            }
        elif kind == "setState":
            if not _exact_keys(normalized, {"kind", "pid", "state"}):
                raise ProcessTableError(
                    "E_INVALID_REQUEST", "setState request has an invalid shape"
                )
            pid = normalized["pid"]
            target_state = normalized["state"]
            if (
                not _is_safe_positive_int(pid)
                or type(target_state) is not str
                or target_state not in _RECORD_STATES
            ):
                raise ProcessTableError(
                    "E_INVALID_REQUEST", "setState fields are outside their domains"
                )
            record = self._records.get(pid)
            if record is None:
                raise ProcessTableError("E_PID_UNKNOWN", "PID does not name a record")
            if record.state == "exited":
                raise ProcessTableError(
                    "E_PROCESS_EXITED", "exited records are terminal"
                )
            candidate_records = self._records.copy()
            candidate_records[pid] = _Record(pid, record.parent_pid, target_state, None)
            candidate_next = self._next_pid
            effect = {
                "kind": "process.state-set",
                "pid": pid,
                "from": record.state,
                "to": target_state,
            }
        elif kind == "exit":
            if not _exact_keys(normalized, {"kind", "pid", "result"}):
                raise ProcessTableError(
                    "E_INVALID_REQUEST", "exit request has an invalid shape"
                )
            pid = normalized["pid"]
            if not _is_safe_positive_int(pid):
                raise ProcessTableError(
                    "E_INVALID_REQUEST", "pid must be a positive safe integer"
                )
            record = self._records.get(pid)
            if record is None:
                raise ProcessTableError("E_PID_UNKNOWN", "PID does not name a record")
            if record.state == "exited":
                raise ProcessTableError(
                    "E_PROCESS_EXITED", "exited records are terminal"
                )
            result = normalized["result"]
            candidate_records = self._records.copy()
            candidate_records[pid] = _Record(pid, record.parent_pid, "exited", result)
            candidate_next = self._next_pid
            effect = {"kind": "process.exited", "pid": pid, "result": result}
        elif kind == "reset":
            if not _exact_keys(normalized, {"kind"}):
                raise ProcessTableError(
                    "E_INVALID_REQUEST", "reset request has an invalid shape"
                )
            discarded = len(self._records)
            candidate_records = {}
            candidate_next = 1
            effect = {"kind": "process-table.reset", "recordsDiscarded": discarded}
        else:
            raise ProcessTableError(
                "E_INVALID_REQUEST", "request kind is not supported"
            )

        try:
            _copy_json(effect, code="E_LIMIT_EXCEEDED")
            candidate_snapshot = _snapshot_from_records(
                self._capacity, self._pid_limit, candidate_next, candidate_records
            )
            _copy_json(candidate_snapshot, code="E_LIMIT_EXCEEDED")
            detached_effect = _copy_json(effect, code="E_LIMIT_EXCEEDED")
            assert type(detached_effect) is dict
        except ProcessTableError as error:
            if error.code == "E_LIMIT_EXCEEDED":
                raise
            raise ProcessTableError("E_LIMIT_EXCEEDED", str(error)) from error

        # Single commit point: failures above cannot partially replace state.
        self._records = candidate_records
        self._next_pid = candidate_next
        return detached_effect
