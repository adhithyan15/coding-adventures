"""Pure reducers for HOS03's virtual readiness and completion profiles.

The state and transition records are frozen dataclasses containing tuples, so
each operation constructs a candidate value without mutating its input. The
package imports no HOS03 engine and performs no host I/O; a fixture adapter can
translate these records at the engine boundary.
"""

from __future__ import annotations

import math
import re
from dataclasses import dataclass

MAX_SAFE_INTEGER = 9_007_199_254_740_991
MAX_BYTES = 1_048_576
MAX_DESCRIPTORS = 32
MAX_REQUESTS = 128
MAX_EVENTS = 16
MAX_DELAY = 1_048_576
_IDENTIFIER = re.compile(r"[A-Za-z0-9._-]{1,32}\Z", re.ASCII)

type JsonValue = (
    None | bool | int | float | str | list[JsonValue] | dict[str, JsonValue]
)
type EffectValue = str | int | bool | tuple[str, ...]


@dataclass(frozen=True, slots=True)
class ProfileEffect:
    """One immutable profile effect before HOS03 adds tick and profile fields."""

    kind: str
    data: tuple[tuple[str, EffectValue], ...]

    def to_json(self) -> dict[str, JsonValue]:
        """Return a detached JSON record for an engine or fixture adapter."""
        return {
            key: list(value) if type(value) is tuple else value
            for key, value in self.data
        }


@dataclass(frozen=True, slots=True)
class Reduction[StateT]:
    """A candidate immutable state and its ordered effects."""

    state: StateT
    effects: tuple[ProfileEffect, ...]


@dataclass(frozen=True, slots=True)
class ReadinessDescriptor:
    id: str
    interest: tuple[str, ...]
    readable_bytes: int
    writable: bool

    def to_json(self) -> dict[str, JsonValue]:
        return {
            "id": self.id,
            "interest": list(self.interest),
            "readableBytes": self.readable_bytes,
            "writable": self.writable,
        }


@dataclass(frozen=True, slots=True)
class ReadinessState:
    descriptors: tuple[ReadinessDescriptor, ...]

    def to_json(self) -> dict[str, JsonValue]:
        return {"descriptors": [item.to_json() for item in self.descriptors]}

    @classmethod
    def from_json(cls, value: object) -> ReadinessState:
        """Validate and detach a profile state received at an adapter boundary."""
        record = _exact_record(value, {"descriptors"}, "readiness state")
        raw_descriptors = record["descriptors"]
        if type(raw_descriptors) is not list or len(raw_descriptors) > MAX_DESCRIPTORS:
            raise ValueError("readiness descriptors must be a bounded list")
        descriptors: list[ReadinessDescriptor] = []
        for raw in raw_descriptors:
            item = _exact_record(
                raw,
                {"id", "interest", "readableBytes", "writable"},
                "readiness descriptor",
            )
            identifier = _identifier(item["id"], "descriptor id")
            interest = _interest(item["interest"])
            readable_bytes = _integer(
                item["readableBytes"], "readableBytes", maximum=MAX_BYTES
            )
            writable = _boolean(item["writable"], "writable")
            descriptors.append(
                ReadinessDescriptor(identifier, interest, readable_bytes, writable)
            )
        _require_sorted_unique([item.id for item in descriptors], "descriptor IDs")
        return cls(tuple(descriptors))


@dataclass(frozen=True, slots=True)
class CompletionDescriptor:
    id: str

    def to_json(self) -> dict[str, JsonValue]:
        return {"id": self.id}


@dataclass(frozen=True, slots=True)
class RequestRecord:
    id: str
    descriptor: str
    operation: str
    due_at: int
    result_bytes: int

    def to_json(self) -> dict[str, JsonValue]:
        return {
            "id": self.id,
            "descriptor": self.descriptor,
            "operation": self.operation,
            "dueAt": self.due_at,
            "resultBytes": self.result_bytes,
        }


