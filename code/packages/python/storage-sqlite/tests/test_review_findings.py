"""
Regressions for the findings of the security review of the durability work.

Each test injects one failure — a full disk, a failing read, a host that
cannot answer "does this file exist?", a symbolic link planted where the
journal goes, a journal some other tool left — and checks two things: the
failure is visible, and the database is still whole afterwards.
"""

from __future__ import annotations

import errno
import os
import sqlite3
import stat
from pathlib import Path

from sql_backend import ColumnDef, IndexDef, TriggerDef

from _faulty_fs import Crash, FaultyDisk
from _harness import parametrize, raises
from storage_sqlite import SqliteFileBackend
from storage_sqlite.errors import JournalError
from storage_sqlite.pager import Pager, _journal_header, _journal_record
from storage_sqlite.vfs import OsFileSystem

DB = os.path.abspath("/faulty/review.db")
PS = 512


def _journal_of(db: str) -> str:
    """Where the pager puts the journal for *db*."""
    return Pager(db, fs=FaultyDisk())._journal_path  # noqa: SLF001


def _check(image: bytes, tmp_path: Path) -> list[str]:
    """The real sqlite3 reads the file; return the names in its schema."""
    path = tmp_path / "oracle.db"
    path.write_bytes(image)
    con = sqlite3.connect(path)
    try:
        assert con.execute("PRAGMA integrity_check").fetchone()[0] == "ok"
        return sorted(r[0] for r in con.execute("SELECT name FROM sqlite_master"))
    finally:
        con.close()


# ------------------------------------------------------------------
# 1. CREATE TABLE with automatic indexes is one statement.
# ------------------------------------------------------------------

def _names(image: bytes, tmp_path: Path) -> list[str]:
    """What is in the schema after a statement that may have completed.

    sqlite3 judges every image without ``t``.  With ``t`` our own reader
    must: sqlite3 rejects the automatic-index rows this package writes for
    ``UNIQUE`` columns (a separate, older incompatibility).
    """
    backend = SqliteFileBackend(DB, fs=FaultyDisk({DB: image}))
    names = backend.tables()
    names += [index.name for index in backend.list_indexes()]
    backend.close()
    return sorted(names) if "t" in names else _check(image, tmp_path)


_BASE = [ColumnDef(name="a", type_name="TEXT")]
_WIDE = [
    ColumnDef(name="id", type_name="INTEGER", primary_key=True, autoincrement=True),
    ColumnDef(name="u", type_name="TEXT", unique=True),
    ColumnDef(name="v", type_name="TEXT", unique=True),
]
_ALL_OF_T = [
    "base",
    "sqlite_autoindex_t_1",
    "sqlite_autoindex_t_2",
    "sqlite_sequence",
    "t",
]


def _with_base(disk: FaultyDisk) -> SqliteFileBackend:
    backend = SqliteFileBackend(DB, fs=disk)
    handle = backend.begin_transaction()
    backend.create_table("base", _BASE, if_not_exists=False)
    backend.commit(handle)
    return backend


def _later_commit(backend: SqliteFileBackend) -> None:
    """An unrelated transaction; it must not carry a failed statement along."""
    handle = backend.current_transaction() or backend.begin_transaction()
    backend.insert("base", {"a": "later"})
    backend.commit(handle)


def _create_table_ops() -> int:
    disk = FaultyDisk()
    backend = _with_base(disk)
    start = disk.ops
    backend.create_table("t", _WIDE, if_not_exists=False)
    return disk.ops - start


@parametrize("kind", ["enospc", "eio", "dead"])
def test_create_table_is_all_or_nothing_at_every_operation(
    kind: str, tmp_path: Path
) -> None:
    total = _create_table_ops()
    assert total > 5
    for at in range(total):
        disk = FaultyDisk()
        backend = _with_base(disk)
        disk.arm(kind, at)
        with raises(OSError):
            backend.create_table("t", _WIDE, if_not_exists=False)
        assert disk.triggered
        last_op = disk.trace[disk.at][0]
        disk.heal()
        label = f"{kind}@{at} ({last_op})"
        # The very last step syncs the removal of the journal.  Failing there
        # leaves the outcome unknown (and the pager unusable): the statement
        # is then wholly there or wholly absent, never in part.
        if at == total - 1:
            assert last_op == "sync_dir", label
            backend.close()
            assert _names(disk.snapshot(DB), tmp_path) in (["base"], _ALL_OF_T)
            continue
        if backend._pager._broken is not None:  # noqa: SLF001
            backend._pager.rollback()  # noqa: SLF001
        assert backend.tables() == ["base"], label
        _later_commit(backend)
        backend.close()
        assert _check(disk.snapshot(DB), tmp_path) == ["base"], label


