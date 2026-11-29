"""Deterministic, profile-neutral HOS03 event machine.

The machine copies bounded JSON at every ownership boundary. A profile only
receives detached state and stimulus values; the machine commits its new state,
queue consumption, tick, history, and effects after validating the entire
candidate transition and the snapshot that the commit would produce.
"""

from __future__ import annotations

import json
import math
import sys
from collections import deque
from dataclasses import dataclass, field
from typing import Protocol

# Python integers are exact, but interoperable JSON numbers must remain finite
# when read by binary64 implementations. This bound is magnitude-only: accepted
# values remain Python integers, and booleans are handled as their own type.
type JsonValue = (
    None | bool | int | float | str | list[JsonValue] | dict[str, JsonValue]
)
MAX_JSON_DEPTH = 64
MAX_JSON_NODES = 100_000
MAX_STRING_UNITS = 1_000_000
MAX_TOTAL_TEXT_UNITS = 10_000_000
MAX_RUN_BUDGET = 1_000_000
MAX_SAFE_TICK = 9_007_199_254_740_991
MAX_QUEUE_ITEMS = 1_000_000
MAX_JSON_INTEGER = int(sys.float_info.max)


class MachineError(ValueError):
    """A malformed input, invalid profile result, or exhausted local bound."""


@dataclass(frozen=True, slots=True)
class Stimulus:
    """One data-only external input consumed by a machine transition."""

    kind: str
    data: dict[str, JsonValue]


@dataclass(frozen=True, slots=True)
class Effect:
    """A profile-owned event before the machine adds tick and profile fields."""

    kind: str
    data: dict[str, JsonValue]


@dataclass(frozen=True, slots=True)
class Transition:
    """Candidate profile state and its ordered effects."""

    state: JsonValue
    effects: list[Effect]


class Profile(Protocol):
    """Policy reducer called with detached values and the next logical tick."""

    @property
    def profile_id(self) -> str: ...

    def initial_state(self) -> JsonValue: ...

    def transition(
        self, state: JsonValue, tick: int, stimulus: Stimulus
    ) -> Transition: ...


@dataclass(slots=True)
class _Budget:
    nodes: int = 0
    text_units: int = 0


@dataclass(frozen=True, slots=True)
class _Metrics:
    nodes: int
    text_units: int
    max_depth: int


@dataclass(frozen=True, slots=True)
class _Entry:
    stimulus: Stimulus
    metrics: _Metrics


@dataclass(slots=True)
class _Aggregate:
    """Composable collection metrics with constant-size depth bookkeeping."""

    nodes: int = 0
    text_units: int = 0
    count: int = 0
    _depth_counts: list[int] = field(default_factory=lambda: [0] * (MAX_JSON_DEPTH + 1))

    def add(self, metrics: _Metrics) -> None:
        self.nodes += metrics.nodes
        self.text_units += metrics.text_units
        self.count += 1
        self._depth_counts[metrics.max_depth] += 1

    def remove(self, metrics: _Metrics) -> None:
        self.nodes -= metrics.nodes
        self.text_units -= metrics.text_units
        self.count -= 1
        self._depth_counts[metrics.max_depth] -= 1

    def copy(self) -> _Aggregate:
        return _Aggregate(
            self.nodes,
            self.text_units,
            self.count,
            self._depth_counts.copy(),
        )

    @property
    def max_depth(self) -> int:
        for depth in range(MAX_JSON_DEPTH, -1, -1):
            if self._depth_counts[depth]:
                return depth
        return 0


def _utf16_units(value: str) -> int:
    """Count UTF-16 code units, including lone surrogates as one unit."""
    return len(value.encode("utf-16-le", errors="surrogatepass")) // 2


