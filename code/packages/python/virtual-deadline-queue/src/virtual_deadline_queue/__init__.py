"""A pure, deterministic queue of deadlines on explicit virtual time."""

from .queue import (
    MAX_HISTORY_OPERATIONS,
    MAX_JSON_DEPTH,
    MAX_JSON_NODES,
    MAX_SAFE_INTEGER,
    QueueError,
    TimerQueue,
)

__all__ = [
    "MAX_HISTORY_OPERATIONS",
    "MAX_JSON_DEPTH",
    "MAX_JSON_NODES",
    "MAX_SAFE_INTEGER",
    "QueueError",
    "TimerQueue",
]
