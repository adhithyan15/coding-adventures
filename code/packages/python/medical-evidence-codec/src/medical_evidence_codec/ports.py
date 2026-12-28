"""Consumer-owned typed ports; no implementation or host authority is acquired."""

from typing import Any, Protocol


class Window(Protocol):
    start: int
    end: int
    eligible: bool


class Target(Protocol):
    text: str
    window: Window
    labels: tuple[bool | None, ...]
    facts: tuple[int, ...]
    experts: tuple[str, ...]


class Note(Protocol):
    raw: bytes
    role: str
    id: str
    complete: tuple[str, ...]
    stratum: str
    targets: tuple[Target, ...]

    def record(self) -> dict[str, Any]: ...


class SourceReader(Protocol):
    def __call__(self, ordinal: int) -> Note: ...


class Replay(Protocol):
    def __call__(
        self, note: Note, metadata: dict[str, Any], traces: dict[Any, Any]
    ) -> dict[str, Any]: ...
