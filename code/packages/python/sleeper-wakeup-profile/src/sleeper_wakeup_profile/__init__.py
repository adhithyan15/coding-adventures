"""A pure composition of process-table and virtual-time timer reducers."""

from .profile import (
    MAX_HISTORY,
    MAX_JSON_DEPTH,
    MAX_JSON_NODES,
    MAX_SAFE_INTEGER,
    MAX_STRING_UNITS,
    PROFILE_ID,
    SleeperWakeupError,
    SleeperWakeupProfile,
)

__all__ = [
    "MAX_HISTORY",
    "MAX_JSON_DEPTH",
    "MAX_JSON_NODES",
    "MAX_SAFE_INTEGER",
    "MAX_STRING_UNITS",
    "PROFILE_ID",
    "SleeperWakeupError",
    "SleeperWakeupProfile",
]