def _copy_json_metrics(
    value: object,
    label: str,
    depth: int = 0,
    budget: _Budget | None = None,
) -> tuple[JsonValue, _Metrics]:
    """Copy JSON and return subtree metrics while checking the shared budget."""
    if budget is None:
        budget = _Budget()
    if depth > MAX_JSON_DEPTH:
        raise MachineError(f"{label} exceeds maximum JSON depth")
    budget.nodes += 1
    if budget.nodes > MAX_JSON_NODES:
        raise MachineError(f"{label} exceeds maximum JSON node count")

    value_type = type(value)
    if value is None or value_type is bool:
        return value, _Metrics(1, 0, 0)
    if value_type is int:
        if abs(value) > MAX_JSON_INTEGER:
            raise MachineError(f"{label} integer exceeds finite binary64 magnitude")
        return value, _Metrics(1, 0, 0)
    if value_type is float:
        if not math.isfinite(value):
            raise MachineError(f"{label} numbers must be finite")
        return (0 if value == 0 else value), _Metrics(1, 0, 0)
    if value_type is str:
        units = _utf16_units(value)
        if units > MAX_STRING_UNITS:
            raise MachineError(f"{label} string exceeds maximum length")
        budget.text_units += units
        if budget.text_units > MAX_TOTAL_TEXT_UNITS:
            raise MachineError(f"{label} exceeds aggregate text limit")
        return value, _Metrics(1, units, 0)
    if value_type is list:
        if len(value) > MAX_JSON_NODES:
            raise MachineError(f"{label} exceeds maximum JSON node count")
        result: list[JsonValue] = []
        nodes = 1
        text_units = 0
        max_depth = 0
        for item in value:
            copied, metrics = _copy_json_metrics(item, label, depth + 1, budget)
            result.append(copied)
            nodes += metrics.nodes
            text_units += metrics.text_units
            max_depth = max(max_depth, metrics.max_depth + 1)
        return result, _Metrics(nodes, text_units, max_depth)
    if value_type is dict:
        if len(value) > MAX_JSON_NODES:
            raise MachineError(f"{label} exceeds maximum JSON node count")
        if any(type(key) is not str for key in value):
            raise MachineError(f"{label} record keys must be strings")
        result: dict[str, JsonValue] = {}
        nodes = 1
        text_units = 0
        max_depth = 0
        for key in sorted(value):
            units = _utf16_units(key)
            if units > MAX_STRING_UNITS:
                raise MachineError(f"{label} key exceeds maximum length")
            budget.text_units += units
            if budget.text_units > MAX_TOTAL_TEXT_UNITS:
                raise MachineError(f"{label} exceeds aggregate text limit")
            copied, metrics = _copy_json_metrics(value[key], label, depth + 1, budget)
            result[key] = copied
            nodes += metrics.nodes
            text_units += units + metrics.text_units
            max_depth = max(max_depth, metrics.max_depth + 1)
        return result, _Metrics(nodes, text_units, max_depth)
    raise MachineError(f"{label} must contain only JSON values")


def _copy_json(value: object, label: str) -> JsonValue:
    return _copy_json_metrics(value, label)[0]


def _measure_json(value: JsonValue) -> _Metrics:
    """Measure a value already normalized at a trust boundary."""
    if value is None or type(value) in (bool, int, float):
        return _Metrics(1, 0, 0)
    if type(value) is str:
        return _Metrics(1, _utf16_units(value), 0)
    if type(value) is list:
        nodes = 1
        text_units = 0
        max_depth = 0
        for item in value:
            metrics = _measure_json(item)
            nodes += metrics.nodes
            text_units += metrics.text_units
            max_depth = max(max_depth, metrics.max_depth + 1)
        return _Metrics(nodes, text_units, max_depth)
    if type(value) is dict:
        nodes = 1
        text_units = 0
        max_depth = 0
        for key, item in value.items():
            metrics = _measure_json(item)
            nodes += metrics.nodes
            text_units += _utf16_units(key) + metrics.text_units
            max_depth = max(max_depth, metrics.max_depth + 1)
        return _Metrics(nodes, text_units, max_depth)
    raise AssertionError("metrics are only computed from normalized JSON")


def _stimulus_value(stimulus: Stimulus) -> dict[str, JsonValue]:
    return {"kind": stimulus.kind, "data": stimulus.data}


