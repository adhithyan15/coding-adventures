"""Read the pilot's selected source from bounded, authenticated Git objects.

The expected commit and object database are trusted application inputs. This
does not authorize a candidate's self-selected revision. The pure traversal
checks every Git object link; the POSIX adapter only speaks cat-file's data
protocol with a trusted Git executable. Neither executes a checkout, package
configuration or candidate source. Contract: VER35f-source-object-admission.md.
"""

from __future__ import annotations

import hashlib
import os
import re
import select
import subprocess
import time

from ver35_export import CORE_ALLOC_SELECTED, PACKAGE_PATH, SELECTED

MAX_COMMIT = 64 * 1024
MAX_TREE = 1024 * 1024
MAX_BLOB = 8 * 1024 * 1024
MAX_TOTAL = 64 * 1024 * 1024
MAX_OBJECTS = 64
MAX_ENTRIES = 20_000
SESSION_SECONDS = 30
OID = re.compile(r"[0-9a-f]{40}\Z")


class SourceError(Exception):
    """Fixed, non-payload refusal messages at the source boundary."""


def _oid(value):
    if type(value) is not str or not OID.fullmatch(value):
        raise SourceError("invalid expected Git object identity")


def _identity(kind, payload):
    # Compatibility with the admitted SHA-1 Git object format, not a new
    # signing scheme. The expected root must come from trusted release context.
    header = f"{kind} {len(payload)}\0".encode("ascii")
    return hashlib.sha1(header + payload, usedforsecurity=False).hexdigest()


def _tree(payload):
    """Parse the entire bounded binary tree once, with no path normalization."""
    entries = {}
    offset = 0
    previous = None
    while offset < len(payload):
        space = payload.find(b" ", offset)
        nul = payload.find(b"\0", space + 1) if space >= 0 else -1
        if space < 0 or nul < 0 or nul + 21 > len(payload):
            raise SourceError("malformed Git tree framing")
        mode, name = payload[offset:space], payload[space + 1:nul]
        if (mode not in (b"40000", b"100644", b"100755", b"120000", b"160000")
                or not name or name in (b".", b"..") or b"/" in name or name in entries):
            raise SourceError("unsupported or ambiguous Git tree entry")
        if len(entries) >= MAX_ENTRIES:
            raise SourceError("Git tree entry limit exceeded")
        # Git compares a directory as though its name ends with '/': hence
        # evidence.bindings precedes evidence/. Reject noncanonical ordering
        # instead of interpreting a hand-shaped tree differently from Git.
        order = name + (b"/" if mode == b"40000" else b"")
        if previous is not None and previous >= order:
            raise SourceError("noncanonical Git tree entry order")
        previous = order
        entries[name] = (mode, payload[nul + 1:nul + 21].hex())
        offset = nul + 21
    return entries


def admit_codec_source(revision, read_object):
    """Return exact selected bytes via a narrow bounded object collaborator.

    The collaborator returns (kind, bytes) for (oid, maximum byte count). It
    must bound transport allocation first; this traversal checks again and
    recomputes identity before trusting any links returned by the collaborator.
    """
    return _admit_source(revision, read_object, SELECTED)


def admit_core_alloc_source(revision, read_object):
    """VER35ap fixed generated-module closure; no candidate-selected paths."""
    return _admit_source(revision, read_object, CORE_ALLOC_SELECTED)


def _admit_source(revision, read_object, selected):
    _oid(revision)
    objects, trees = {}, {}
    total = 0

    def get(oid, kind, limit):
        nonlocal total
        if oid not in objects:
            if len(objects) >= MAX_OBJECTS:
                raise SourceError("source object count exceeds limit")
            item = read_object(oid, min(limit, MAX_TOTAL - total))
            if type(item) is not tuple or len(item) != 2:
                raise SourceError("invalid source object response")
            actual_kind, payload = item
            if (type(actual_kind) is not str or actual_kind not in ("commit", "tree", "blob")
                    or type(payload) is not bytes or len(payload) > limit
                    or len(payload) > MAX_TOTAL - total):
                raise SourceError("invalid or oversized source object")
            if _identity(actual_kind, payload) != oid:
                raise SourceError("Git object identity mismatch")
            total += len(payload)
            objects[oid] = (actual_kind, payload)
        actual_kind, payload = objects[oid]
        if actual_kind != kind or len(payload) > limit:
            raise SourceError("unexpected source object type or size")
        return payload

    commit = get(revision, "commit", MAX_COMMIT)
    header, separator, _ = commit.partition(b"\n\n")
    lines = header.split(b"\n")
    if (not separator or not re.fullmatch(rb"tree [0-9a-f]{40}", lines[0])
            or any(line.startswith(b"tree ") for line in lines[1:]) or b"\0" in header):
        raise SourceError("unsupported Git commit header")
    root = lines[0][5:].decode("ascii")
    result = {}
    for name in selected:
        components = (PACKAGE_PATH + "/" + name).encode("ascii").split(b"/")
        oid = root
        for index, component in enumerate(components):
            if oid not in trees:
                trees[oid] = _tree(get(oid, "tree", MAX_TREE))
            entry = trees[oid].get(component)
            if entry is None:
                raise SourceError("selected source path is missing")
            mode, oid = entry
            leaf = index == len(components) - 1
            if mode != (b"100644" if leaf else b"40000"):
                raise SourceError("selected source path has unsupported mode")
            if leaf:
                result[name] = get(oid, "blob", MAX_BLOB)
    return result


