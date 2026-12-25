"""
An in-memory disk that fails on demand, for the durability tests.

It implements :class:`storage_sqlite.vfs.FileSystem`, so it is *injected* into
the pager; nothing is patched.

Every operation that changes the disk (create, write, truncate, sync, remove,
directory sync) gets a number, starting at 0.  A test first does a fault-free
dry run to count them, then repeats the run once per number with a fault there.

============  =============================================================
kind          what happens at operation ``at``
============  =============================================================
``enospc``    that one operation fails; a write leaves half its bytes behind
``eio``       that one operation fails with an I/O error, changing nothing
``short``     a write accepts only half its bytes (not an error)
``dead``      that operation and every later one fail until ``heal()``
``crash``     the machine stops: a write is half applied, then nothing works
============  =============================================================

Two views of each file are kept: what a running process sees, and what has
been made durable by ``sync`` / ``sync_dir``.  After a crash,
:meth:`FaultyDisk.restart` yields either a *process* crash (all completed
writes survive) or a seeded *power* cut (each unsynced change independently
survives or is lost, in any combination).
"""

from __future__ import annotations

import errno
import random

_CREATE, _REMOVE = "create", "remove"


class Crash(BaseException):
    """The simulated machine stopped.  Deliberately not an ``Exception``."""


class _Node:
    """One file's bytes: the live view, the synced view, and what is between."""

    def __init__(self, data: bytes = b"") -> None:
        self.live = bytearray(data)
        self.durable = bytes(data)
        self.pending: list[tuple[str, int, bytes]] = []

    def sync(self) -> None:
        self.durable = bytes(self.live)
        self.pending = []


def _apply(buf: bytearray, op: str, offset: int, data: bytes) -> None:
    if op == "truncate":
        del buf[offset:]
        buf.extend(b"\x00" * (offset - len(buf)))
    else:
        if len(buf) < offset:
            buf.extend(b"\x00" * (offset - len(buf)))
        buf[offset : offset + len(data)] = data


