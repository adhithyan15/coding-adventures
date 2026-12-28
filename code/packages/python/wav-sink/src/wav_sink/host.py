"""Host adapter: WAV sinks and sources backed by real files.

Only *programs* (the application boundary) should import this module.  Library
code takes a ``WavByteSink`` or ``WavByteSource`` and never learns that files
exist.

Each object returned here is an attenuated capability for exactly one path::

    wav_file_sink("out/song.wav")     may write that file; cannot read it
    wav_file_source("in/voice.wav")   may read that file; cannot write it

Neither one can name a sibling, list the directory or be re-pointed: the path
is validated and made absolute when the object is built, and every use
validates it again (CWE-22).

Where a path enters::

    path --validate_wav_path--> absolute Path --openat, O_NOFOLLOW--> descriptor
                                                       |
                                                    fstat: regular file?
"""

from __future__ import annotations

import os
import stat
from collections.abc import Callable
from os import PathLike
from pathlib import Path
from typing import BinaryIO, Protocol

from .wav_sink import _safe_repr

OutputPath = str | PathLike[str]
MAX_PATH_LENGTH = 4096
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
# The filesystem operations this adapter performs
# ---------------------------------------------------------------------------
#
# Named in one narrow interface so that a test can inject faults (a link, a
# directory swapped in after validation) without changing ``os`` at runtime.


def _restore_blocking(fd: int) -> None:
    """Undo ``O_NONBLOCK`` once ``fstat`` has shown ``fd`` to be a regular file.

    The flag is there for the open alone: opening a FIFO without it waits for
    the other end, so a FIFO swapped in after the path check would hang the
    program.  Windows has neither FIFOs nor the flag.
    """
    if hasattr(os, "O_NONBLOCK"):
        os.set_blocking(fd, True)


def open_without_symlinks(path: Path, flags: int, mode: int = 0o777) -> int:
    """Open ``path`` without following a symbolic link in *any* component.

    Checking a path and then opening it by name leaves a gap: a parent directory
    can be swapped for a link in between.  Here each directory is opened
    relative to the handle of the one above it (``openat``), with
    ``O_NOFOLLOW``, so there is no name left to re-resolve::

        fd("/") --openat("srv")--> fd --openat("audio")--> fd --openat("a.wav")

    ``O_PATH`` (Linux) needs only search permission on the directories.  Where
    it is missing they are opened for reading, so a search-only directory is
    refused rather than followed.  Where Python has no ``dir_fd`` at all
    (Windows) this is a plain open, and the check-then-open gap remains.
    """
    if os.open not in os.supports_dir_fd:
        return os.open(path, flags, mode)
    anchor, *names, leaf = Path(os.path.abspath(path)).parts
    dir_flags = os.O_DIRECTORY | os.O_NOFOLLOW | getattr(os, "O_PATH", 0)
    directory = os.open(anchor, dir_flags)
    try:
        for name in names:
            child = os.open(name, dir_flags, dir_fd=directory)
            os.close(directory)
            directory = child
        return os.open(leaf, flags | os.O_NOFOLLOW, mode, dir_fd=directory)
    finally:
        os.close(directory)


class WavFileSystem(Protocol):
    """The filesystem operations ``validate_wav_path`` / read / write use."""

    def is_link(self, path: Path) -> bool: ...
    def open(self, path: Path, flags: int, mode: int = 0o777) -> int: ...
    def fstat(self, fd: int) -> os.stat_result: ...
    def fdopen(self, fd: int, mode: str) -> BinaryIO: ...
    def close(self, fd: int) -> None: ...