@dataclass(frozen=True, slots=True)
class CompletionState:
    now: int
    descriptors: tuple[CompletionDescriptor, ...]
    issued_requests: tuple[str, ...]
    pending: tuple[RequestRecord, ...]
    completions: tuple[RequestRecord, ...]

    def to_json(self) -> dict[str, JsonValue]:
        return {
            "now": self.now,
            "descriptors": [item.to_json() for item in self.descriptors],
            "issuedRequests": list(self.issued_requests),
            "pending": [item.to_json() for item in self.pending],
            "completions": [item.to_json() for item in self.completions],
        }

    @classmethod
    def from_json(cls, value: object) -> CompletionState:
        """Validate and detach a profile state received at an adapter boundary."""
        record = _exact_record(
            value,
            {"now", "descriptors", "issuedRequests", "pending", "completions"},
            "completion state",
        )
        now = _integer(record["now"], "now")
        raw_descriptors = record["descriptors"]
        if type(raw_descriptors) is not list or len(raw_descriptors) > MAX_DESCRIPTORS:
            raise ValueError("completion descriptors must be a bounded list")
        descriptors: list[CompletionDescriptor] = []
        for raw in raw_descriptors:
            item = _exact_record(raw, {"id"}, "completion descriptor")
            descriptors.append(CompletionDescriptor(_identifier(item["id"], "id")))
        _require_sorted_unique([item.id for item in descriptors], "descriptor IDs")

        raw_issued = record["issuedRequests"]
        if type(raw_issued) is not list or len(raw_issued) > MAX_REQUESTS:
            raise ValueError("issued request IDs must be a bounded list")
        issued = tuple(_identifier(item, "request id") for item in raw_issued)
        _require_sorted_unique(list(issued), "issued request IDs")

        pending = _request_records(record["pending"], "pending requests")
        completions = _request_records(record["completions"], "completions")
        _require_sorted_records(pending, "pending requests")
        _require_sorted_records(completions, "completions")
        issued_set = set(issued)
        queued_ids = [item.id for item in (*pending, *completions)]
        if len(queued_ids) != len(set(queued_ids)):
            raise ValueError("request cannot be both pending and complete")
        if any(item not in issued_set for item in queued_ids):
            raise ValueError("queued requests must have been issued")
        descriptor_ids = {item.id for item in descriptors}
        if any(item.descriptor not in descriptor_ids for item in pending):
            raise ValueError("pending requests require an open descriptor")
        state = cls(now, tuple(descriptors), issued, pending, completions)
        _validate_completion_state(state)
        return state


def _exact_record(value: object, keys: set[str], label: str) -> dict[str, object]:
    if type(value) is not dict or set(value) != keys:
        raise ValueError(f"{label} must contain exactly {sorted(keys)}")
    return value


def _identifier(value: object, label: str) -> str:
    if type(value) is not str or _IDENTIFIER.fullmatch(value) is None:
        raise ValueError(f"{label} must match [A-Za-z0-9._-]{{1,32}}")
    return value


def _integer(
    value: object,
    label: str,
    *,
    minimum: int = 0,
    maximum: int = MAX_SAFE_INTEGER,
) -> int:
    if type(value) is int:
        number = value
    elif type(value) is float and math.isfinite(value) and value.is_integer():
        number = int(value)
    else:
        raise ValueError(f"{label} must be an integral finite JSON number")
    if not minimum <= number <= maximum:
        raise ValueError(f"{label} must be in [{minimum},{maximum}]")
    return number


def _boolean(value: object, label: str) -> bool:
    if type(value) is not bool:
        raise ValueError(f"{label} must be boolean")
    return value


def _interest(value: object) -> tuple[str, ...]:
    if type(value) is not list or any(type(item) is not str for item in value):
        raise ValueError("interest must be a list of strings")
    result = tuple(value)
    if result not in (("read",), ("write",), ("read", "write")):
        raise ValueError("interest must be read, write, or [read, write]")
    return result


def _operation(value: object) -> str:
    if value not in ("read", "write") or type(value) is not str:
        raise ValueError("operation must be read or write")
    return value


def _require_sorted_unique(values: list[str], label: str) -> None:
    if values != sorted(set(values)):
        raise ValueError(f"{label} must be unique and sorted")