def test_create_table_survives_a_crash_at_every_operation(tmp_path: Path) -> None:
    for at in range(_create_table_ops()):
        disk = FaultyDisk()
        backend = _with_base(disk)
        disk.arm("crash", at)
        with raises(Crash):
            backend.create_table("t", _WIDE, if_not_exists=False)
        for seed in [None, *range(6)]:
            again = disk.restart(power_cut_seed=seed)
            SqliteFileBackend(DB, fs=again).close()
            assert _names(again.snapshot(DB), tmp_path) in (["base"], _ALL_OF_T)


def test_second_auto_index_failing_leaves_no_table(tmp_path: Path) -> None:
    """A failure that is not the disk's: the second index name is taken."""
    disk = FaultyDisk()
    backend = _with_base(disk)
    backend.create_index(
        IndexDef(name="sqlite_autoindex_t_2", table="base", columns=["a"])
    )
    with raises(Exception, match="sqlite_autoindex_t_2"):
        backend.create_table("t", _WIDE, if_not_exists=False)
    assert backend.tables() == ["base"]
    _later_commit(backend)
    backend.close()
    assert _check(disk.snapshot(DB), tmp_path) == ["base", "sqlite_autoindex_t_2"]


# ------------------------------------------------------------------
# 3. Any DDL statement that fails part way leaves nothing staged.
# ------------------------------------------------------------------


def _populated() -> dict[str, bytes]:
    disk = FaultyDisk()
    backend = _with_base(disk)
    backend.create_table(
        "big", [ColumnDef(name="k", type_name="TEXT")], if_not_exists=False
    )
    handle = backend.begin_transaction()
    for i in range(300):
        backend.insert("big", {"k": f"{i:04}" + "x" * 200})
    backend.create_index(IndexDef(name="big_k", table="big", columns=["k"]))
    assert handle
    backend.create_trigger(_TRIGGER)
    handle = backend.current_transaction()
    backend.commit(handle)
    backend.close()
    return {DB: disk.snapshot(DB)}


_TRIGGER = TriggerDef(
    name="tg", table="big", timing="AFTER", event="INSERT", body="SELECT 1;"
)

_DDL = {
    "create_table": lambda b: b.create_table("t", _WIDE, if_not_exists=False),
    "create_index": lambda b: b.create_index(
        IndexDef(name="again", table="big", columns=["k"])
    ),
    "drop_index": lambda b: b.drop_index("big_k"),
    "drop_table": lambda b: b.drop_table("big", if_exists=False),
    "add_column": lambda b: b.add_column(
        "big", ColumnDef(name="z", type_name="TEXT")
    ),
    "create_trigger": lambda b: b.create_trigger(
        TriggerDef(
            name="tg2", table="big", timing="AFTER", event="INSERT", body="SELECT 2;"
        )
    ),
    "drop_trigger": lambda b: b.drop_trigger("tg"),
}


def _staged(backend: SqliteFileBackend) -> tuple[dict[int, bytes], int]:
    pager = backend._pager  # noqa: SLF001
    return dict(pager._dirty), pager._size_pages  # noqa: SLF001


@parametrize("statement", list(_DDL))
def test_ddl_that_hits_a_read_error_stages_nothing(statement: str) -> None:
    image = _populated()
    failures = 0
    at = 0
    while True:
        disk = FaultyDisk(image)
        backend = SqliteFileBackend(DB, fs=disk)
        before = _staged(backend)
        disk.arm_read(at)
        try:
            _DDL[statement](backend)
        except OSError:
            failures += 1
            assert _staged(backend) == before, f"{statement}: read {at}"
            assert disk.snapshot(DB) == image[DB]
        if not disk.triggered:
            break  # the statement makes fewer reads than this
        at += 1
    assert failures > 0, "no read was ever failed"


