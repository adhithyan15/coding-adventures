"""
The pager: the bottom of the storage stack.

The pager is the only thing that touches the database file. Everything
above — B-trees, records, ``sqlite_schema`` — reads and writes pages
through this object and never seeks raw bytes on the file.

What the pager guarantees
-------------------------

**Page I/O.** Fixed-size pages (512–65536 bytes, always a power of two),
1-based numbering (page 1 at byte offset 0, page 2 at byte offset
``page_size``, …). Reads return exactly ``page_size`` bytes; writes take
exactly ``page_size`` bytes. Page 0 is illegal.

The page size is determined at database creation time (default 4096) and
stored in the 100-byte SQLite header at bytes 16–17 of page 1. On
:meth:`open`, the pager reads that field and uses it for all subsequent I/O
so an existing database is always handled at its native page size.

**Caching.** A small LRU cache (default 32 pages) holds recently-read
clean pages. Writes go first to an in-memory dirty-page table; they
don't touch the file until :meth:`commit`.

**Atomic commit via a rollback journal.** A transaction's writes are
staged in memory. :meth:`commit` does this sequence:

    1. Build a journal of *original* contents for every page being
       modified that existed before this transaction.
    2. Write the journal header with a sentinel record-count and fsync
       the journal.
    3. Finalise the journal header with the real record-count, fsync
       the journal.
    4. Apply every dirty page to the main file, fsync the main file.
    5. Delete the journal.

The journal's directory entry is synced after step 3 and its removal after
step 5.  If a step *fails* rather than crashes (disk full, I/O error), the
pager restores the file from the journal before raising; if it cannot, it
refuses all further work and leaves the journal for the next :meth:`open`.

A crash anywhere in steps 1–3 leaves a non-finalised journal that
recovery discards (main file untouched). A crash in step 4 leaves a
finalised journal that recovery replays, rolling the main file back to
its pre-transaction state (no partial commit). A crash in step 5 also
replays — the user hadn't received a "commit succeeded" signal yet so
the rollback is legitimate. This is the standard SQLite undo-log
protocol.

:meth:`rollback` just drops the in-memory dirty-page table. Nothing has
been written to disk mid-transaction, so there is no journal file to
clean up on the mid-transaction path.  (The exception: a pager left broken
by a failed commit retries the restore first.)

:meth:`open` performs crash recovery before returning: if a journal
file is present, it is replayed (if finalised) or deleted (if not) so
the main file is consistent before any caller sees it.

**The journal is ``<db>-rjournal``.**  ``<db>-journal`` is sqlite3's name,
for sqlite3's format.  Sharing it would invite sqlite3 to discard ours, so we
use our own; and a ``<db>-journal`` found at :meth:`open` or :meth:`create`
means some other tool has unfinished work, so both refuse with
:class:`~storage_sqlite.errors.ForeignJournalError`.

**A damaged journal is never applied.** The header and every record carry a
CRC-32, and the whole journal is verified before the first byte is written to
the database.  A journal that fails is kept and :meth:`open` raises
:class:`~storage_sqlite.errors.JournalError`: the database may be half
applied, so reading it would be worse than refusing.  See
:meth:`Pager._verify_journal`.

**v1 limitations** (deferred per ``code/specs/storage-sqlite.md``):

- Large transactions hold every dirty page in memory until commit. Real
  SQLite spills to disk; we don't (yet).
- Single-process, single-writer. No POSIX advisory locking.
- Journal format is our own simple layout, not the real SQLite rollback
  journal byte layout. That's fine because the journal file is transient
  and only relevant to *our* crash recovery — the *main* file is what
  must be byte-compatible with SQLite, and this module doesn't impose a
  format on the main file at all.
"""

from __future__ import annotations

import contextlib
import os
import struct
import zlib
from collections import OrderedDict
from types import TracebackType

from storage_sqlite.errors import (
    CorruptDatabaseError,
    ForeignJournalError,
    JournalError,
)
from storage_sqlite.vfs import (
    DBFile,
    FileSystem,
    OsFileSystem,
    read_exact,
    write_all,
)