def _request_records(value: object, label: str) -> tuple[RequestRecord, ...]:
    if type(value) is not list or len(value) > MAX_REQUESTS:
        raise ValueError(f"{label} must be a bounded list")
    result: list[RequestRecord] = []
    for raw in value:
        item = _exact_record(
            raw,
            {"id", "descriptor", "operation", "dueAt", "resultBytes"},
            "request record",
        )
        result.append(
            RequestRecord(
                _identifier(item["id"], "request id"),
                _identifier(item["descriptor"], "descriptor id"),
                _operation(item["operation"]),
                _integer(item["dueAt"], "dueAt"),
                _integer(item["resultBytes"], "resultBytes", maximum=MAX_BYTES),
            )
        )
    return tuple(result)


def _require_sorted_records(values: tuple[RequestRecord, ...], label: str) -> None:
    keys = [(item.due_at, item.id) for item in values]
    if keys != sorted(keys) or len({item.id for item in values}) != len(values):
        raise ValueError(f"{label} must be unique and sorted by (dueAt, id)")


def _effect(kind: str, **data: EffectValue) -> ProfileEffect:
    return ProfileEffect(kind, tuple(data.items()))


def _rejected[StateT](state: StateT, operation: str, reason: str) -> Reduction[StateT]:
    return Reduction(
        state,
        (_effect("io.rejected", operation=operation, reason=reason),),
    )


def _ready_descriptor(
    descriptors: tuple[ReadinessDescriptor, ...], identifier: str
) -> ReadinessDescriptor | None:
    return next((item for item in descriptors if item.id == identifier), None)


class VirtualReadinessProfile:
    """Level-like virtual readiness over bounded in-memory descriptors."""

    profile_id = "virtual-readiness-v1"

    def initial_state(self) -> ReadinessState:
        return ReadinessState(())

    def state_from_json(self, value: object) -> ReadinessState:
        return ReadinessState.from_json(value)

    def apply(
        self, state: ReadinessState, kind: str, data: object
    ) -> Reduction[ReadinessState]:
        _validate_readiness_state(state)
        if type(kind) is not str:
            raise ValueError("stimulus kind must be a string")

        if kind == "clock.tick":
            _exact_record(data, set(), kind)
            return Reduction(state, ())

        if kind == "descriptor.open":
            item = _exact_record(data, {"id", "interest", "writable"}, kind)
            identifier = _identifier(item["id"], "descriptor id")
            interest = _interest(item["interest"])
            writable = _boolean(item["writable"], "writable")
            if _ready_descriptor(state.descriptors, identifier) is not None:
                return _rejected(state, kind, "duplicate-descriptor")
            if len(state.descriptors) >= MAX_DESCRIPTORS:
                return _rejected(state, kind, "descriptor-limit")
            descriptor = ReadinessDescriptor(identifier, interest, 0, writable)
            next_state = ReadinessState(
                tuple(
                    sorted((*state.descriptors, descriptor), key=lambda item: item.id)
                )
            )
            return Reduction(next_state, (_effect("descriptor.opened", id=identifier),))

        if kind == "readiness.inject":
            item = _exact_record(data, {"id", "bytes"}, kind)
            identifier = _identifier(item["id"], "descriptor id")
            count = _integer(item["bytes"], "bytes", maximum=MAX_BYTES)
            descriptor = _ready_descriptor(state.descriptors, identifier)
            if descriptor is None:
                return _rejected(state, kind, "unknown-descriptor")
            total = descriptor.readable_bytes + count
            if total > MAX_BYTES:
                return _rejected(state, kind, "byte-limit")
            next_state = _replace_readiness(
                state,
                ReadinessDescriptor(
                    descriptor.id, descriptor.interest, total, descriptor.writable
                ),
            )
            return Reduction(
                next_state,
                (_effect("readiness.injected", id=identifier, bytesAvailable=total),),
            )

        if kind == "readiness.set-writable":
            item = _exact_record(data, {"id", "writable"}, kind)
            identifier = _identifier(item["id"], "descriptor id")
            writable = _boolean(item["writable"], "writable")
            descriptor = _ready_descriptor(state.descriptors, identifier)
            if descriptor is None:
                return _rejected(state, kind, "unknown-descriptor")
            next_state = _replace_readiness(
                state,
                ReadinessDescriptor(
                    descriptor.id,
                    descriptor.interest,
                    descriptor.readable_bytes,
                    writable,
                ),
            )
            return Reduction(
                next_state,
                (_effect("readiness.writable-set", id=identifier, writable=writable),),
            )

        if kind == "read.consume":
            item = _exact_record(data, {"id", "bytes"}, kind)
            identifier = _identifier(item["id"], "descriptor id")
            count = _integer(item["bytes"], "bytes", maximum=MAX_BYTES)
            descriptor = _ready_descriptor(state.descriptors, identifier)
            if descriptor is None:
                return _rejected(state, kind, "unknown-descriptor")
            if count > descriptor.readable_bytes:
                return _rejected(state, kind, "insufficient-readable-bytes")
            remaining = descriptor.readable_bytes - count
            next_state = _replace_readiness(
                state,
                ReadinessDescriptor(
                    descriptor.id,
                    descriptor.interest,
                    remaining,
                    descriptor.writable,
                ),
            )
            return Reduction(
                next_state,
                (
                    _effect(
                        "read.consumed",
                        id=identifier,
                        bytes=count,
                        bytesRemaining=remaining,
                    ),
                ),
            )

        if kind == "descriptor.close":
            item = _exact_record(data, {"id"}, kind)
            identifier = _identifier(item["id"], "descriptor id")
            descriptor = _ready_descriptor(state.descriptors, identifier)
            if descriptor is None:
                return _rejected(state, kind, "unknown-descriptor")
            next_state = ReadinessState(
                tuple(item for item in state.descriptors if item.id != identifier)
            )
            return Reduction(next_state, (_effect("descriptor.closed", id=identifier),))

        if kind == "readiness.poll":
            item = _exact_record(data, {"maxEvents"}, kind)
            limit = _integer(item["maxEvents"], "maxEvents")
            if not 1 <= limit <= MAX_EVENTS:
                return _rejected(state, kind, "event-limit")
            effects: list[ProfileEffect] = []
            for descriptor in state.descriptors:
                events: list[str] = []
                if "read" in descriptor.interest and descriptor.readable_bytes > 0:
                    events.append("readable")
                if "write" in descriptor.interest and descriptor.writable:
                    events.append("writable")
                if events:
                    effects.append(
                        _effect("io.ready", id=descriptor.id, events=tuple(events))
                    )
                    if len(effects) == limit:
                        break
            if not effects:
                effects.append(_effect("io.poll.empty"))
            return Reduction(state, tuple(effects))

        raise ValueError(f"unsupported readiness stimulus kind: {kind}")