def test_journal_naming_a_page_twice_is_refused() -> None:
    journal_path = _journal_of(DB)
    record = _journal_record(b"nonc", 1, bytes(PS))
    files = {DB: bytes(2 * PS), journal_path: _journal_header(PS, 2, 2, b"nonc")}
    files[journal_path] += record * 2
    with raises(JournalError, match="twice"):
        Pager(DB, fs=FaultyDisk(files))._open_file(page_size=PS)  # noqa: SLF001


def test_create_index_failing_in_backfill_stages_nothing(tmp_path: Path) -> None:
    """A key too large for the index is not a duplicate, and must also undo."""
    disk = FaultyDisk()
    backend = _with_base(disk)
    handle = backend.begin_transaction()
    backend.insert("base", {"a": "small"})
    backend.insert("base", {"a": "y" * 20000})
    before = _staged(backend)
    with raises(Exception):  # noqa: B017 - whatever the index tree raises
        backend.create_index(IndexDef(name="i", table="base", columns=["a"]))
    assert _staged(backend) == before
    backend.commit(handle)
    backend.close()
    assert _check(disk.snapshot(DB), tmp_path) == ["base"]


# ------------------------------------------------------------------
# 2. "Cannot tell" is not "does not exist".
# ------------------------------------------------------------------


class _NoAnswer(FaultyDisk):
    """A disk whose existence check fails for one path until healed."""

    def __init__(self, files: dict[str, bytes], unknown: str) -> None:
        super().__init__(files)
        self.unknown: str | None = unknown

    def exists(self, path: str) -> bool:
        if path == self.unknown:
            raise OSError(errno.EIO, "cannot stat")
        return super().exists(path)


def test_host_file_system_reports_errors_from_exists(tmp_path: Path) -> None:
    fs = OsFileSystem()
    assert not fs.exists(str(tmp_path / "missing"))
    (tmp_path / "plain").write_bytes(b"")
    assert fs.exists(str(tmp_path / "plain"))
    assert not fs.exists(str(tmp_path / "plain" / "child"))  # not a directory
    if os.name == "nt":
        return  # creating a symbolic link needs a privilege there
    loop = tmp_path / "loop"
    loop.symlink_to(loop)
    with raises(OSError):
        fs.exists(str(loop / "db"))


@parametrize("which", ["database", "journal"])
def test_unanswered_existence_check_changes_nothing(which: str) -> None:
    journal_path = _journal_of(DB)
    page = bytes([1]) * PS
    files = {
        DB: bytes([2]) * PS,
        journal_path: _journal_header(PS, 1, 1, b"nonc")
        + _journal_record(b"nonc", 1, page),
    }
    disk = _NoAnswer(files, DB if which == "database" else journal_path)
    with raises(OSError, match="cannot stat"):
        if which == "database":
            Pager.create(DB, page_size=PS, fs=disk)
        else:
            Pager.open(DB, fs=disk)
    assert {p: disk.snapshot(p) for p in disk.nodes} == files
    assert disk.ops == 0
    disk.unknown = None
    pager = Pager(DB, fs=disk)
    pager._open_file(page_size=PS)  # noqa: SLF001 - raw, headerless pages
    assert pager.read(1) == page
    pager.close()


class _Invisible(FaultyDisk):
    """A database that appears just after the pager looked for it."""

    def exists(self, path: str) -> bool:
        return path != DB and super().exists(path)


def test_create_never_adopts_a_database_that_appeared_meanwhile() -> None:
    disk = _Invisible({DB: b"someone else's"})
    with raises(FileExistsError):
        Pager.create(DB, fs=disk)
    assert disk.snapshot(DB) == b"someone else's"


# ------------------------------------------------------------------
# 4. The journal is neither a way out of the directory nor a leak.
# ------------------------------------------------------------------


def _committed(path: Path) -> Pager:
    pager = Pager.create(path, page_size=PS)
    pager.write(pager.allocate(), bytes([7]) * PS)
    pager.commit()
    pager.write(1, bytes([8]) * PS)
    return pager


