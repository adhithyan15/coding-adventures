"""macOS CAS02 filesystem binding for hosts without the Linux profile.

This is the Mac-specific backend: same object layout as LinuxFileBackend
(root/algorithm/hex) and the same narrow backend protocol, implemented
over portable POSIX operations so Linux and Windows CI verify the same
logic. Linux consumers keep using the descriptor-held LinuxFileBackend.
Explicit guarantee deltas versus the descriptor-held Linux profile:

1. No held directory descriptors. Root identity is re-checked by
   (st_dev, st_ino) on every operation instead of open file descriptors,
   so a namespace swap racing an operation is not closed. The Linux
   profile closes that race.
2. Symlinks are refused by O_NOFOLLOW at open time where the platform
   offers it, plus an fstat regular-file check on the opened descriptor
   (which also refuses FIFOs and other special files without blocking),
   rather than by no-follow descriptor-relative opens throughout. The
   facade re-hash backstops reads on platforms without O_NOFOLLOW.
3. Atomicity is preserved: objects are staged to O_EXCL temporary files,
   identity-checked against the open descriptor before publication, and
   published by hard link, which fails when the object already exists.
   Readers never observe partial objects, and no addressed object is
   ever replaced. Winners re-read the linked bytes (Linux parity).

Blobs written here are byte-identical and interchangeable with the Linux
backend's. This module is additive: it changes no existing backend.
"""

from __future__ import annotations

import os
import stat
from contextlib import suppress

from .core import BackendError, Digest, InvalidDigest, ObjectTooLarge

_STAGE_ATTEMPTS = 100


class MacFileBackend:
    """Bind an explicit root and byte bound without held descriptors."""

    def __init__(self, root: str | os.PathLike[str], *, max_object_bytes: int) -> None:
        if type(max_object_bytes) is not int or max_object_bytes <= 0:
            raise ValueError("max_object_bytes must be an explicit positive integer")
        path = os.fspath(root)
        if not isinstance(path, str):
            raise ValueError("backend root must be a text path")
        try:
            identity = os.stat(path, follow_symlinks=False)
        except OSError as error:
            raise BackendError("backend root is unavailable", error) from error
        if not stat.S_ISDIR(identity.st_mode):
            raise BackendError("backend root must be an existing directory")
        self._root = path
        self._identity = (identity.st_dev, identity.st_ino)
        self._max_bytes = max_object_bytes
        self._counter = 0
        self._closed = False

    def close(self) -> None:
        """Release the binding; repeat safely."""
        self._closed = True

    def __enter__(self) -> MacFileBackend:
        self._live_root()
        return self

    def __exit__(self, *_args: object) -> None:
        self.close()

    @staticmethod
    def _address(address: Digest) -> None:
        if type(address) is not Digest:
            raise InvalidDigest("backend address must be a Digest")

    def _live_root(self) -> str:
        if self._closed:
            raise BackendError("portable filesystem backend is closed")
        try:
            current = os.stat(self._root, follow_symlinks=False)
        except OSError as error:
            raise BackendError("backend root is unavailable", error) from error
        if (
            not stat.S_ISDIR(current.st_mode)
            or (
                current.st_dev,
                current.st_ino,
            )
            != self._identity
        ):
            raise BackendError("backend root identity changed")
        return self._root

    def _namespace_path(self, address: Digest) -> str:
        return os.path.join(self._live_root(), address.algorithm)

    def _ensure_namespace(self, address: Digest) -> str:
        path = self._namespace_path(address)
        try:
            os.mkdir(path, 0o700)
        except FileExistsError:
            pass
        except OSError as error:
            raise BackendError("namespace creation failed", error) from error
        try:
            entry = os.lstat(path)
        except OSError as error:
            raise BackendError("namespace is unavailable", error) from error
        if not stat.S_ISDIR(entry.st_mode):
            raise BackendError("namespace is not a directory")
        return path

    @staticmethod
    def _linked_identity(path: str) -> tuple[int, int] | None:
        """Identity of a regular path, else None (never raises)."""
        try:
            entry = os.lstat(path)
        except OSError:
            return None
        if not stat.S_ISREG(entry.st_mode):
            return None
        return (entry.st_dev, entry.st_ino)

    def _read_file(self, final: str, address: Digest) -> bytes:
        # O_NONBLOCK so a planted FIFO never blocks the opener; the fstat
        # below refuses it as non-regular. A no-op for regular files.
        flags = (
            os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
        )
        try:
            descriptor = os.open(final, flags)
        except FileNotFoundError as error:
            raise KeyError(address) from error
        except NotADirectoryError as error:
            raise KeyError(address) from error
        except OSError as error:
            raise BackendError("object open failed", error) from error
        try:
            entry = os.fstat(descriptor)
            if not stat.S_ISREG(entry.st_mode):
                raise BackendError("object is not a regular file")
            if entry.st_size > self._max_bytes:
                raise ObjectTooLarge(entry.st_size, self._max_bytes)
            chunks: list[bytes] = []
            remaining = self._max_bytes + 1
            while True:
                chunk = os.read(descriptor, min(65536, remaining))
                if not chunk:
                    break
                chunks.append(chunk)
                remaining -= len(chunk)
                if remaining <= 0:
                    raise ObjectTooLarge(self._max_bytes + 1, self._max_bytes)
            return b"".join(chunks)
        finally:
            os.close(descriptor)

    def read(self, address: Digest) -> bytes:
        """KeyError is the protocol's missing-object result."""
        self._address(address)
        final = os.path.join(self._namespace_path(address), address.hex)
        return self._read_file(final, address)

    def put_if_absent(self, address: Digest, data: bytes) -> bytes:
        """Return actual new/existing bytes without replacing the object."""
        self._address(address)
        if type(data) is not bytes:
            raise InvalidDigest("backend payload must be immutable bytes")
        if len(data) > self._max_bytes:
            raise ObjectTooLarge(len(data), self._max_bytes)
        namespace = self._ensure_namespace(address)
        final = os.path.join(namespace, address.hex)
        try:
            return self._read_file(final, address)
        except KeyError:
            pass
        for _ in range(_STAGE_ATTEMPTS):
            self._counter += 1
            staged = os.path.join(namespace, f".pending-{self._counter}")
            try:
                descriptor = os.open(
                    staged, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600
                )
            except FileExistsError:
                continue
            except OSError as error:
                raise BackendError("object staging failed", error) from error
            staged_owned: tuple[int, int] | None = None
            try:
                entry = os.fstat(descriptor)
                staged_owned = (entry.st_dev, entry.st_ino)
                try:
                    view = memoryview(data)
                    while view:
                        written = os.write(descriptor, view)
                        if written <= 0:
                            raise OSError("object write made no progress")
                        view = view[written:]
                except OSError as error:
                    raise BackendError("object staging failed", error) from error
                if self._linked_identity(staged) != staged_owned:
                    # Preserve the uncertain entry: never link or unlink a
                    # path that no longer names our bytes (Linux parity).
                    staged_owned = None
                    raise BackendError(
                        "temporary object binding changed before publication"
                    )
                try:
                    os.link(staged, final)
                except FileExistsError:
                    break
                except OSError as error:
                    raise BackendError("object publication failed", error) from error
                break
            finally:
                os.close(descriptor)
                if (
                    staged_owned is not None
                    and self._linked_identity(staged) == staged_owned
                ):
                    with suppress(OSError):
                        os.unlink(staged)
        try:
            return self._read_file(final, address)
        except KeyError as error:
            raise BackendError("object publication failed", error) from error

    closed = property(lambda self: self._closed)