def _replace_readiness(
    state: ReadinessState, replacement: ReadinessDescriptor
) -> ReadinessState:
    return ReadinessState(
        tuple(
            replacement if item.id == replacement.id else item
            for item in state.descriptors
        )
    )


def _validate_readiness_state(state: object) -> None:
    if type(state) is not ReadinessState:
        raise ValueError("state must be ReadinessState")
    if type(state.descriptors) is not tuple:
        raise ValueError("readiness descriptors must be immutable")
    if len(state.descriptors) > MAX_DESCRIPTORS:
        raise ValueError("readiness descriptor limit reached")
    identifiers: list[str] = []
    for item in state.descriptors:
        if type(item) is not ReadinessDescriptor:
            raise ValueError("invalid readiness descriptor record")
        if type(item.interest) is not tuple:
            raise ValueError("readiness interest must be immutable")
        _identifier(item.id, "descriptor id")
        if _interest(list(item.interest)) != item.interest:
            raise ValueError("invalid readiness interest")
        _integer(item.readable_bytes, "readableBytes", maximum=MAX_BYTES)
        _boolean(item.writable, "writable")
        identifiers.append(item.id)
    _require_sorted_unique(identifiers, "descriptor IDs")


class VirtualCompletionProfile:
    """Virtual submitted operations completed by explicit time advances."""

    profile_id = "virtual-completion-v1"

    def initial_state(self) -> CompletionState:
        return CompletionState(0, (), (), (), ())

    def state_from_json(self, value: object) -> CompletionState:
        return CompletionState.from_json(value)

    def apply(
        self, state: CompletionState, kind: str, data: object
    ) -> Reduction[CompletionState]:
        _validate_completion_state(state)
        if type(kind) is not str:
            raise ValueError("stimulus kind must be a string")

        if kind == "clock.tick":
            _exact_record(data, set(), kind)
            return Reduction(state, ())

        if kind == "descriptor.open":
            item = _exact_record(data, {"id"}, kind)
            identifier = _identifier(item["id"], "descriptor id")
            if any(candidate.id == identifier for candidate in state.descriptors):
                return _rejected(state, kind, "duplicate-descriptor")
            if len(state.descriptors) >= MAX_DESCRIPTORS:
                return _rejected(state, kind, "descriptor-limit")
            descriptor = CompletionDescriptor(identifier)
            next_state = CompletionState(
                state.now,
                tuple(
                    sorted((*state.descriptors, descriptor), key=lambda item: item.id)
                ),
                state.issued_requests,
                state.pending,
                state.completions,
            )
            return Reduction(next_state, (_effect("descriptor.opened", id=identifier),))

        if kind == "descriptor.close":
            item = _exact_record(data, {"id"}, kind)
            identifier = _identifier(item["id"], "descriptor id")
            if not any(candidate.id == identifier for candidate in state.descriptors):
                return _rejected(state, kind, "unknown-descriptor")
            if any(candidate.descriptor == identifier for candidate in state.pending):
                return _rejected(state, kind, "descriptor-busy")
            next_state = CompletionState(
                state.now,
                tuple(item for item in state.descriptors if item.id != identifier),
                state.issued_requests,
                state.pending,
                state.completions,
            )
            return Reduction(next_state, (_effect("descriptor.closed", id=identifier),))

        if kind == "request.submit":
            item = _exact_record(
                data, {"id", "descriptor", "operation", "delay", "resultBytes"}, kind
            )
            identifier = _identifier(item["id"], "request id")
            descriptor_id = _identifier(item["descriptor"], "descriptor id")
            operation = _operation(item["operation"])
            delay = _integer(item["delay"], "delay", minimum=1, maximum=MAX_DELAY)
            result_bytes = _integer(
                item["resultBytes"], "resultBytes", maximum=MAX_BYTES
            )
            if identifier in state.issued_requests:
                return _rejected(state, kind, "duplicate-request")
            if not any(item.id == descriptor_id for item in state.descriptors):
                return _rejected(state, kind, "unknown-descriptor")
            if len(state.issued_requests) >= MAX_REQUESTS:
                return _rejected(state, kind, "request-limit")
            if state.now > MAX_SAFE_INTEGER - delay:
                return _rejected(state, kind, "time-overflow")
            due_at = state.now + delay
            request = RequestRecord(
                identifier, descriptor_id, operation, due_at, result_bytes
            )
            next_state = CompletionState(
                state.now,
                state.descriptors,
                tuple(sorted((*state.issued_requests, identifier))),
                tuple(sorted((*state.pending, request), key=_request_key)),
                state.completions,
            )
            return Reduction(
                next_state,
                (
                    _effect(
                        "io.request-submitted",
                        id=identifier,
                        descriptor=descriptor_id,
                        operation=operation,
                        dueAt=due_at,
                        resultBytes=result_bytes,
                    ),
                ),
            )

        if kind == "request.cancel":
            item = _exact_record(data, {"id"}, kind)
            identifier = _identifier(item["id"], "request id")
            request = next(
                (
                    candidate
                    for candidate in state.pending
                    if candidate.id == identifier
                ),
                None,
            )
            if request is None:
                return _rejected(state, kind, "request-not-pending")
            next_state = CompletionState(
                state.now,
                state.descriptors,
                state.issued_requests,
                tuple(item for item in state.pending if item.id != identifier),
                state.completions,
            )
            return Reduction(
                next_state, (_effect("io.request-cancelled", id=identifier),)
            )

        if kind == "clock.advance":
            item = _exact_record(data, {"to"}, kind)
            target = _integer(item["to"], "to")
            if target < state.now:
                return _rejected(state, kind, "time-reversal")
            due = tuple(
                request for request in state.pending if request.due_at <= target
            )
            remaining = tuple(
                request for request in state.pending if request.due_at > target
            )
            next_state = CompletionState(
                target,
                state.descriptors,
                state.issued_requests,
                remaining,
                tuple(sorted((*state.completions, *due), key=_request_key)),
            )
            effects = [_effect("clock.advanced", **{"from": state.now, "to": target})]
            effects.extend(
                _effect(
                    "io.completion-enqueued",
                    id=request.id,
                    descriptor=request.descriptor,
                    operation=request.operation,
                    dueAt=request.due_at,
                    resultBytes=request.result_bytes,
                )
                for request in due
            )
            return Reduction(next_state, tuple(effects))

        if kind == "completion.dequeue":
            item = _exact_record(data, {"maxItems"}, kind)
            limit = _integer(item["maxItems"], "maxItems")
            if not 1 <= limit <= MAX_EVENTS:
                return _rejected(state, kind, "completion-limit")
            removed = state.completions[:limit]
            if not removed:
                return Reduction(state, (_effect("io.completion.empty"),))
            next_state = CompletionState(
                state.now,
                state.descriptors,
                state.issued_requests,
                state.pending,
                state.completions[len(removed) :],
            )
            effects = tuple(
                _effect(
                    "io.completion-dequeued",
                    id=request.id,
                    descriptor=request.descriptor,
                    operation=request.operation,
                    resultBytes=request.result_bytes,
                )
                for request in removed
            )
            return Reduction(next_state, effects)

        raise ValueError(f"unsupported completion stimulus kind: {kind}")


