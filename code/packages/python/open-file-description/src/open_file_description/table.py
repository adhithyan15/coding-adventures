"""Pure descriptor-to-open-file-description state transitions.

The descriptor table is process-local.  The open descriptions are shared.  A
single description owns the byte offset seen by every descriptor binding that
names it; opening an equal object identity creates a new description instead.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Any

MAX_SAFE_INTEGER = 9_007_199_254_740_991
MAX_HISTORY_OPERATIONS = 10_000
MAX_JSON_DEPTH = 64
MAX_JSON_NODES = 100_000
MAX_JSON_STRING_UNITS = 1_000_000

_CONFIG_KEYS = frozenset({"maxTables", "maxDescriptorsPerTable", "maxOpenDescriptions"})
_SNAPSHOT_KEYS = frozenset(
    {"version", "config", "nextDescriptionId", "tables", "descriptions", "history"}
)
_REQUEST_FIELDS: dict[str, tuple[str, ...]] = {
    "table.create": ("kind", "pid"),
    "table.clone": ("kind", "parentPid", "childPid"),
    "open": ("kind", "pid", "objectId"),
    "advance": ("kind", "pid", "fd", "bytes"),
    "dup": ("kind", "pid", "oldFd"),
    "dup2": ("kind", "pid", "oldFd", "newFd"),
    "close": ("kind", "pid", "fd"),
}


class OpenFileDescriptionError(ValueError):
    """An invalid constructor or snapshot, reported with a stable code."""

    def __init__(self, code: str) -> None:
        self.code = code
        super().__init__(code)


class _Rejected(Exception):
    """Internal control flow for a semantic request rejection."""

    def __init__(self, code: str) -> None:
        self.code = code
        super().__init__(code)


@dataclass(frozen=True)
class _Description:
    """One opening, distinct from every other opening of the same object."""

    object_id: int
    offset: int
    ref_count: int


@dataclass
class _State:
    """The replaceable candidate state for one atomic transition."""

    tables: dict[int, dict[int, int]]
    descriptions: dict[int, _Description]
    next_description_id: int
    history: list[dict[str, int | str]]


def _is_integer(value: object, *, minimum: int = 0) -> bool:
    """Reject bool and int subclasses, matching the JSON integer domain."""
    return type(value) is int and minimum <= value <= MAX_SAFE_INTEGER


def _string_units(value: str) -> int:
    """Count UTF-16 code units without allocating an encoded copy."""
    return len(value) + sum(ord(character) > 0xFFFF for character in value)


def _fits_json(value: object) -> bool:
    """Check the HOS03 recursive JSON boundary without serializing the value."""
    nodes = 0

    def visit(item: object, depth: int) -> bool:
        nonlocal nodes
        if depth > MAX_JSON_DEPTH:
            return False
        nodes += 1
        if nodes > MAX_JSON_NODES:
            return False
        if item is None or type(item) is bool:
            return True
        if type(item) is str:
            return (
                len(item) <= MAX_JSON_STRING_UNITS
                and _string_units(item) <= MAX_JSON_STRING_UNITS
            )
        if type(item) is int:
            try:
                return math.isfinite(float(item))
            except OverflowError:
                return False
        if type(item) is float:
            return math.isfinite(item)
        if type(item) is list:
            return all(visit(child, depth + 1) for child in item)
        if type(item) is dict:
            for key, child in item.items():
                if (
                    type(key) is not str
                    or len(key) > MAX_JSON_STRING_UNITS
                    or _string_units(key) > MAX_JSON_STRING_UNITS
                ):
                    return False
                if not visit(child, depth + 1):
                    return False
            return True
        return False

    return visit(value, 0)


def _strict_equal(left: object, right: object) -> bool:
    """Compare JSON trees without Python's bool/int or float/int coercions."""
    if type(left) is not type(right):
        return False
    if type(left) is dict:
        left_dict = left
        right_dict = right
        return left_dict.keys() == right_dict.keys() and all(
            _strict_equal(left_dict[key], right_dict[key]) for key in left_dict
        )
    if type(left) is list:
        left_list = left
        right_list = right
        return len(left_list) == len(right_list) and all(
            _strict_equal(a, b) for a, b in zip(left_list, right_list, strict=True)
        )
    return left == right


