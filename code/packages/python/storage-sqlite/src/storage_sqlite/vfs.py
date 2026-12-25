"""
The file-system port: everything the pager needs from the host, and no more.

Why this exists
---------------

A database engine's hardest promises are about what happens when the disk
misbehaves: it fills up half way through a commit, a write is cut short, the
power goes, a bit flips.  A test cannot provoke any of those with a real
disk.  So the pager never calls ``open`` or ``os.fsync`` itself.  It talks to
this small interface, the caller chooses the implementation, and the tests
hand in a fake that fails exactly where they want it to::

    Pager.open("app.db")                    # the real disk (default)
    Pager.open("app.db", fs=FaultyDisk())   # a test double

Contract
--------

- ``write_at`` may write **fewer** bytes than asked and returns the count; the
  caller loops.  A failure raises :class:`OSError`.
- ``read_at`` may return fewer bytes than asked; ``b""`` means end of file.
- Nothing is durable until :meth:`DBFile.sync` (contents) or
  :meth:`FileSystem.sync_dir` (a file's creation or removal) returns.
"""

from __future__ import annotations

import errno
import os
import stat
from typing import Protocol


class DBFile(Protocol):
    """One open file, addressed by absolute offset."""

    def read_at(self, offset: int, length: int) -> bytes:
        """Return up to *length* bytes starting at *offset*."""
        ...

    def write_at(self, offset: int, data: bytes) -> int:
        """Write *data* at *offset* and return how many bytes were written."""
        ...

    def truncate(self, size: int) -> None:
        """Make the file exactly *size* bytes long."""
        ...

    def sync(self) -> None:
        """Make the contents durable (``fsync``)."""
        ...

    def size(self) -> int:
        """Current length in bytes."""
        ...

    def close(self) -> None:
        """Release the file."""
        ...


class FileSystem(Protocol):
    """The handful of namespace operations the pager performs."""

    def exists(self, path: str) -> bool:
        """Whether *path* names a file.

        ``False`` means certainly absent.  If the answer cannot be had (I/O
        error, permission denied) this raises :class:`OSError`: a caller that
        took "cannot tell" for "no" would skip recovery.
        """
        ...

    def open(
        self,
        path: str,
        *,
        create: bool = False,
        exclusive: bool = False,
        journal_of: str | None = None,
    ) -> DBFile:
        """Open *path* for reading and writing.

        With ``create=True`` the file is created if missing; its existing
        contents are kept either way.  ``exclusive=True`` (with ``create``)
        raises :class:`FileExistsError` instead of opening an existing file.

        ``journal_of`` says *path* is the journal of that database: it must be
        a plain file, never reached through a symbolic link, and it takes the
        database's permission bits, since it holds copies of its pages.
        """
        ...

    def remove(self, path: str) -> None:
        """Delete *path*."""
        ...

    def sync_dir(self, path: str) -> None:
        """Make the directory entry for *path* (created or removed) durable."""
        ...

    def random_bytes(self, length: int) -> bytes:
        """Unpredictable bytes, used to tell one journal from another."""
        ...


class OsFile:
    """:class:`DBFile` over an unbuffered host file.

    Unbuffered matters: with a userspace buffer, a write that failed with
    "disk full" could leave bytes queued that are flushed *later*, on top of
    whatever recovery had just restored.
    """

    def __init__(self, fd: int) -> None:
        self._f = open(fd, "r+b", buffering=0)  # noqa: SIM115 — owned by the pager

    def read_at(self, offset: int, length: int) -> bytes:
        self._f.seek(offset)
        return self._f.read(length)

    def write_at(self, offset: int, data: bytes) -> int:
        self._f.seek(offset)
        return self._f.write(data)

    def truncate(self, size: int) -> None:
        self._f.truncate(size)

    def sync(self) -> None:
        os.fsync(self._f.fileno())

    def size(self) -> int:
        return os.fstat(self._f.fileno()).st_size

    def close(self) -> None:
        self._f.close()


class OsFileSystem:
    """The production :class:`FileSystem`: the host's own disk."""

    def random_bytes(self, length: int) -> bytes:
        return os.urandom(length)

    def exists(self, path: str) -> bool:
        # Not ``os.path.exists``: that answers False to *every* error.
        # ``lstat``, so that a dangling link still counts as something there.
        try:
            os.lstat(path)
        except (FileNotFoundError, NotADirectoryError):
            return False
        return True

    def open(
        self,
        path: str,
        *,
        create: bool = False,
        exclusive: bool = False,
        journal_of: str | None = None,
    ) -> OsFile:
        # Never O_TRUNC: do not destroy what is already there.
        flags = os.O_RDWR | getattr(os, "O_BINARY", 0)
        if create:
            flags |= os.O_CREAT
        if exclusive:
            flags |= os.O_EXCL
        mode = 0o666
        if journal_of is not None:
            flags |= getattr(os, "O_NOFOLLOW", 0)  # absent on Windows
            mode = stat.S_IMODE(os.stat(journal_of).st_mode) & 0o777
        fd = os.open(path, flags, mode)
        try:
            if journal_of is not None:
                info = os.fstat(fd)
                if not stat.S_ISREG(info.st_mode):
                    raise OSError(errno.EINVAL, "journal is not a plain file", path)
                # The umask (or a leftover file) may have given other bits.
                wrong_mode = stat.S_IMODE(info.st_mode) != mode
                if create and wrong_mode and hasattr(os, "fchmod"):
                    os.fchmod(fd, mode)
            return OsFile(fd)
        except BaseException:
            os.close(fd)
            raise

    def remove(self, path: str) -> None:
        os.remove(path)

    def sync_dir(self, path: str) -> None:
        # Windows cannot open a directory for fsync; NTFS journals the
        # namespace itself.
        if os.name == "nt":
            return
        try:
            fd = os.open(os.path.dirname(os.path.abspath(path)), os.O_RDONLY)
        except PermissionError:
            return  # a write-only directory cannot be opened to sync it
        try:
            os.fsync(fd)
        except OSError as e:
            # Some file systems do not offer directory fsync at all; SQLite
            # ignores that too.  A real I/O error still propagates.
            if e.errno not in (errno.EINVAL, errno.ENOTSUP):
                raise
        finally:
            os.close(fd)


def read_exact(f: DBFile, offset: int, length: int) -> bytes:
    """Read *length* bytes, looping over short reads; shorter only at EOF."""
    parts: list[bytes] = []
    while length > 0:
        chunk = f.read_at(offset, length)
        if not chunk:
            break
        parts.append(chunk)
        offset += len(chunk)
        length -= len(chunk)
    return b"".join(parts)


def write_all(f: DBFile, offset: int, data: bytes) -> None:
    """Write every byte of *data*, looping over short writes."""
    view = memoryview(data)
    while view:
        written = f.write_at(offset, bytes(view))
        if written <= 0:
            raise OSError("write made no progress")
        offset += written
        view = view[written:]