class FaultyDisk:
    """A :class:`~storage_sqlite.vfs.FileSystem` with one scripted fault."""

    def __init__(
        self,
        files: dict[str, bytes] | None = None,
        *,
        fault: str | None = None,
        at: int = -1,
    ) -> None:
        self.nodes = {path: _Node(data) for path, data in (files or {}).items()}
        self.names: list[tuple[str, str, _Node]] = []  # unsynced create/remove
        self.fault = fault
        self.at = at
        self.ops = 0
        self.trace: list[tuple[str, str]] = []
        self.crashed = False
        self.dead = False
        self.triggered = False
        self.random_counter = 0  # deterministic stand-in for randomness
        # Reads are numbered apart from changes: one can be made to fail, and
        # their sizes are kept so a test can bound what recovery pulls in.
        self.reads: list[tuple[str, int]] = []
        self.fail_read_at = -1

    # -- fault machinery ------------------------------------------------

    def arm(self, fault: str, at: int = 0) -> None:
        """Script a fault *at* operations from now."""
        self.fault, self.at = fault, self.ops + at

    def arm_read(self, at: int = 0) -> None:
        """Fail, with EIO, the read *at* reads from now."""
        self.fail_read_at, self.triggered = len(self.reads) + at, False

    def heal(self) -> None:
        """The disk comes back (space freed, cable reseated)."""
        self.fault, self.dead, self.fail_read_at = None, False, -1

    def _step(self, op: str, path: str) -> str | None:
        """Count one operation and return the fault that applies to it."""
        if self.crashed:
            raise Crash("machine is down")
        number = self.ops
        self.ops += 1
        self.trace.append((op, path))
        if self.dead:
            raise OSError(errno.EIO, "disk is gone")
        if self.fault is None or number != self.at:
            return None
        self.triggered = True
        if self.fault == "dead":
            self.dead = True
            raise OSError(errno.EIO, "disk is gone")
        if self.fault == "eio":
            raise OSError(errno.EIO, "I/O error")
        return self.fault

    def _fail(self, fault: str | None) -> None:
        if fault == "enospc":
            raise OSError(errno.ENOSPC, "No space left on device")
        if fault == "crash":
            self.crashed = True
            raise Crash("power cut")

    # -- FileSystem -----------------------------------------------------

    def exists(self, path: str) -> bool:
        if self.crashed:
            raise Crash("machine is down")
        return path in self.nodes

    def open(
        self,
        path: str,
        *,
        create: bool = False,
        exclusive: bool = False,
        journal_of: str | None = None,
    ) -> _Handle:
        if self.crashed:
            raise Crash("machine is down")
        if exclusive and path in self.nodes:
            raise FileExistsError(path)
        if path not in self.nodes:
            if not create:
                raise FileNotFoundError(path)
            self._fail(self._step("create", path))
            node = self.nodes[path] = _Node()
            self.names.append((_CREATE, path, node))
        return _Handle(self, path, self.nodes[path])

    def remove(self, path: str) -> None:
        if path not in self.nodes:
            raise FileNotFoundError(path)
        self._fail(self._step("remove", path))
        self.names.append((_REMOVE, path, self.nodes.pop(path)))

    def sync_dir(self, path: str) -> None:
        self._fail(self._step("sync_dir", path))
        self.names = []

    def random_bytes(self, length: int) -> bytes:
        self.random_counter += 1
        return self.random_counter.to_bytes(length, "big")

    # -- inspection -----------------------------------------------------

    def snapshot(self, path: str) -> bytes:
        return bytes(self.nodes[path].live)

    def restart(self, *, power_cut_seed: int | None = None) -> FaultyDisk:
        """The disk as the next process finds it."""
        if power_cut_seed is None:
            return FaultyDisk({p: bytes(n.live) for p, n in self.nodes.items()})
        rng = random.Random(power_cut_seed)
        present = dict(self.nodes)
        for op, path, node in reversed(self.names):
            if rng.random() < 0.5:  # this namespace change was lost
                if op == _CREATE:
                    present.pop(path, None)
                else:
                    present[path] = node
        files = {}
        for path, node in present.items():
            buf = bytearray(node.durable)
            for op, offset, data in node.pending:
                if rng.random() < 0.5:  # this write reached the platter
                    _apply(buf, op, offset, data)
            files[path] = bytes(buf)
        return FaultyDisk(files)


class _Handle:
    """A :class:`~storage_sqlite.vfs.DBFile` over one :class:`_Node`."""

    def __init__(self, disk: FaultyDisk, path: str, node: _Node) -> None:
        self._disk, self._path, self._node = disk, path, node

    def _change(self, op: str, offset: int, data: bytes) -> None:
        _apply(self._node.live, op, offset, data)
        self._node.pending.append((op, offset, data))

    def read_at(self, offset: int, length: int) -> bytes:
        if self._disk.crashed:
            raise Crash("machine is down")
        number = len(self._disk.reads)
        self._disk.reads.append((self._path, length))
        if number == self._disk.fail_read_at:
            self._disk.triggered = True
            raise OSError(errno.EIO, "read error")
        return bytes(self._node.live[offset : offset + length])

    def write_at(self, offset: int, data: bytes) -> int:
        fault = self._disk._step("write", self._path)
        if fault in ("short", "enospc", "crash"):
            data = data[: max(1, len(data) // 2)]
        self._change("write", offset, bytes(data))
        self._disk._fail(fault)
        return len(data)

    def truncate(self, size: int) -> None:
        self._disk._fail(self._disk._step("truncate", self._path))
        self._change("truncate", size, b"")

    def sync(self) -> None:
        self._disk._fail(self._disk._step("sync", self._path))
        self._node.sync()

    def size(self) -> int:
        return len(self._node.live)

    def close(self) -> None:
        pass