def _stimulus_from_normalized(value: object) -> Stimulus:
    if type(value) is not dict or set(value) != {"kind", "data"}:
        raise MachineError("stimulus must contain exactly kind and data")
    kind = value["kind"]
    data = value["data"]
    if type(kind) is not str or not kind:
        raise MachineError("stimulus kind is required")
    if type(data) is not dict:
        raise MachineError("stimulus data must be a JSON record")
    return Stimulus(kind, data)


def _normalize_stimulus(value: object) -> _Entry:
    source = _stimulus_value(value) if isinstance(value, Stimulus) else value
    copied, metrics = _copy_json_metrics(source, "stimulus")
    return _Entry(_stimulus_from_normalized(copied), metrics)


def _entry_from_normalized(value: object) -> _Entry:
    stimulus = _stimulus_from_normalized(value)
    return _Entry(stimulus, _measure_json(value))


def _effect_value(effect: Effect) -> dict[str, JsonValue]:
    if not isinstance(effect, Effect):
        raise MachineError("profile effects must be Effect values")
    if type(effect.kind) is not str or not effect.kind:
        raise MachineError("effect kind is required")
    if type(effect.data) is not dict:
        raise MachineError("effect data must be a JSON record")
    return {"kind": effect.kind, "data": effect.data}


def _json_bytes(value: object) -> bytes:
    return json.dumps(
        value,
        ensure_ascii=True,
        allow_nan=False,
        sort_keys=True,
        separators=(",", ":"),
    ).encode("utf-8", errors="surrogatepass")


def _reject_constant(value: str) -> None:
    raise MachineError(f"invalid JSON number: {value}")