PAGE_SIZE: int = 4096
"""Default page size.  SQLite supports 512, 1024, 2048, 4096, 8192,
16384, 32768, and 65536.  A :class:`Pager` uses the page size stored
in the database header — this constant is the default for new databases."""

# All page sizes valid per the SQLite file-format specification.
_VALID_PAGE_SIZES: frozenset[int] = frozenset(
    {512, 1024, 2048, 4096, 8192, 16384, 32768, 65536}
)

_DEFAULT_CACHE_PAGES: int = 32

# Our rollback journal format (version 2). See module docstring for the protocol.
#
#   [28-byte header]
#     0..8    magic      b"RJRNL\\0\\2\\0"   (8 bytes, arbitrary — not SQLite's)
#     8..12   page_size  u32 BE
#     12..16  record_cnt u32 BE  (sentinel 0xFFFFFFFF while mid-flight;
#                                  real count after finalisation)
#     16..20  initial_size_pages u32 BE  (file size at txn start — used
#                                         to truncate the main file back
#                                         on replay)
#     20..24  nonce      4 random bytes, new for every journal
#     24..28  header_crc u32 BE  CRC-32 of bytes 0..24
#   [each record]
#     0..4        page_no    u32 BE
#     4..4+PS     original page contents
#     4+PS..8+PS  crc        u32 BE  CRC-32 of nonce + page_no + contents
#
# CRC-32 catches every single-bit error.  Mixing in the nonce means a record
# left over from an earlier journal (stale blocks resurfacing after a power
# cut) does not verify.  SQLite's own journal checksum samples only every
# 200th byte, so it could not make the first promise; that, and no
# compatibility with sqlite3's journal, is the trade taken here.
_JOURNAL_MAGIC: bytes = b"RJRNL\x00\x02\x00"
_JOURNAL_PREAMBLE_FMT: str = ">8sIII4s"
_JOURNAL_PREAMBLE_SIZE: int = 24
_JOURNAL_HEADER_SIZE: int = 28
_JOURNAL_SENTINEL: int = 0xFFFFFFFF
_NONCE_SIZE: int = 4


def _u32(value: int) -> bytes:
    return struct.pack(">I", value)


def _journal_header(
    page_size: int, record_count: int, initial_size: int, nonce: bytes
) -> bytes:
    preamble = struct.pack(
        _JOURNAL_PREAMBLE_FMT,
        _JOURNAL_MAGIC,
        page_size,
        record_count,
        initial_size,
        nonce,
    )
    return preamble + _u32(zlib.crc32(preamble))


def _journal_record(nonce: bytes, page_no: int, payload: bytes) -> bytes:
    body = _u32(page_no) + payload
    return body + _u32(zlib.crc32(nonce + body))


def _parse_records(
    data: bytes, page_size: int, nonce: bytes
) -> list[tuple[int, bytes]]:
    """Every record after the header, or :class:`JournalError` if any is bad."""
    size = 4 + page_size + 4
    records = []
    for offset in range(_JOURNAL_HEADER_SIZE, len(data), size):
        record = data[offset : offset + size]
        if len(record) < size:
            raise JournalError("journal record truncated")
        (page_no,) = struct.unpack_from(">I", record)
        payload = record[4:-4]
        if record != _journal_record(nonce, page_no, payload):
            raise JournalError(f"journal record checksum mismatch (page {page_no})")
        records.append((page_no, payload))
    return records