def _request_key(request: RequestRecord) -> tuple[int, str]:
    return request.due_at, request.id


def _validate_completion_state(state: object) -> None:
    if type(state) is not CompletionState:
        raise ValueError("state must be CompletionState")
    if any(
        type(value) is not tuple
        for value in (
            state.descriptors,
            state.issued_requests,
            state.pending,
            state.completions,
        )
    ):
        raise ValueError("completion collections must be immutable")
    _integer(state.now, "now")
    if len(state.descriptors) > MAX_DESCRIPTORS:
        raise ValueError("completion descriptor limit reached")
    descriptor_ids: list[str] = []
    for item in state.descriptors:
        if type(item) is not CompletionDescriptor:
            raise ValueError("invalid completion descriptor record")
        descriptor_ids.append(_identifier(item.id, "descriptor id"))
    _require_sorted_unique(descriptor_ids, "descriptor IDs")
    _require_sorted_unique(list(state.issued_requests), "issued request IDs")
    if len(state.issued_requests) > MAX_REQUESTS:
        raise ValueError("issued request limit reached")
    for item in state.issued_requests:
        _identifier(item, "request id")
    for request in (*state.pending, *state.completions):
        if type(request) is not RequestRecord:
            raise ValueError("invalid request record")
        _identifier(request.id, "request id")
        _identifier(request.descriptor, "descriptor id")
        _operation(request.operation)
        _integer(request.due_at, "dueAt")
        _integer(request.result_bytes, "resultBytes", maximum=MAX_BYTES)
    _require_sorted_records(state.pending, "pending requests")
    _require_sorted_records(state.completions, "completions")
    issued = set(state.issued_requests)
    queued = [item.id for item in (*state.pending, *state.completions)]
    if len(queued) != len(set(queued)) or any(item not in issued for item in queued):
        raise ValueError("request queues do not match issued IDs")
    open_descriptors = set(descriptor_ids)
    if any(item.descriptor not in open_descriptors for item in state.pending):
        raise ValueError("pending request has no open descriptor")
    if any(item.due_at <= state.now for item in state.pending):
        raise ValueError("due requests must already be in the completion queue")
    if any(item.due_at > state.now for item in state.completions):
        raise ValueError("completion cannot be queued before its deadline")


__all__ = [
    "CompletionDescriptor",
    "CompletionState",
    "ProfileEffect",
    "ReadinessDescriptor",
    "ReadinessState",
    "Reduction",
    "RequestRecord",
    "VirtualCompletionProfile",
    "VirtualReadinessProfile",
]
