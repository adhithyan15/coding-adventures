"""A bounded, profile-neutral process identity table."""

from .process_table import (
    MAX_CAPACITY,
    MAX_JSON_DEPTH,
    MAX_JSON_NODES,
    MAX_PID,
    MAX_STRING_UNITS,
    ProcessTable,
    ProcessTableError,
)

__all__ = [
    "MAX_CAPACITY",
    "MAX_JSON_DEPTH",
    "MAX_JSON_NODES",
    "MAX_PID",
    "MAX_STRING_UNITS",
    "ProcessTable",
    "ProcessTableError",
]
