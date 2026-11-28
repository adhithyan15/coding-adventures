"""Pure bounded HOS03 deterministic event machine and synthetic profiles."""

from .core import (
    MAX_JSON_DEPTH,
    MAX_JSON_NODES,
    MAX_QUEUE_ITEMS,
    MAX_RUN_BUDGET,
    MAX_SAFE_TICK,
    MAX_STRING_UNITS,
    MAX_TOTAL_TEXT_UNITS,
    Effect,
    JsonValue,
    Machine,
    MachineError,
    Profile,
    Stimulus,
    Transition,
)
from .profiles import BatchMonitorProfile, ProtectedMessageSchedulerProfile

__all__ = [
    "BatchMonitorProfile",
    "Effect",
    "Machine",
    "MachineError",
    "JsonValue",
    "MAX_JSON_DEPTH",
    "MAX_JSON_NODES",
    "MAX_QUEUE_ITEMS",
    "MAX_RUN_BUDGET",
    "MAX_SAFE_TICK",
    "MAX_STRING_UNITS",
    "MAX_TOTAL_TEXT_UNITS",
    "Profile",
    "ProtectedMessageSchedulerProfile",
    "Stimulus",
    "Transition",
]