class Pager:
    """Page-at-a-time I/O with LRU cache and rollback journal.

    Lifecycle: :meth:`create` for a brand-new file, :meth:`open` for an
    existing one. Both return an instance usable as a context manager;
    :meth:`close` is idempotent.
    """

    __slots__ = (
        "_cache",
        "_cache_pages",
        "_broken",
        "_broken_recoverable",
        "_closed",
        "_dirty",
        "_f",
        "_foreign_journal_path",
        "_fs",
        "_initial_size_pages",
        "_journal_path",
        "_journaled",
        "_originals",
        "_page_size",
        "_path",
        "_size_pages",
    )

    def __init__(
        self,
        path: str | os.PathLike[str],
        *,
        cache_pages: int = _DEFAULT_CACHE_PAGES,
        fs: FileSystem | None = None,
    ) -> None:
        self._fs: FileSystem = fs if fs is not None else OsFileSystem()
        self._path: str = str(path)
        self._journal_path: str = self._path + "-rjournal"
        self._foreign_journal_path: str = self._path + "-journal"
        self._cache_pages: int = cache_pages
        # Opened lazily in ``create`` / ``open``.
        self._f = None  # type: ignore[assignment]
        self._page_size: int = PAGE_SIZE  # overwritten in _open_file
        self._size_pages: int = 0
        self._initial_size_pages: int = 0
        self._cache: OrderedDict[int, bytes] = OrderedDict()
        self._dirty: dict[int, bytes] = {}
        self._journaled: set[int] = set()
        self._originals: dict[int, bytes] = {}
        self._closed: bool = False
        # Set when a commit failed and the file could not be put back.  See
        # :meth:`commit`.
        self._broken: str | None = None
        self._broken_recoverable: bool = False

    # ------------------------------------------------------------------
    # Public surface properties.
    # ------------------------------------------------------------------

    @property
    def page_size(self) -> int:
        """The page size for this database, read from the header on :meth:`open`."""
        return self._page_size

    @property
    def size_pages(self) -> int:
        """Current logical size of the database in pages, including any
        pages allocated (but not yet committed) in the current transaction.
        """
        return self._size_pages

    # ------------------------------------------------------------------
    # Construction.
    # ------------------------------------------------------------------

    @classmethod
    def create(
        cls,
        path: str | os.PathLike[str],
        *,
        page_size: int = PAGE_SIZE,
        cache_pages: int = _DEFAULT_CACHE_PAGES,
        fs: FileSystem | None = None,
    ) -> Pager:
        """Create a fresh zero-page file and return a pager over it.

        *page_size* sets the page size for the new database (default 4096).
        Valid values are powers of two from 512 to 65536. The caller must
        write a properly-formatted header (e.g. via
        :func:`~storage_sqlite.schema.initialize_new_database`) so that
        subsequent :meth:`open` calls can read the page size back from
        the file.

        Raises :class:`FileExistsError` if the path already exists — the
        caller should explicitly delete first if they want to overwrite.
        """
        if page_size not in _VALID_PAGE_SIZES:
            raise ValueError(
                f"page_size must be one of {sorted(_VALID_PAGE_SIZES)}, got {page_size}"
            )
        pager = cls(path, cache_pages=cache_pages, fs=fs)
        if pager._fs.exists(pager._path):
            raise FileExistsError(
                f"refusing to overwrite existing file: {pager._path}"
            )
        pager._refuse_foreign_journal()
        # A journal with no database belongs to a file that no longer exists;
        # replaying it into the new one would invent contents.
        if pager._fs.exists(pager._journal_path):
            pager._fs.remove(pager._journal_path)
            pager._fs.sync_dir(pager._journal_path)
        pager._fs.open(pager._path, create=True, exclusive=True).close()
        pager._open_file(page_size=page_size)
        return pager

    @classmethod
    def open(
        cls,
        path: str | os.PathLike[str],
        *,
        cache_pages: int = _DEFAULT_CACHE_PAGES,
        fs: FileSystem | None = None,
    ) -> Pager:
        """Open an existing file. Replays a hot journal if present.

        The page size is read from bytes 16–17 of the database header on
        page 1.  If the file is empty (just created and not yet written),
        the default page size 4096 is used temporarily; the caller should
        write the header immediately so subsequent opens detect the correct
        size.
        """
        pager = cls(path, cache_pages=cache_pages, fs=fs)
        if not pager._fs.exists(pager._path):
            raise FileNotFoundError(pager._path)
        pager._open_file()
        return pager

    def _refuse_foreign_journal(self) -> None:
        """Fail closed on a journal we did not write and cannot read."""
        if self._fs.exists(self._foreign_journal_path):
            raise ForeignJournalError(
                f"{self._foreign_journal_path} exists: another tool (sqlite3, or "
                "an older version of this package) left a journal. Resolve it "
                "with that tool first; it has not been read or changed."
            )

    def _open_file(self, page_size: int = PAGE_SIZE) -> None:
        self._refuse_foreign_journal()
        self._f = self._fs.open(self._path)
        try:
            self._page_size = self._probe_page_size(page_size)
            # Recover *first*: a hot journal must be resolved before any
            # caller reads a page, and a crash half way through appending
            # pages leaves a length that only recovery can repair.
            if self._fs.exists(self._journal_path):
                self._recover()
            file_size = self._f.size()
            if file_size % self._page_size != 0:
                raise CorruptDatabaseError(
                    f"file size {file_size} is not a multiple of "
                    f"page size {self._page_size}"
                )
        except BaseException:
            self._f.close()
            raise
        self._size_pages = file_size // self._page_size
        self._initial_size_pages = self._size_pages

    def _probe_page_size(self, default: int) -> int:
        """Page size from the database header, or *default* if there is none."""
        assert self._f is not None
        magic = read_exact(self._f, 0, 18)
        if len(magic) < 18 or magic[:16] != b"SQLite format 3\x00":
            # Fresh, or a raw file without a proper header (tests, non-schema
            # pagers).
            return default
        (encoded,) = struct.unpack(">H", magic[16:18])
        actual = 65536 if encoded == 1 else encoded
        if actual not in _VALID_PAGE_SIZES:
            raise CorruptDatabaseError(
                f"invalid page size in database header: {actual}"
            )
        return actual

    # ------------------------------------------------------------------
    # Transaction-level operations.
    # ------------------------------------------------------------------

    def read(self, page_no: int) -> bytes:
        """Return the 4096-byte contents of ``page_no``.

        Looks in the dirty-page table first (so writes are visible within
        the same transaction), then the LRU cache, then falls through to
        the main file.
        """
        self._assert_usable()
        self._check_page_no(page_no)

        if page_no in self._dirty:
            return self._dirty[page_no]

        if page_no in self._cache:
            self._cache.move_to_end(page_no)
            return self._cache[page_no]

        data = self._read_from_main(page_no)
        self._cache_put(page_no, data)
        return data

    def write(self, page_no: int, data: bytes) -> None:
        """Stage a write to ``page_no``.

        The write lands on disk only at :meth:`commit`. If this is the
        first write to ``page_no`` in the current transaction *and*
        ``page_no`` existed before the transaction, the original contents
        are snapshotted so the journal can restore them on a crashed
        commit.
        """
        self._assert_usable()
        self._check_page_no(page_no)
        if len(data) != self._page_size:
            raise ValueError(f"data must be exactly {self._page_size} bytes, got {len(data)}")

        # Snapshot the original once, on the first write in this txn,
        # *if* the page existed pre-txn. Pages newly allocated this txn
        # have no "original" — on rollback they simply cease to exist.
        if page_no <= self._initial_size_pages and page_no not in self._journaled:
            self._originals[page_no] = self._read_from_main(page_no)
            self._journaled.add(page_no)

        # ``data`` is stored by reference — callers must not mutate a
        # bytearray they handed in. We copy to ``bytes`` defensively.
        self._dirty[page_no] = bytes(data)

    def allocate(self) -> int:
        """Reserve the next page number.

        The freshly-allocated page is initialised to zeros in the
        dirty-page table, so subsequent reads see a defined state. The
        page number is one past the current size.
        """
        self._assert_usable()
        self._size_pages += 1
        new_no = self._size_pages
        self._dirty[new_no] = b"\x00" * self._page_size
        return new_no

    def commit(self) -> None:
        """Atomically apply every dirty page to the main file.

        No-op if nothing is dirty — no journal file is created in that
        case. Callers can call ``commit`` freely at transaction
        boundaries regardless of whether anything was actually written.
        """
        self._assert_usable()
        if not self._dirty:
            return

        # Phase 1: the journal.  The database file has not been touched, so a
        # failure here only needs the half-written journal thrown away.
        try:
            self._write_journal()
        except BaseException:
            with contextlib.suppress(Exception):
                self._drop_journal()
            raise

        # Phase 2: the database.  From the first write until the journal is
        # removed, the file may be a mixture of old and new pages.
        try:
            self._apply_dirty_to_main()
            # The journal becoming unlinked is the "this transaction
            # committed" signal. A crash before this point → recovery
            # replays. A crash after → nothing to replay.
            self._fs.remove(self._journal_path)
        except BaseException:
            self._restore_after_failed_commit()
            raise

        try:
            self._fs.sync_dir(self._journal_path)
        except BaseException:
            # The journal is gone, so there is nothing to restore from, and we
            # cannot tell whether its removal will survive a power cut.
            self._broken = "the outcome of the last commit is unknown; reopen"
            self._broken_recoverable = False
            raise

        # Success: the txn boundary moves forward.
        #
        # Promote every committed page into the LRU cache so that reads
        # *within the same Pager session* immediately after commit see the
        # newly-written data without going back to disk.  Without this
        # promotion the cache can hold stale pre-txn values for pages that
        # were written during the transaction (the cache is populated on
        # first *read*, not on write, so a page that was only written in
        # this txn would not be in the cache yet, but a page that was read
        # before being modified *would* be in the cache with its old value).
        for page_no, data in self._dirty.items():
            self._cache_put(page_no, data)
        self._initial_size_pages = self._size_pages
        self._dirty.clear()
        self._originals.clear()
        self._journaled.clear()

    def rollback(self) -> None:
        """Discard every pending write.

        Normally no disk I/O.  After a commit that failed and could not be
        undone, this retries the undo and raises if it still cannot.
        """
        self._assert_open()
        if self._broken is not None:
            if not self._broken_recoverable:
                raise JournalError(f"pager needs recovery: {self._broken}")
            self._replay_journal()
            self._drop_journal()
            self._broken = None
        # Evict any dirty pages from the cache before clearing dirty, so
        # subsequent reads see the *committed* state (from the last commit
        # or the initial file contents) rather than the discarded dirty
        # values.  For pages that existed before this transaction the cache
        # will be repopulated from the main file on the next read; for
        # freshly-allocated pages the cache entry is simply gone (which is
        # correct — those page numbers cease to exist after rollback).
        for page_no in self._dirty:
            self._cache.pop(page_no, None)
        self._dirty.clear()
        self._originals.clear()
        self._journaled.clear()
        # Drop any pages allocated this txn by shrinking back to the
        # pre-txn size. The file itself wasn't extended yet, so there's
        # nothing to truncate — the extension only happens in ``commit``.
        self._size_pages = self._initial_size_pages

    # ------------------------------------------------------------------
    # Lifecycle.
    # ------------------------------------------------------------------

    def close(self) -> None:
        """Release the file handle.

        Pending dirty writes are discarded silently — for durability the
        caller must ``commit`` first. Idempotent.
        """
        if self._closed:
            return
        self._closed = True
        self._dirty.clear()
        self._originals.clear()
        self._journaled.clear()
        self._cache.clear()
        if self._f is not None:
            self._f.close()
            self._f = None  # type: ignore[assignment]

    def __enter__(self) -> Pager:
        return self

    def __exit__(
        self,
        exc_type: type[BaseException] | None,
        exc_val: BaseException | None,
        exc_tb: TracebackType | None,
    ) -> None:
        self.close()

    # ------------------------------------------------------------------
    # Internals.
    # ------------------------------------------------------------------

    def _check_page_no(self, page_no: int) -> None:
        if page_no < 1:
            raise ValueError(f"page number must be >= 1, got {page_no}")
        if page_no > self._size_pages and page_no not in self._dirty:
            raise ValueError(
                f"page {page_no} out of range (size={self._size_pages})"
            )

    def _read_from_main(self, page_no: int) -> bytes:
        # Pages allocated this txn but not yet committed are served from
        # ``_dirty`` by the caller — we should never be asked to read them
        # from main. Defensively return zeros if asked.
        if page_no > self._initial_size_pages:
            return b"\x00" * self._page_size
        assert self._f is not None
        data = read_exact(self._f, (page_no - 1) * self._page_size, self._page_size)
        if len(data) != self._page_size:
            raise CorruptDatabaseError(
                f"short read: page {page_no} returned {len(data)} bytes"
            )
        return data

    def _cache_put(self, page_no: int, data: bytes) -> None:
        self._cache[page_no] = data
        self._cache.move_to_end(page_no)
        while len(self._cache) > self._cache_pages:
            self._cache.popitem(last=False)

    def _assert_open(self) -> None:
        if self._closed:
            raise RuntimeError("pager is closed")

    def _assert_usable(self) -> None:
        self._assert_open()
        if self._broken is not None:
            raise JournalError(f"pager needs recovery: {self._broken}")

    def _restore_after_failed_commit(self) -> None:
        """Put the database file back, or refuse all further work.

        The alternative — carrying on with a half-applied file — is how a
        transaction becomes permanent by accident: the next commit would
        overwrite the only journal able to undo it.  So the pager is marked
        broken *before* the attempt, and only a complete restore clears that.
        The original error is left to propagate.
        """
        self._broken = "a commit failed part way; the journal is kept"
        self._broken_recoverable = True
        with contextlib.suppress(Exception):
            self._replay_journal()
            self._drop_journal()
            self._broken = None

    # ---- Journal write path (commit side). ----

    def _write_journal(self) -> None:
        """Write every ``_originals`` entry to the journal, then finalise.

        Two fsyncs: once after the records are written (so we can finalise
        on top of durable data), once after the finalised header (so a
        crash after this returns is recoverable).
        """
        # If nothing pre-existing changed (e.g. txn only allocated new
        # pages), the journal has zero records but we still write a
        # finalised header — recovery for such a journal is a no-op but
        # the presence of *any* journal file on disk during the apply
        # phase is what makes the commit atomic.
        nonce = self._fs.random_bytes(_NONCE_SIZE)
        j = self._fs.open(self._journal_path, create=True, journal_of=self._path)
        try:
            j.truncate(0)
            def header(record_count: int) -> bytes:
                return _journal_header(
                    self._page_size, record_count, self._initial_size_pages, nonce
                )

            write_all(j, 0, header(_JOURNAL_SENTINEL))
            offset = _JOURNAL_HEADER_SIZE
            for page_no in sorted(self._originals):
                record = _journal_record(nonce, page_no, self._originals[page_no])
                write_all(j, offset, record)
                offset += len(record)
            j.sync()
            # Finalise: rewrite header with the real record count.
            write_all(j, 0, header(len(self._originals)))
            j.sync()
        finally:
            j.close()
        # The journal's *name* must be durable too before the database is
        # touched, or a power cut could leave a half-applied file and no journal.
        self._fs.sync_dir(self._journal_path)

    def _apply_dirty_to_main(self) -> None:
        """Write every dirty page to the main file and fsync."""
        assert self._f is not None
        # Sort for deterministic on-disk write order — makes tests and
        # golden-file diffs behave predictably.
        for page_no in sorted(self._dirty):
            write_all(self._f, (page_no - 1) * self._page_size, self._dirty[page_no])
        # Shrink if this txn allocated pages that rollback later undid —
        # _size_pages at this point is the *committed* size.
        self._f.truncate(self._size_pages * self._page_size)
        self._f.sync()

    # ---- Crash recovery (open path). ----

    def _recover(self) -> None:
        """Replay or discard a hot journal left by a crashed writer."""
        self._replay_journal()
        # The journal is closed by now — Windows refuses to remove a file that
        # is still open elsewhere. Partial header, aborted commit, and
        # successful replay all converge here.
        self._drop_journal()

    def _replay_journal(self) -> None:
        """Restore the database from the journal. Idempotent; keeps the journal."""
        try:
            journal = self._fs.open(self._journal_path, journal_of=self._path)
            try:
                plan = self._verify_journal(journal)
            finally:
                journal.close()
            if plan is None:
                return
            # Nothing is written until the whole journal has been verified.
            records, initial_size, page_size = plan
            assert self._f is not None
            for page_no, payload in records:
                write_all(self._f, (page_no - 1) * page_size, payload)
            # Truncate main back to the pre-txn size so any pages allocated
            # during the failed txn disappear.
            self._f.truncate(initial_size * page_size)
            self._f.sync()
        except JournalError:
            raise
        except OSError as e:
            raise JournalError(f"journal recovery failed: {e}") from e

    def _verify_journal(
        self, journal: DBFile
    ) -> tuple[list[tuple[int, bytes]], int, int] | None:
        """Decide what a journal's bytes entitle us to do.

        Only the header is read at first.  The rest is read once the header
        has said how long the file should be and that length is no more than
        the database could need, so a huge or lying file costs 28 bytes.

        Returns ``(records, initial_size_pages, page_size)`` to replay, or
        ``None`` if the journal is provably harmless to discard.  Anything
        else raises :class:`JournalError`, leaving both files as they are.

        ==================================  ===============================
        journal                             verdict
        ==================================  ===============================
        shorter than a header               discard (commit never began)
        header all zeroes                   discard (SQLite's "not hot")
        wrong magic                         refuse
        bad header checksum, database       discard (a torn header write;
        already equals every record         there is nothing to undo)
        bad header checksum otherwise       refuse
        count is the sentinel               discard (never finalised)
        more records than database pages    refuse
        finalised, every check passes       replay
        finalised, any check fails          refuse
        ==================================  ===============================
        """
        size = journal.size()
        header = read_exact(journal, 0, _JOURNAL_HEADER_SIZE)
        if len(header) < _JOURNAL_HEADER_SIZE or not any(header):
            return None
        magic, page_size, record_count, initial_size, nonce = struct.unpack_from(
            _JOURNAL_PREAMBLE_FMT, header
        )
        if magic != _JOURNAL_MAGIC:
            raise JournalError(f"bad journal magic: {magic!r}")
        if header[_JOURNAL_PREAMBLE_SIZE:] != _u32(
            zlib.crc32(header[:_JOURNAL_PREAMBLE_SIZE])
        ):
            # The count is not to be trusted here; bound the read by the
            # database, which must be exactly its pre-transaction length.
            assert self._f is not None
            if (
                page_size == self._page_size
                and self._f.size() == initial_size * page_size
                and size <= _JOURNAL_HEADER_SIZE + initial_size * (page_size + 8)
                and self._database_matches(
                    read_exact(journal, 0, size), page_size, initial_size, nonce
                )
            ):
                return None
            raise JournalError("journal header checksum mismatch")
        if page_size not in _VALID_PAGE_SIZES:
            raise JournalError(f"journal page size {page_size} is invalid")
        assert self._f is not None
        has_header = read_exact(self._f, 0, 16) == b"SQLite format 3\x00"
        # A database that was being created has no page size of its own yet.
        if (has_header or initial_size) and page_size != self._page_size:
            raise JournalError(
                f"journal page size {page_size} != main {self._page_size}"
            )
        if record_count == _JOURNAL_SENTINEL:
            # The commit aborted mid-flight — main is still pre-txn, so there
            # is nothing to replay.
            return None
        # Every journaled page existed before the transaction, and a commit
        # never shortens the file below that.
        if record_count > min(initial_size, self._f.size() // page_size):
            raise JournalError("journal names more pages than the database holds")
        if size != _JOURNAL_HEADER_SIZE + record_count * (page_size + 8):
            raise JournalError("journal is truncated or has trailing bytes")
        data = read_exact(journal, 0, size)
        if len(data) != size:
            raise JournalError("journal record truncated")
        records = _parse_records(data, page_size, nonce)
        pages = [page_no for page_no, _ in records]
        if len(set(pages)) != len(pages) or not all(
            1 <= page_no <= initial_size for page_no in pages
        ):
            raise JournalError("journal names a page twice or out of range")
        return records, initial_size, page_size

    def _database_matches(
        self, data: bytes, page_size: int, initial_size: int, nonce: bytes
    ) -> bool:
        """Whether the database is already exactly what the journal would restore.

        The caller has checked the page size and the database's length.
        """
        assert self._f is not None
        try:
            records = _parse_records(data, page_size, nonce)
        except JournalError:
            return False
        return all(
            1 <= page_no <= initial_size
            and read_exact(self._f, (page_no - 1) * page_size, page_size) == payload
            for page_no, payload in records
        )

    def _drop_journal(self) -> None:
        with contextlib.suppress(FileNotFoundError):
            self._fs.remove(self._journal_path)
            self._fs.sync_dir(self._journal_path)