class GitObjects:
    """POSIX bounded data adapter over a trusted immutable Git directory.

    `git_dir` and `git` belong to the host application, never a candidate's
    checkout instructions. Local Git metadata/configuration must be trusted.
    Global/system config and inherited credentials/alternates are unavailable.
    Versions without --no-lazy-fetch fail; no compatibility fallback exists.
    """

    def __init__(self, git_dir, *, git="/usr/bin/git"):
        if (type(git_dir) is not str or not git_dir.startswith("/") or "\0" in git_dir
                or type(git) is not str or not git.startswith("/") or "\0" in git):
            raise SourceError("trusted Git paths must be absolute")
        self.command = [
            git, "--no-pager", "--no-replace-objects", "--no-lazy-fetch",
            "--git-dir", git_dir, "-c", "protocol.allow=never",
            "-c", "core.hooksPath=/dev/null", "cat-file", "--batch",
        ]
        self.environment = {
            "LC_ALL": "C", "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_SYSTEM": "/dev/null",
            "GIT_NO_REPLACE_OBJECTS": "1", "GIT_NO_LAZY_FETCH": "1",
            "GIT_TERMINAL_PROMPT": "0", "GIT_ALLOW_PROTOCOL": "",
        }
        self.process = None

    def __enter__(self):
        if os.name != "posix" or not hasattr(os, "set_blocking"):
            raise SourceError("bounded POSIX Git transport is unavailable")
        self.deadline = time.monotonic() + SESSION_SECONDS
        try:
            self.process = subprocess.Popen(
                self.command, cwd="/", env=self.environment, stdin=subprocess.PIPE,
                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, close_fds=True,
                bufsize=0,
            )
            os.set_blocking(self.process.stdin.fileno(), False)
            os.set_blocking(self.process.stdout.fileno(), False)
        except (OSError, ValueError):
            self._finish(abort=True)
            raise SourceError("cannot start trusted Git transport") from None
        return self

    def _ready(self, descriptor, *, writing=False):
        remaining = self.deadline - time.monotonic()
        if remaining <= 0:
            raise SourceError("source object session deadline exceeded")
        readers, writers, _ = select.select(
            [] if writing else [descriptor], [descriptor] if writing else [], [], remaining,
        )
        if not (readers or writers):
            raise SourceError("source object session deadline exceeded")

    def _read(self, count):
        chunks = []
        while count:
            descriptor = self.process.stdout.fileno()
            self._ready(descriptor)
            try:
                chunk = os.read(descriptor, min(count, 64 * 1024))
            except BlockingIOError:
                continue
            if not chunk:
                raise SourceError("truncated Git object response")
            chunks.append(chunk)
            count -= len(chunk)
        return b"".join(chunks)

    def __call__(self, oid, limit):
        _oid(oid)
        if type(limit) is not int or not 0 <= limit <= MAX_BLOB:
            raise SourceError("invalid Git transport byte limit")
        if self.process is None:
            raise SourceError("Git transport is not open")
        try:
            request = (oid + "\n").encode("ascii")
            while request:
                descriptor = self.process.stdin.fileno()
                self._ready(descriptor, writing=True)
                try:
                    written = os.write(descriptor, request)
                except BlockingIOError:
                    continue
                if not written:
                    raise SourceError("cannot write Git object request")
                request = request[written:]
            header = bytearray()
            while len(header) < 128:
                header.extend(self._read(1))
                if header[-1:] == b"\n":
                    break
            match = re.fullmatch(rb"([0-9a-f]{40}) (commit|tree|blob) (0|[1-9][0-9]{0,9})\n", header)
            if not match or match[1].decode("ascii") != oid:
                raise SourceError("invalid Git object response header")
            size = int(match[3])
            if size > limit:
                raise SourceError("Git object exceeds transport byte limit")
            payload = self._read(size)
            if self._read(1) != b"\n":
                raise SourceError("invalid Git object response delimiter")
            return match[2].decode("ascii"), payload
        except (OSError, ValueError):
            raise SourceError("Git object transport failed") from None

    def _finish(self, *, abort):
        process, self.process = self.process, None
        if process is None:
            return
        try:
            process.stdin.close()
            if abort and process.poll() is None:
                process.kill()
            try:
                status = process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=2)
                raise SourceError("trusted Git transport did not terminate") from None
            if status and not abort:
                raise SourceError("trusted Git transport exited unsuccessfully")
        finally:
            process.stdout.close()

    def __exit__(self, exc_type, exc, traceback):
        self._finish(abort=exc_type is not None)