class OpenFileDescriptionTable:
    """Pure in-memory owner tables and shared open descriptions.

    ``config`` has exactly ``maxTables``, ``maxDescriptorsPerTable``, and
    ``maxOpenDescriptions``.  Requests return ``{"ok": result}`` or the
    atomic rejection ``{"error": code, "unchanged": true}``.  Fixture file
    access belongs in a separate test adapter, never in this package.
    """

    def __init__(self, config: dict[str, object]) -> None:
        self._config = self._validate_config(config)
        self._state = _State({}, {}, 1, [])

    @staticmethod
    def _validate_config(config: object) -> dict[str, int]:
        if type(config) is not dict or config.keys() != _CONFIG_KEYS:
            raise OpenFileDescriptionError("E_INVALID_CONFIG")
        values = {
            "maxTables": (1, 32),
            "maxDescriptorsPerTable": (1, 64),
            "maxOpenDescriptions": (1, 64),
        }
        canonical: dict[str, int] = {}
        for key, (minimum, maximum) in values.items():
            value = config[key]
            if type(value) is not int or not minimum <= value <= maximum:
                raise OpenFileDescriptionError("E_INVALID_CONFIG")
            canonical[key] = value
        return canonical

    @classmethod
    def restore(cls, snapshot: object) -> OpenFileDescriptionTable:
        """Validate and replay a canonical snapshot; never repair its state."""
        if not _fits_json(snapshot) or type(snapshot) is not dict:
            raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
        if (
            snapshot.keys() != _SNAPSHOT_KEYS
            or type(snapshot.get("version")) is not int
        ):
            raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
        if snapshot["version"] != 1:
            raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
        try:
            table = cls(snapshot["config"])
            table._validate_snapshot_shape(snapshot)
            for request in snapshot["history"]:
                result = table.apply(request)
                if "error" in result:
                    raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
            if not _strict_equal(table.snapshot(), snapshot):
                raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
            return table
        except OpenFileDescriptionError as error:
            if error.code == "E_INVALID_SNAPSHOT":
                raise
            raise OpenFileDescriptionError("E_INVALID_SNAPSHOT") from None
        except (KeyError, TypeError, ValueError, OverflowError):
            raise OpenFileDescriptionError("E_INVALID_SNAPSHOT") from None

    def _validate_snapshot_shape(self, snapshot: dict[str, Any]) -> None:
        """Reject malformed ordering and impossible references before replay."""
        next_id = snapshot.get("nextDescriptionId")
        tables = snapshot.get("tables")
        descriptions = snapshot.get("descriptions")
        history = snapshot.get("history")
        if not _is_integer(next_id, minimum=1):
            raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
        if type(tables) is not list or len(tables) > self._config["maxTables"]:
            raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
        if (
            type(descriptions) is not list
            or len(descriptions) > self._config["maxOpenDescriptions"]
        ):
            raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
        if type(history) is not list or len(history) > MAX_HISTORY_OPERATIONS:
            raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")

        previous_pid = 0
        for owner_table in tables:
            if type(owner_table) is not dict or owner_table.keys() != {
                "pid",
                "bindings",
            }:
                raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
            pid = owner_table["pid"]
            bindings = owner_table["bindings"]
            if not _is_integer(pid, minimum=1) or pid <= previous_pid:
                raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
            previous_pid = pid
            if (
                type(bindings) is not list
                or len(bindings) > self._config["maxDescriptorsPerTable"]
            ):
                raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
            previous_fd = -1
            for binding in bindings:
                if type(binding) is not dict or binding.keys() != {
                    "fd",
                    "descriptionId",
                }:
                    raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
                fd = binding["fd"]
                description_id = binding["descriptionId"]
                if (
                    not _is_integer(fd)
                    or fd >= self._config["maxDescriptorsPerTable"]
                    or fd <= previous_fd
                    or not _is_integer(description_id, minimum=1)
                ):
                    raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
                previous_fd = fd

        previous_id = 0
        for description in descriptions:
            if type(description) is not dict or description.keys() != {
                "descriptionId",
                "objectId",
                "offset",
                "refCount",
            }:
                raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
            description_id = description["descriptionId"]
            if (
                not _is_integer(description_id, minimum=1)
                or description_id <= previous_id
                or not _is_integer(description["objectId"])
                or not _is_integer(description["offset"])
                or not _is_integer(description["refCount"], minimum=1)
            ):
                raise OpenFileDescriptionError("E_INVALID_SNAPSHOT")
            previous_id = description_id

    def apply(self, request: object) -> dict[str, Any]:
        """Apply one validated operation, committing its complete candidate."""
        if not _fits_json(request):
            return {"error": "E_INVALID_REQUEST", "unchanged": True}
        normalized = self._normalize_request(request)
        if normalized is None:
            return {"error": "E_INVALID_REQUEST", "unchanged": True}

        candidate = self._copy_state(self._state)
        try:
            result = self._transition(candidate, normalized)
        except _Rejected as rejected:
            return {"error": rejected.code, "unchanged": True}

        if len(candidate.history) >= MAX_HISTORY_OPERATIONS:
            return {"error": "E_LIMIT_EXCEEDED", "unchanged": True}
        candidate.history.append(normalized.copy())
        candidate_snapshot = self._snapshot_for(candidate)
        if not _fits_json(result) or not _fits_json(candidate_snapshot):
            return {"error": "E_LIMIT_EXCEEDED", "unchanged": True}

        self._state = candidate
        return {"ok": result}

    @staticmethod
    def _normalize_request(request: object) -> dict[str, int | str] | None:
        if type(request) is not dict:
            return None
        kind = request.get("kind")
        if type(kind) is not str or kind not in _REQUEST_FIELDS:
            return None
        fields = _REQUEST_FIELDS[kind]
        if request.keys() != set(fields):
            return None
        normalized: dict[str, int | str] = {"kind": kind}
        for field in fields[1:]:
            value = request[field]
            minimum = 1 if field in ("pid", "parentPid", "childPid") else 0
            if not _is_integer(value, minimum=minimum):
                return None
            normalized[field] = value
        return normalized

    @staticmethod
    def _copy_state(state: _State) -> _State:
        return _State(
            tables={pid: bindings.copy() for pid, bindings in state.tables.items()},
            descriptions=state.descriptions.copy(),
            next_description_id=state.next_description_id,
            history=[request.copy() for request in state.history],
        )

    def _transition(
        self, state: _State, request: dict[str, int | str]
    ) -> dict[str, Any]:
        kind = request["kind"]
        if kind == "table.create":
            pid = request["pid"]
            assert type(pid) is int
            if pid in state.tables:
                raise _Rejected("E_TABLE_EXISTS")
            if len(state.tables) >= self._config["maxTables"]:
                raise _Rejected("E_TABLE_LIMIT")
            state.tables[pid] = {}
            return {"pid": pid}

        if kind == "table.clone":
            parent_pid = request["parentPid"]
            child_pid = request["childPid"]
            assert type(parent_pid) is int and type(child_pid) is int
            parent = state.tables.get(parent_pid)
            if parent is None:
                raise _Rejected("E_TABLE_UNKNOWN")
            if child_pid in state.tables:
                raise _Rejected("E_TABLE_EXISTS")
            if len(state.tables) >= self._config["maxTables"]:
                raise _Rejected("E_TABLE_LIMIT")
            child_bindings = parent.copy()
            for description_id in child_bindings.values():
                self._add_reference(state, description_id)
            state.tables[child_pid] = child_bindings
            return {
                "parentPid": parent_pid,
                "childPid": child_pid,
                "copiedDescriptors": len(child_bindings),
            }

        pid = request["pid"]
        assert type(pid) is int
        bindings = state.tables.get(pid)
        if bindings is None:
            raise _Rejected("E_TABLE_UNKNOWN")

        if kind == "open":
            object_id = request["objectId"]
            assert type(object_id) is int
            fd = self._lowest_free_fd(bindings)
            if fd is None:
                raise _Rejected("E_DESCRIPTOR_LIMIT")
            if len(state.descriptions) >= self._config["maxOpenDescriptions"]:
                raise _Rejected("E_DESCRIPTION_LIMIT")
            description_id = state.next_description_id
            state.next_description_id += 1
            state.descriptions[description_id] = _Description(object_id, 0, 1)
            bindings[fd] = description_id
            return {
                "pid": pid,
                "fd": fd,
                "descriptionId": description_id,
                "objectId": object_id,
                "offset": 0,
            }

        if kind == "advance":
            fd = request["fd"]
            byte_count = request["bytes"]
            assert type(fd) is int and type(byte_count) is int
            description_id = bindings.get(fd)
            if description_id is None:
                raise _Rejected("E_FD_UNKNOWN")
            description = state.descriptions[description_id]
            new_offset = description.offset + byte_count
            if new_offset > MAX_SAFE_INTEGER:
                raise _Rejected("E_OFFSET_OVERFLOW")
            state.descriptions[description_id] = _Description(
                description.object_id, new_offset, description.ref_count
            )
            return {
                "pid": pid,
                "fd": fd,
                "descriptionId": description_id,
                "previousOffset": description.offset,
                "bytes": byte_count,
                "nextOffset": new_offset,
            }

        if kind == "dup":
            old_fd = request["oldFd"]
            assert type(old_fd) is int
            description_id = bindings.get(old_fd)
            if description_id is None:
                raise _Rejected("E_FD_UNKNOWN")
            new_fd = self._lowest_free_fd(bindings)
            if new_fd is None:
                raise _Rejected("E_DESCRIPTOR_LIMIT")
            bindings[new_fd] = description_id
            self._add_reference(state, description_id)
            return {
                "pid": pid,
                "oldFd": old_fd,
                "newFd": new_fd,
                "descriptionId": description_id,
            }

        if kind == "dup2":
            old_fd = request["oldFd"]
            new_fd = request["newFd"]
            assert type(old_fd) is int and type(new_fd) is int
            description_id = bindings.get(old_fd)
            if description_id is None:
                raise _Rejected("E_FD_UNKNOWN")
            if new_fd >= self._config["maxDescriptorsPerTable"]:
                raise _Rejected("E_FD_RANGE")
            if old_fd == new_fd:
                return {
                    "pid": pid,
                    "oldFd": old_fd,
                    "newFd": new_fd,
                    "descriptionId": description_id,
                    "replaced": False,
                    "releasedDescriptionId": None,
                }

            replaced = new_fd in bindings
            released_description_id: int | None = None
            if replaced:
                previous_id = bindings.pop(new_fd)
                if self._drop_reference(state, previous_id):
                    released_description_id = previous_id
            bindings[new_fd] = description_id
            self._add_reference(state, description_id)
            return {
                "pid": pid,
                "oldFd": old_fd,
                "newFd": new_fd,
                "descriptionId": description_id,
                "replaced": replaced,
                "releasedDescriptionId": released_description_id,
            }

        if kind == "close":
            fd = request["fd"]
            assert type(fd) is int
            description_id = bindings.pop(fd, None)
            if description_id is None:
                raise _Rejected("E_FD_UNKNOWN")
            closed = self._drop_reference(state, description_id)
            remaining = (
                state.descriptions[description_id].ref_count if not closed else 0
            )
            return {
                "pid": pid,
                "fd": fd,
                "descriptionId": description_id,
                "remainingReferences": remaining,
                "descriptionClosed": closed,
            }

        raise AssertionError(f"unhandled operation kind: {kind}")

    def _lowest_free_fd(self, bindings: dict[int, int]) -> int | None:
        return next(
            (
                fd
                for fd in range(self._config["maxDescriptorsPerTable"])
                if fd not in bindings
            ),
            None,
        )

    @staticmethod
    def _add_reference(state: _State, description_id: int) -> None:
        description = state.descriptions[description_id]
        state.descriptions[description_id] = _Description(
            description.object_id, description.offset, description.ref_count + 1
        )

    @staticmethod
    def _drop_reference(state: _State, description_id: int) -> bool:
        description = state.descriptions[description_id]
        if description.ref_count == 1:
            del state.descriptions[description_id]
            return True
        state.descriptions[description_id] = _Description(
            description.object_id, description.offset, description.ref_count - 1
        )
        return False

    def snapshot(self) -> dict[str, Any]:
        """Return a fresh canonical JSON-shaped copy of the complete state."""
        return self._snapshot_for(self._state)

    def _snapshot_for(self, state: _State) -> dict[str, Any]:
        return {
            "version": 1,
            "config": self._config.copy(),
            "nextDescriptionId": state.next_description_id,
            "tables": [
                {
                    "pid": pid,
                    "bindings": [
                        {"fd": fd, "descriptionId": description_id}
                        for fd, description_id in sorted(bindings.items())
                    ],
                }
                for pid, bindings in sorted(state.tables.items())
            ],
            "descriptions": [
                {
                    "descriptionId": description_id,
                    "objectId": description.object_id,
                    "offset": description.offset,
                    "refCount": description.ref_count,
                }
                for description_id, description in sorted(state.descriptions.items())
            ],
            "history": [request.copy() for request in state.history],
        }