def test_journal_takes_the_database_permissions(tmp_path: Path) -> None:
    if os.name == "nt":
        return  # no permission bits to copy
    db = tmp_path / "private.db"
    pager = _committed(db)
    os.chmod(db, 0o600)
    pager._write_journal()  # noqa: SLF001 - look at it before it is removed
    journal = Path(pager._journal_path)  # noqa: SLF001
    assert stat.S_IMODE(journal.stat().st_mode) == 0o600
    pager.close()


def test_commit_does_not_write_through_a_planted_link(tmp_path: Path) -> None:
    if os.name == "nt":
        return  # no O_NOFOLLOW, and linking needs a privilege
    db = tmp_path / "app.db"
    victim = tmp_path / "victim"
    victim.write_bytes(b"keep me")
    pager = _committed(db)
    journal = Path(pager._journal_path)  # noqa: SLF001
    journal.symlink_to(victim)
    with raises(OSError):
        pager.commit()
    assert victim.read_bytes() == b"keep me"
    journal.unlink(missing_ok=True)  # recovery: the plant is cleared away
    pager.rollback()
    pager.write(1, bytes([9]) * PS)
    pager.commit()
    pager.close()
    assert db.read_bytes() == bytes([9]) * PS


def test_recovery_does_not_read_through_a_planted_link(tmp_path: Path) -> None:
    if os.name == "nt":
        return
    db = tmp_path / "app.db"
    with _committed(db) as pager:
        pager.commit()
        journal = Path(pager._journal_path)  # noqa: SLF001
    elsewhere = tmp_path / "elsewhere"
    elsewhere.write_bytes(bytes(64))
    journal.symlink_to(elsewhere)
    with raises(JournalError):
        Pager.open(db)
    assert elsewhere.read_bytes() == bytes(64)


# ------------------------------------------------------------------
# 5. Another tool's journal is never ignored, replayed or removed.
# ------------------------------------------------------------------


def test_our_journal_does_not_use_sqlite3s_name() -> None:
    assert _journal_of(DB) == DB + "-rjournal"


@parametrize("content", [b"", bytes(512), b"\xd9\xd5\x05\xf9 a journal"])
def test_open_refuses_a_database_with_a_sqlite3_journal(content: bytes) -> None:
    disk = FaultyDisk()
    _with_base(disk).close()
    files = {DB: disk.snapshot(DB), DB + "-journal": content}
    disk = FaultyDisk(files)
    with raises(JournalError, match="another tool"):
        SqliteFileBackend(DB, fs=disk)
    assert disk.ops == 0
    disk.remove(DB + "-journal")  # recovery: that tool resolves its journal
    SqliteFileBackend(DB, fs=disk).close()


def test_create_refuses_beside_a_sqlite3_journal() -> None:
    disk = FaultyDisk({DB + "-journal": b"hot"})
    with raises(JournalError, match="another tool"):
        SqliteFileBackend(DB, fs=disk)
    assert list(disk.nodes) == [DB + "-journal"]
    assert disk.ops == 0


# ------------------------------------------------------------------
# 6. Recovery reads the header before believing the journal's size.
# ------------------------------------------------------------------


@parametrize(
    "header",
    [
        _journal_header(PS, 1, 1, b"nonc"),  # claims less than the file holds
        _journal_header(PS, 0x7FFFFFFF, 0x7FFFFFFF, b"nonc"),  # claims far more
        _journal_header(PS, 2000, 2000, b"nonc"),  # more pages than the database
        b"NOTMAGIC" + bytes(20),
    ],
)
def test_oversized_journal_is_refused_from_its_header(header: bytes) -> None:
    journal_path = _journal_of(DB)
    body = bytes(2000 * (PS + 8))
    disk = FaultyDisk({DB: bytes(PS), journal_path: header + body})
    with raises(JournalError):
        Pager(DB, fs=disk)._open_file(page_size=PS)  # noqa: SLF001
    asked = [length for path, length in disk.reads if path == journal_path]
    assert asked and sum(asked) <= 28, asked