def _unique_object(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise MachineError(f"duplicate JSON key: {key}")
        result[key] = value
    return result


_SNAPSHOT_KEY_TEXT = sum(
    _utf16_units(key)
    for key in ("schemaVersion", "profile", "tick", "state", "pending", "history")
)


def _check_snapshot_budget(
    profile_id: str,
    state: _Metrics,
    pending: _Aggregate,
    history: _Aggregate,
) -> None:
    """Check the serialized envelope from cached subtree aggregates in O(1)."""
    nodes = 6 + state.nodes + pending.nodes + history.nodes
    text_units = (
        _SNAPSHOT_KEY_TEXT
        + _utf16_units(profile_id)
        + state.text_units
        + pending.text_units
        + history.text_units
    )
    max_depth = max(1, state.max_depth + 1)
    if pending.count:
        max_depth = max(max_depth, pending.max_depth + 2)
    if history.count:
        max_depth = max(max_depth, history.max_depth + 2)
    if max_depth > MAX_JSON_DEPTH:
        raise MachineError("snapshot exceeds maximum JSON depth")
    if nodes > MAX_JSON_NODES:
        raise MachineError("snapshot exceeds maximum JSON node count")
    if text_units > MAX_TOTAL_TEXT_UNITS:
        raise MachineError("snapshot exceeds aggregate text limit")


class Machine:
    """A deterministic event queue and replayable profile-state owner."""

    __slots__ = (
        "_profile",
        "_profile_id",
        "_tick",
        "_state",
        "_state_metrics",
        "_pending",
        "_pending_metrics",
        "_history",
        "_history_metrics",
        "_trace",
    )

    def __init__(self, profile: Profile) -> None:
        profile_id = getattr(profile, "profile_id", None)
        if type(profile_id) is not str or not profile_id:
            raise MachineError("profile ID is required")
        _copy_json_metrics(profile_id, "profile ID")
        self._profile = profile
        self._profile_id = profile_id
        self._tick = 0
        self._state, self._state_metrics = _copy_json_metrics(
            profile.initial_state(), "profile state"
        )
        self._pending: deque[_Entry] = deque()
        self._pending_metrics = _Aggregate()
        self._history: list[_Entry] = []
        self._history_metrics = _Aggregate()
        self._trace: list[dict[str, JsonValue]] = []
        _check_snapshot_budget(
            self._profile_id,
            self._state_metrics,
            self._pending_metrics,
            self._history_metrics,
        )

    @property
    def tick(self) -> int:
        return self._tick

    @property
    def profile_id(self) -> str:
        return self._profile_id

    @property
    def state(self) -> JsonValue:
        return _copy_json(self._state, "profile state")

    @property
    def events(self) -> list[dict[str, JsonValue]]:
        return [_copy_json(event, "trace event") for event in self._trace]

    @property
    def pending(self) -> list[dict[str, JsonValue]]:
        return [
            _copy_json(_stimulus_value(item.stimulus), "pending stimulus")
            for item in self._pending
        ]

    @property
    def history(self) -> list[dict[str, JsonValue]]:
        return [
            _copy_json(_stimulus_value(item.stimulus), "history stimulus")
            for item in self._history
        ]

    def inject(self, stimulus: Stimulus | dict[str, JsonValue]) -> None:
        """Append one normalized input if its future snapshot remains bounded."""
        if len(self._pending) >= MAX_QUEUE_ITEMS:
            raise MachineError("pending stimulus limit reached")
        entry = _normalize_stimulus(stimulus)
        pending_after = self._pending_metrics.copy()
        pending_after.add(entry.metrics)
        _check_snapshot_budget(
            self._profile_id,
            self._state_metrics,
            pending_after,
            self._history_metrics,
        )
        self._pending.append(entry)
        self._pending_metrics = pending_after

    def step(self) -> list[dict[str, JsonValue]]:
        """Consume one queued input, or one synthesized clock.tick."""
        start = len(self._trace)
        self._transition_once()
        return [_copy_json(event, "step effect") for event in self._trace[start:]]

    def run(self, budget: int) -> list[dict[str, JsonValue]]:
        """Run zero to one million transitions; prior steps survive later errors."""
        if type(budget) is not int or not 0 <= budget <= MAX_RUN_BUDGET:
            raise MachineError(f"run budget must be in [0,{MAX_RUN_BUDGET}]")
        start = len(self._trace)
        for _ in range(budget):
            self._transition_once()
        return [_copy_json(event, "run effect") for event in self._trace[start:]]

    def snapshot(self) -> dict[str, JsonValue]:
        """Return a detached, bounded versioned state, queue, and history."""
        _check_snapshot_budget(
            self._profile_id,
            self._state_metrics,
            self._pending_metrics,
            self._history_metrics,
        )
        value = {
            "schemaVersion": 1,
            "profile": self._profile_id,
            "tick": self._tick,
            "state": self._state,
            "pending": [_stimulus_value(item.stimulus) for item in self._pending],
            "history": [_stimulus_value(item.stimulus) for item in self._history],
        }
        return _copy_json(value, "snapshot")

    def serialize(self) -> str:
        """Serialize a deterministic compact JSON snapshot."""
        return _json_bytes(self.snapshot()).decode("utf-8", errors="surrogatepass")

    @classmethod
    def restore(cls, profile: Profile, encoded: str | bytes) -> Machine:
        """Normalize the whole envelope once, then replay its bounded history."""
        try:
            parsed = json.loads(
                encoded,
                object_pairs_hook=_unique_object,
                parse_constant=_reject_constant,
            )
        except MachineError:
            raise
        except (ValueError, UnicodeDecodeError, RecursionError, TypeError) as error:
            raise MachineError("snapshot is not valid JSON") from error
        normalized, _ = _copy_json_metrics(parsed, "snapshot")
        if type(normalized) is not dict or set(normalized) != {
            "schemaVersion",
            "profile",
            "tick",
            "state",
            "pending",
            "history",
        }:
            raise MachineError("snapshot fields are invalid")
        if (
            type(normalized["schemaVersion"]) is not int
            or normalized["schemaVersion"] != 1
        ):
            raise MachineError("snapshot schema mismatch")
        profile_id = getattr(profile, "profile_id", None)
        if (
            type(normalized["profile"]) is not str
            or normalized["profile"] != profile_id
        ):
            raise MachineError("snapshot profile mismatch")
        tick = normalized["tick"]
        history = normalized["history"]
        pending = normalized["pending"]
        if type(tick) is not int or not 0 <= tick <= MAX_SAFE_TICK:
            raise MachineError("snapshot tick is invalid")
        if type(history) is not list or len(history) > MAX_QUEUE_ITEMS:
            raise MachineError("snapshot history is invalid")
        if type(pending) is not list or len(pending) > MAX_QUEUE_ITEMS:
            raise MachineError("snapshot pending queue is invalid")

        history_entries = [_entry_from_normalized(item) for item in history]
        pending_entries = [_entry_from_normalized(item) for item in pending]
        expected_state = normalized["state"]
        expected_state_metrics = _measure_json(expected_state)

        machine = cls(profile)
        for entry in history_entries:
            machine._transition_once(entry)
        if machine.tick != tick or _json_bytes(machine._state) != _json_bytes(
            expected_state
        ):
            raise MachineError("snapshot state does not match replayed history")

        pending_metrics = _Aggregate()
        for entry in pending_entries:
            pending_metrics.add(entry.metrics)
        _check_snapshot_budget(
            machine._profile_id,
            expected_state_metrics,
            pending_metrics,
            machine._history_metrics,
        )
        machine._pending = deque(pending_entries)
        machine._pending_metrics = pending_metrics
        return machine

    @classmethod
    def replay(cls, profile: Profile, history: list[object]) -> Machine:
        """Create a machine by applying an explicit bounded stimulus history."""
        if type(history) is not list or len(history) > MAX_QUEUE_ITEMS:
            raise MachineError("replay history is invalid")
        entries = [_normalize_stimulus(item) for item in history]
        machine = cls(profile)
        for entry in entries:
            machine._transition_once(entry)
        return machine

    def _transition_once(self, explicit: _Entry | None = None) -> None:
        if self._tick >= MAX_SAFE_TICK:
            raise MachineError("logical tick limit reached")
        consume_pending = explicit is None and bool(self._pending)
        entry = (
            explicit
            if explicit is not None
            else (
                self._pending[0]
                if consume_pending
                else _normalize_stimulus(Stimulus("clock.tick", {}))
            )
        )
        if len(self._history) >= MAX_QUEUE_ITEMS:
            raise MachineError("replay history limit reached")
        state_copy = _copy_json(self._state, "profile state")
        input_value, _ = _copy_json_metrics(
            _stimulus_value(entry.stimulus), "profile input"
        )
        input_copy = _stimulus_from_normalized(input_value)
        transition = self._profile.transition(state_copy, self._tick + 1, input_copy)
        if (
            not isinstance(transition, Transition)
            or type(transition.effects) is not list
        ):
            raise MachineError("profile must return a Transition with an effect list")
        effect_values = [_effect_value(effect) for effect in transition.effects]
        candidate, _ = _copy_json_metrics(
            {"state": transition.state, "effects": effect_values},
            "profile transition",
        )
        candidate_state = candidate["state"]
        candidate_effects = candidate["effects"]
        if type(candidate_effects) is not list:
            raise MachineError("profile transition effects must be a list")
        additions: list[dict[str, JsonValue]] = []
        for effect in candidate_effects:
            if type(effect) is not dict or set(effect) != {"kind", "data"}:
                raise MachineError("profile effect must contain kind and data")
            kind, data = effect["kind"], effect["data"]
            if type(kind) is not str or not kind or type(data) is not dict:
                raise MachineError("profile effect shape is invalid")
            additions.append(
                {
                    "tick": self._tick + 1,
                    "profile": self._profile_id,
                    "kind": kind,
                    "data": data,
                }
            )

        state_metrics = _measure_json(candidate_state)
        pending_after = self._pending_metrics.copy()
        history_after = self._history_metrics.copy()
        if consume_pending:
            pending_after.remove(entry.metrics)
        history_after.add(entry.metrics)
        _check_snapshot_budget(
            self._profile_id,
            state_metrics,
            pending_after,
            history_after,
        )

        # Commit only after the transition and resulting snapshot both validate.
        if consume_pending:
            self._pending.popleft()
        self._tick += 1
        self._state = candidate_state
        self._state_metrics = state_metrics
        self._history.append(entry)
        self._pending_metrics = pending_after
        self._history_metrics = history_after
        self._trace.extend(additions)
