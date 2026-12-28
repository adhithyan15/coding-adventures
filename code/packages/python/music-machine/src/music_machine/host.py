"""Host adapter: score files and the real audio device.

Only *programs* (the application boundary) should import this module.  The
library takes a ``ScoreSource`` and a playback sink; this is where the real
ones are made.

``score_file_source(path)`` is an attenuated capability: it can read that one
file and nothing else.  The path is validated and made absolute when the source
is built, and validated again at every read (CWE-22)::

    path --validate_score_path--> absolute Path --openat, O_NOFOLLOW--> fstat
"""

from __future__ import annotations

import os
import stat
from collections.abc import Callable
from importlib import import_module
from pathlib import Path
from typing import Protocol

from pcm_audio import PCMBuffer
from wav_sink.host import open_without_symlinks

from .music_machine import MAX_PATH_LENGTH, _safe_repr

_WINDOWS_RESERVED_DEVICES: frozenset[str] = frozenset(
    {
        "CON",
        "PRN",
        "AUX",
        "NUL",
        *(f"COM{i}" for i in range(1, 10)),
        *(f"LPT{i}" for i in range(1, 10)),
    }
)

# ---------------------------------------------------------------------------
# The filesystem questions this adapter asks
# ---------------------------------------------------------------------------
#
# Named in one narrow interface so that a test can inject faults (a link, a
# directory swapped in after validation) without changing ``os`` at runtime.


class ScoreFileSystem(Protocol):
    """The filesystem questions ``parse_score_file`` and friends ask."""

    def is_link(self, path: Path) -> bool: ...
    def open_read(self, path: Path) -> int: ...
    def fstat(self, fd: int) -> os.stat_result: ...


class HostScoreFileSystem:
    """``ScoreFileSystem`` backed by the real operating system.

    ``isjunction`` is the Windows junction predicate.  It defaults to
    ``os.path.isjunction`` where this Python has it.
    """

    def __init__(self, isjunction: Callable[[Path], bool] | None = None) -> None:
        self._isjunction = (
            isjunction
            if isjunction is not None
            else getattr(os.path, "isjunction", None)
        )

    def is_link(self, path: Path) -> bool:
        if path.is_symlink():
            return True
        return bool(self._isjunction is not None and self._isjunction(path))

    def open_read(self, path: Path) -> int:
        """Open ``path`` read-only, following no symbolic link (CWE-367)."""
        # O_NONBLOCK: a FIFO swapped in after the check must not hang the open.
        flags = (
            os.O_RDONLY
            | getattr(os, "O_NOFOLLOW", 0)
            | getattr(os, "O_NONBLOCK", 0)
            | getattr(os, "O_BINARY", 0)
        )
        return open_without_symlinks(path, flags)

    def fstat(self, fd: int) -> os.stat_result:
        return os.fstat(fd)


def validate_score_path(
    path: str | os.PathLike[str], fs: ScoreFileSystem | None = None
) -> Path:
    """Validate path against traversal, ADS, devices, and symlinks (CWE-22)."""
    if isinstance(path, bool) or not isinstance(path, (str, os.PathLike)):
        raise ValueError(f"file path must be str or PathLike, got {_safe_repr(path)}")
    raw = os.fspath(path)
    if not isinstance(raw, str):
        raise ValueError(f"file path must resolve to str, got {_safe_repr(raw)}")
    if len(raw) > MAX_PATH_LENGTH:
        raise ValueError(
            f"file path length {len(raw)} exceeds MAX_PATH_LENGTH={MAX_PATH_LENGTH}"
        )
    if "\0" in raw:
        raise ValueError(f"file path contains null byte: {_safe_repr(raw)}")
    if not raw.strip():
        raise ValueError("file path must not be empty")

    p = Path(raw)
    if ".." in p.parts:
        raise ValueError(
            f"path traversal ('..') detected in file path: {_safe_repr(raw)}"
        )
    non_drive_parts = p.parts[1:] if p.drive else p.parts
    if ":" in p.name or any(":" in part for part in non_drive_parts):
        raise ValueError(
            f"NTFS alternate data stream (':') rejected in file path: {_safe_repr(raw)}"
        )
    stem_upper = p.name.split(".")[0].upper()
    if stem_upper in _WINDOWS_RESERVED_DEVICES:
        raise ValueError(
            f"Windows reserved device name {_safe_repr(p.name)} rejected"
        )

    if fs is None:
        fs = HostScoreFileSystem()
    anchored = Path(os.path.abspath(p))
    if fs.is_link(anchored):
        raise ValueError(f"symlinks are not permitted: {_safe_repr(raw)}")
    curr = anchored.parent
    visited: set[Path] = set()
    while curr != curr.parent and curr not in visited:
        visited.add(curr)
        if fs.is_link(curr):
            raise ValueError(
                f"symlinks or junctions are not permitted in ancestor: "
                f"{_safe_repr(raw)}"
            )
        curr = curr.parent

    if not anchored.is_file():
        raise FileNotFoundError(f"score file not found: {_safe_repr(raw)}")
    return anchored


class HostScoreFileSource:
    """Read-only authority over one score file.  Satisfies ``ScoreSource``."""

    __slots__ = ("_fs", "_path")

    def __init__(
        self, path: str | os.PathLike[str], fs: ScoreFileSystem
    ) -> None:
        self._path = validate_score_path(path, fs)
        self._fs = fs

    @property
    def path(self) -> Path:
        """The one file this source may read."""
        return self._path

    def read_bytes(self, limit: int) -> bytes:
        """Read at most ``limit`` bytes.

        A file that ``fstat`` already shows to be ``limit`` bytes or more is
        refused before anything is allocated (CWE-400).
        """
        if type(limit) is not int or limit <= 0:
            raise ValueError(f"limit must be a positive int, got {_safe_repr(limit)}")
        validate_score_path(self._path, self._fs)
        # ``fstat`` comes before ``fdopen``: the latter raises on a directory
        # without closing the descriptor it was given.
        fd = self._fs.open_read(self._path)
        try:
            st = self._fs.fstat(fd)
            if not stat.S_ISREG(st.st_mode):
                raise ValueError("score path is not a regular file")
            if st.st_size >= limit:
                raise ValueError(
                    f"score file size {st.st_size} exceeds limit of {limit - 1} bytes"
                )
            if hasattr(os, "O_NONBLOCK"):
                os.set_blocking(fd, True)
            chunks: list[bytes] = []
            total = 0
            with os.fdopen(fd, "rb") as fh:
                fd = -1
                while total < limit:
                    chunk = fh.read(min(65_536, limit - total))
                    if not chunk:
                        break
                    chunks.append(chunk)
                    total += len(chunk)
        finally:
            if fd >= 0:
                os.close(fd)
        return b"".join(chunks)


def score_file_source(
    path: str | os.PathLike[str], *, fs: ScoreFileSystem | None = None
) -> HostScoreFileSource:
    """Grant read access to the single score file at ``path``."""
    return HostScoreFileSource(path, HostScoreFileSystem() if fs is None else fs)


def host_play_pcm_buffer(
    buffer: PCMBuffer, load_module: Callable[[str], object] = import_module
) -> object:
    """Play ``buffer`` on the real audio device.

    ``audio_device_sink`` is imported only at the moment playback is requested.
    Pass this as ``play_pcm_buffer=`` from a program.
    """
    sink = load_module("audio_device_sink")
    play_pcm_buffer = getattr(sink, "play_pcm_buffer", None)
    if not callable(play_pcm_buffer):
        raise TypeError("audio_device_sink.play_pcm_buffer must be callable")
    return play_pcm_buffer(buffer)