class HostWavFileSystem:
    """``WavFileSystem`` backed by the real operating system.

    ``isjunction`` is the Windows junction predicate.  It defaults to
    ``os.path.isjunction`` where this Python has it; passing one lets the
    junction rule be exercised on any platform.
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

    def open(self, path: Path, flags: int, mode: int = 0o777) -> int:
        return open_without_symlinks(path, flags, mode)

    def fstat(self, fd: int) -> os.stat_result:
        return os.fstat(fd)

    def fdopen(self, fd: int, mode: str) -> BinaryIO:
        return os.fdopen(fd, mode)

    def close(self, fd: int) -> None:
        os.close(fd)


def _check_no_symlinks(target_path: Path, fs: WavFileSystem) -> None:
    """Verify that neither target nor any ancestor is a symlink or junction."""
    anchored = Path(os.path.abspath(target_path))
    if fs.is_link(anchored):
        raise ValueError(f"Path '{target_path}' is a symlink or junction")

    curr = anchored.parent
    visited: set[Path] = set()
    while curr != curr.parent and curr not in visited:
        visited.add(curr)
        if fs.is_link(curr):
            raise ValueError(f"Path ancestor '{curr}' is a symlink or junction")
        curr = curr.parent


def validate_wav_path(
    path: OutputPath,
    base_dir: Path | str | None = None,
    must_exist: bool = False,
    *,
    fs: WavFileSystem | None = None,
) -> Path:
    """Validate output/input path for WAV files (CWE-22 defense).

    Enforces:
    - Path must be str or PathLike, non-empty, and free of null bytes.
    - Rejects path traversal ('..') in path parts unconditionally.
    - Extension must be .wav or .wave (case-insensitive).
    - If base_dir is supplied:
      - Symlinks on base_dir are checked BEFORE resolving.
      - Path traversal ('..') in base_dir is rejected.
      - The resolved target path must be contained strictly within the base_dir.
    - Neither target nor any ancestor path may be a symlink.
    - If must_exist is True, target must exist and be a regular file.
    - If must_exist is False and target exists, target must be a regular file
      and never a symlink (prevent overwriting symlinks).

    ``fs`` supplies the link check; it defaults to the host filesystem.
    """
    if fs is None:
        fs = HostWavFileSystem()
    if isinstance(path, bool) or not isinstance(path, (str, PathLike)):
        raise TypeError(f"path must be a str or PathLike, got {type(path).__name__}")

    str_path = os.fspath(path)
    if not isinstance(str_path, str):
        raise TypeError(
            f"path must resolve to str, got {type(str_path).__name__}"
        )
    if len(str_path) > MAX_PATH_LENGTH:
        raise ValueError(
            f"Path length {len(str_path)} exceeds MAX_PATH_LENGTH={MAX_PATH_LENGTH}"
        )
    if "\0" in str_path:
        raise ValueError("Path must not contain null bytes")
    if not str_path.strip():
        raise ValueError("Path must not be empty")

    p = Path(str_path)
    if ".." in p.parts:
        raise ValueError(f"Path traversal ('..') detected in path: '{str_path}'")

    non_drive_parts = p.parts[1:] if p.drive else p.parts
    if ":" in p.name or any(":" in part for part in non_drive_parts):
        raise ValueError(
            f"NTFS alternate data stream (':') rejected in path: '{str_path}'"
        )

    stem_upper = p.name.split(".")[0].upper()
    if stem_upper in _WINDOWS_RESERVED_DEVICES:
        raise ValueError(
            f"Windows reserved device name '{p.name}' rejected in path"
        )

    if p.suffix.lower() not in (".wav", ".wave"):
        raise ValueError(f"Path must end in .wav or .wave, got '{p.suffix}'")

    if base_dir is not None:
        if isinstance(base_dir, bool) or not isinstance(base_dir, (str, PathLike)):
            raise TypeError(
                f"base_dir must be a str or PathLike, got {type(base_dir).__name__}"
            )
        str_base = os.fspath(base_dir)
        if not isinstance(str_base, str):
            raise TypeError(
                f"base_dir must resolve to str, got {type(str_base).__name__}"
            )
        if len(str_base) > MAX_PATH_LENGTH:
            raise ValueError(
                f"base_dir length {len(str_base)} exceeds "
                f"MAX_PATH_LENGTH={MAX_PATH_LENGTH}"
            )
        if "\0" in str_base:
            raise ValueError("base_dir must not contain null bytes")
        base_raw = Path(str_base)
        if ".." in base_raw.parts:
            raise ValueError(
                f"Path traversal ('..') detected in base_dir: '{str_base}'"
            )
        if not base_raw.exists():
            raise ValueError(f"base_dir '{base_dir}' does not exist")
        if not base_raw.is_dir():
            raise ValueError(f"base_dir '{base_dir}' is not a directory")
        _check_no_symlinks(base_raw, fs)
        base_path = base_raw.resolve()

        _check_no_symlinks(p, fs)
        resolved_target = p.resolve()
        try:
            resolved_target.relative_to(base_path)
        except ValueError as err:
            raise ValueError(
                f"Path '{path}' escapes base directory '{base_dir}'"
            ) from err
    else:
        _check_no_symlinks(p, fs)

    if must_exist:
        if not p.exists():
            raise FileNotFoundError(f"WAV file '{path}' does not exist")
        if not p.is_file():
            raise ValueError(f"WAV path '{path}' is not a regular file")
    else:
        parent = p.parent
        if parent.exists() and not parent.is_dir():
            raise ValueError(f"Parent '{parent}' is not a directory")
        if p.exists() and not p.is_file():
            raise ValueError(f"Target '{path}' exists and is not a regular file")

    return p


class HostWavFileSink:
    """Write-only authority over one WAV file.  Satisfies ``WavByteSink``."""

    __slots__ = ("_base_dir", "_fs", "_path")

    def __init__(
        self,
        path: OutputPath,
        base_dir: Path | str | None,
        fs: WavFileSystem,
    ) -> None:
        validated = validate_wav_path(path, base_dir=base_dir, fs=fs)
        self._path = Path(os.path.abspath(validated))
        self._base_dir = None if base_dir is None else os.path.abspath(base_dir)
        self._fs = fs

    @property
    def path(self) -> Path:
        """The one file this sink may write."""
        return self._path

    def write_bytes(self, data: bytes) -> None:
        validate_wav_path(self._path, base_dir=self._base_dir, fs=self._fs)
        flags = (
            os.O_WRONLY
            | os.O_CREAT
            | os.O_TRUNC
            | getattr(os, "O_NOFOLLOW", 0)
            | getattr(os, "O_NONBLOCK", 0)
            | getattr(os, "O_BINARY", 0)
        )
        fd = self._fs.open(self._path, flags, 0o644)
        try:
            st = self._fs.fstat(fd)
            if not stat.S_ISREG(st.st_mode):
                raise ValueError(f"WAV target '{self._path}' is not a regular file")
            _restore_blocking(fd)
            with self._fs.fdopen(fd, "wb") as f:
                fd = -1
                f.write(data)
        finally:
            if fd >= 0:
                self._fs.close(fd)


class HostWavFileSource:
    """Read-only authority over one WAV file.  Satisfies ``WavByteSource``."""

    __slots__ = ("_base_dir", "_fs", "_path")

    def __init__(
        self,
        path: OutputPath,
        base_dir: Path | str | None,
        fs: WavFileSystem,
    ) -> None:
        validated = validate_wav_path(
            path, base_dir=base_dir, must_exist=True, fs=fs
        )
        self._path = Path(os.path.abspath(validated))
        self._base_dir = None if base_dir is None else os.path.abspath(base_dir)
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
        validate_wav_path(
            self._path, base_dir=self._base_dir, must_exist=True, fs=self._fs
        )
        flags = (
            os.O_RDONLY
            | getattr(os, "O_NOFOLLOW", 0)
            | getattr(os, "O_NONBLOCK", 0)
            | getattr(os, "O_BINARY", 0)
        )
        fd = self._fs.open(self._path, flags)
        try:
            st = self._fs.fstat(fd)
            if not stat.S_ISREG(st.st_mode):
                raise ValueError(f"WAV path '{self._path}' is not a regular file")
            if st.st_size >= limit:
                raise ValueError(
                    f"WAV file size ({st.st_size} bytes) exceeds "
                    f"the {limit - 1}-byte limit"
                )
            _restore_blocking(fd)
            with self._fs.fdopen(fd, "rb") as f:
                fd = -1
                return f.read(limit)
        finally:
            if fd >= 0:
                self._fs.close(fd)


def wav_file_sink(
    path: OutputPath,
    base_dir: Path | str | None = None,
    *,
    fs: WavFileSystem | None = None,
) -> HostWavFileSink:
    """Grant write access to the single WAV file at ``path``."""
    return HostWavFileSink(path, base_dir, HostWavFileSystem() if fs is None else fs)


def wav_file_source(
    path: OutputPath,
    base_dir: Path | str | None = None,
    *,
    fs: WavFileSystem | None = None,
) -> HostWavFileSource:
    """Grant read access to the single WAV file at ``path``."""
    return HostWavFileSource(path, base_dir, HostWavFileSystem() if fs is None else fs)
