from typing import Any, Callable

from .ports import Note as Note
from .ports import Replay as Replay
from .ports import SourceReader as SourceReader

ATTRIBUTES: tuple[str, ...]
REASONS: tuple[str, ...]
MAX_WIRE: int
MAX_PACKED: int

def wire(value: Any) -> bytes: ...
def note_identity(note: Note) -> str: ...

class Codec:
    def __init__(
        self,
        *,
        binding: str,
        experts: tuple[str, str],
        vocabularies: dict[str, dict[str, list[str] | tuple[str, ...]]],
        note_pins: tuple[tuple[str, str], ...],
        index_note: Callable[[Note], int],
        read_note: SourceReader,
        rebuild: Replay,
    ) -> None: ...
    def encode(self, raw: bytes, note: Note) -> bytes: ...
    def decode(self, packed: bytes) -> bytes: ...
