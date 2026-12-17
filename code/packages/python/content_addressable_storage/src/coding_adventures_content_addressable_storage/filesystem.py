"""Explicit Linux/POSIX CAS02 filesystem binding beneath one held root.

The caller selects an existing directory. Address components are canonical
identifiers, and descendant operations use held directory descriptors with
no-follow opens. Concurrent cooperative writers may insert objects; they must
not rename namespaces or replace another writer's pending names. Detected
binding changes refuse rather than publish/delete an unidentified object.

This private-root adapter is not an adversarial-host sandbox. O_NONBLOCK plus
fstat refuses FIFOs without waiting, but is not a metadata-first guarantee
against invoking a malicious special-device open handler. Ancestor selection
and hostile namespace mutation remain outside that first profile.
"""

from __future__ import annotations

import os
import stat
import sys
from collections.abc import Iterator
from contextlib import contextmanager, suppress

from .core import BackendError, CorruptObject, Digest, InvalidDigest, ObjectTooLarge


class LinuxFileBackend:
    """Bind an explicit root and byte bound; own/close its directory descriptor.

    Object layout is root/algorithm/hex. No environment, clock, randomness,
    process ID, compression or consumer-specific encoding participates.
    """

    def __init__(self, root: str | os.PathLike[str], *, max_object_bytes: int) -> None:
        if type(max_object_bytes) is not int or max_object_bytes <= 0:
            raise ValueError("max_object_bytes must be an explicit positive integer")
        needed = ("O_DIRECTORY", "O_NOFOLLOW", "O_NONBLOCK", "O_CLOEXEC")
        if (
            sys.platform != "linux"
            or any(not hasattr(os, flag) for flag in needed)
            or any(
                operation not in os.supports_dir_fd
                for operation in (os.open, os.mkdir, os.stat, os.link, os.unlink)
            )
        ):
            raise BackendError("descriptor-relative filesystem profile is unsupported")
        self._root_fd: int | None = os.open(
            root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC
        )
        self._max_bytes: int = max_object_bytes
        self._counter: int = 0

    def close(self) -> None:
        """Release only the descriptor owned by this binding; repeat safely."""
        if self._root_fd is not None:
            fd, self._root_fd = self._root_fd, None
            os.close(fd)

    def __enter__(self) -> LinuxFileBackend:
        self._root()
        return self

    def __exit__(self, *_args: object) -> None:
        self.close()

    def _root(self) -> int:
        if self._root_fd is None:
            raise BackendError("filesystem backend is closed")
        return self._root_fd

    @staticmethod
    def _address(address: Digest) -> None:
        if type(address) is not Digest:
            raise InvalidDigest("backend address must be a Digest")

    def _verify_namespace(self, address: Digest, directory: int) -> None:
        named = os.stat(address.algorithm, dir_fd=self._root(), follow_symlinks=False)
        held = os.fstat(directory)
        if not stat.S_ISDIR(named.st_mode) or (named.st_dev, named.st_ino) != (
            held.st_dev,
            held.st_ino,
        ):
            raise BackendError("object namespace binding changed")

    @contextmanager
    def _namespace(self, address: Digest, *, create: bool) -> Iterator[int]:
        root = self._root()
        if create:
            with suppress(FileExistsError):
                os.mkdir(address.algorithm, mode=0o700, dir_fd=root)
        try:
            directory = os.open(
                address.algorithm,
                os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC,
                dir_fd=root,
            )
        except FileNotFoundError as error:
            raise KeyError(address) from error
        try:
            self._verify_namespace(address, directory)
            yield directory
            self._verify_namespace(address, directory)
        finally:
            os.close(directory)

    def _read_object(self, address: Digest, directory: int) -> bytes:
        self._verify_namespace(address, directory)
        try:
            fd = os.open(
                address.hex,
                os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC,
                dir_fd=directory,
            )
        except FileNotFoundError as error:
            raise KeyError(address) from error
        try:
            before = os.fstat(fd)
            if not stat.S_ISREG(before.st_mode):
                raise CorruptObject(address)
            if before.st_size > self._max_bytes:
                raise ObjectTooLarge(before.st_size, self._max_bytes)
            parts, total = [], 0
            while True:
                part = os.read(fd, min(128 << 10, self._max_bytes - total + 1))
                if not part:
                    break
                total += len(part)
                if total > self._max_bytes:
                    raise ObjectTooLarge(total, self._max_bytes)
                parts.append(part)
            after = os.fstat(fd)
            stable_before = (
                before.st_dev,
                before.st_ino,
                before.st_mode,
                before.st_size,
                before.st_mtime_ns,
                before.st_ctime_ns,
            )
            stable_after = (
                after.st_dev,
                after.st_ino,
                after.st_mode,
                after.st_size,
                after.st_mtime_ns,
                after.st_ctime_ns,
            )
            if stable_before != stable_after or total != before.st_size:
                raise CorruptObject(address)
            self._verify_namespace(address, directory)
            return b"".join(parts)
        finally:
            os.close(fd)

    @staticmethod
    def _temporary_identity(directory: int, name: str) -> tuple[int, int]:
        entry = os.stat(name, dir_fd=directory, follow_symlinks=False)
        if not stat.S_ISREG(entry.st_mode):
            raise BackendError("temporary object is no longer regular")
        return entry.st_dev, entry.st_ino

    def _remove_owned(
        self, directory: int, name: str, expected: tuple[int, int]
    ) -> None:
        try:
            current = self._temporary_identity(directory, name)
        except FileNotFoundError:
            return
        if current != expected:
            raise BackendError(
                "temporary object binding changed; preserved uncertain entry"
            )
        os.unlink(name, dir_fd=directory)

    def _publish(self, address: Digest, data: bytes, directory: int) -> None:
        for _attempt in range(64):
            name = f".pending-{address.hex}-{self._counter}"
            self._counter += 1
            try:
                fd = os.open(
                    name,
                    os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_CLOEXEC,
                    mode=0o600,
                    dir_fd=directory,
                )
                break
            except FileExistsError:
                continue
        else:
            raise BackendError("temporary object collision bound exceeded")
        owned: tuple[int, int] | None = None
        try:
            entry = os.fstat(fd)
            owned = entry.st_dev, entry.st_ino
            offset = 0
            while offset < len(data):
                written = os.write(fd, data[offset:])
                if written <= 0:
                    raise OSError("object write made no progress")
                offset += written
            os.fchmod(fd, 0o400)
            os.fsync(fd)
            self._verify_namespace(address, directory)
            if self._temporary_identity(directory, name) != owned:
                raise BackendError(
                    "temporary object binding changed before publication"
                )
            # A cooperative writer may win; its actual bytes are verified.
            with suppress(FileExistsError):
                os.link(
                    name,
                    address.hex,
                    src_dir_fd=directory,
                    dst_dir_fd=directory,
                    follow_symlinks=False,
                )
            self._verify_namespace(address, directory)
        finally:
            os.close(fd)
            if owned is not None:
                self._remove_owned(directory, name, owned)

    def read(self, address: Digest) -> bytes:
        """Return bounded regular bytes; the facade checks their hash."""
        self._address(address)
        with self._namespace(address, create=False) as directory:
            return self._read_object(address, directory)

    def put_if_absent(self, address: Digest, data: bytes) -> bytes:
        """Publish once, returning actual bytes for exact-content verification."""
        self._address(address)
        if type(data) is not bytes:
            raise InvalidDigest("backend payload must be immutable bytes")
        if len(data) > self._max_bytes:
            raise ObjectTooLarge(len(data), self._max_bytes)
        with self._namespace(address, create=True) as directory:
            try:
                return self._read_object(address, directory)
            except KeyError:
                self._publish(address, data, directory)
                return self._read_object(address, directory)


# Backwards-compatible alias for the pre-rename import path. New code uses
# LinuxFileBackend; MacFileBackend (macos.py) is the macOS profile.
FileBackend = LinuxFileBackend
