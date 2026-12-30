"""
Atomic commit on a disk that fails.

The promise under test is short: after any single fault during ``commit``, the
database is **entirely** as it was before the transaction or **entirely** as
it is after it, and a ``commit`` that returned is never lost.

The disk is :class:`_faulty_fs.FaultyDisk`, injected through the
:class:`storage_sqlite.vfs.FileSystem` port.  All faults are placed by
operation number and all power cuts are seeded, so every failure replays.
"""

from __future__ import annotations

import os
import sqlite3
from pathlib import Path

from sql_backend import ColumnDef, IndexDef

from _faulty_fs import Crash, FaultyDisk
from _harness import parametrize, raises
from storage_sqlite import SqliteFileBackend
from storage_sqlite.errors import JournalError
from storage_sqlite.pager import Pager

DB = os.path.abspath("/faulty/app.db")
JOURNAL = DB + "-rjournal"
PS = 512

_KINDS = ("enospc", "eio", "short", "dead", "crash")
_POWER_CUT_SEEDS = range(8)


def _page(byte: int) -> bytes:
    return bytes([byte]) * PS


def _before_image() -> bytes:
    """A committed eight-page database (no SQLite header: raw pages)."""
    disk = FaultyDisk()
    with Pager.create(DB, page_size=PS, fs=disk) as pager:
        for i in range(1, 9):
            pager.allocate()
            pager.write(i, _page(i))
        pager.commit()
    return disk.snapshot(DB)


def _open(disk: FaultyDisk) -> Pager:
    """Open the raw (headerless) database at its 512-byte page size."""
    pager = Pager(DB, fs=disk)
    pager._open_file(page_size=PS)
    return pager


def _stage(pager: Pager) -> None:
    """Change three existing pages and append two new ones."""
    for n in (2, 4, 6):
        pager.write(n, _page(0xB0 + n))
    for _ in range(2):
        n = pager.allocate()
        pager.write(n, _page(0xC0 + n))


def _after_image() -> bytes:
    disk = FaultyDisk({DB: _before_image()})
    with _open(disk) as pager:
        _stage(pager)
        pager.commit()
    return disk.snapshot(DB)


def _commit_ops() -> list[tuple[str, str]]:
    disk = FaultyDisk({DB: _before_image()})
    with _open(disk) as pager:
        _stage(pager)
        pager.commit()
    return disk.trace


def _reopened(disk: FaultyDisk) -> bytes:
    """Restarted process: recover, and return the database bytes."""
    with _open(disk):
        pass
    assert JOURNAL not in disk.nodes, "hot journal left behind after recovery"
    return disk.snapshot(DB)


def _nth_main_write(n: int) -> int:
    """Operation number of the *n*-th write to the database file."""
    return [i for i, op in enumerate(_commit_ops()) if op == ("write", DB)][n]


# ------------------------------------------------------------------
# Disk full in the middle of a commit.
# ------------------------------------------------------------------


@parametrize("kind", ["enospc", "eio"])
def test_failed_apply_restores_the_database_at_once(kind: str) -> None:
    before = _before_image()
    disk = FaultyDisk({DB: before}, fault=kind, at=_nth_main_write(2))
    pager = _open(disk)
    _stage(pager)
    with raises(OSError):
        pager.commit()
    assert disk.snapshot(DB) == before
    assert JOURNAL not in disk.nodes
    pager.rollback()
    assert pager.read(2) == _page(2)
    pager.close()


def test_failed_commit_can_be_retried_once_space_returns() -> None:
    disk = FaultyDisk({DB: _before_image()}, fault="enospc", at=_nth_main_write(2))
    with _open(disk) as pager:
        _stage(pager)
        with raises(OSError):
            pager.commit()
        pager.commit()
    assert disk.snapshot(DB) == _after_image()


def test_later_commit_cannot_make_a_half_transaction_permanent() -> None:
    """The reported data-loss sequence: fail, roll back, commit again."""
    before = _before_image()
    disk = FaultyDisk({DB: before}, fault="enospc", at=_nth_main_write(2))
    with _open(disk) as pager:
        _stage(pager)
        with raises(OSError):
            pager.commit()
        pager.rollback()
        pager.write(8, pager.read(8))  # an unrelated, unchanged page
        pager.commit()
    assert disk.snapshot(DB) == before


def test_unrestorable_commit_poisons_the_pager_and_keeps_the_journal() -> None:
    before = _before_image()
    disk = FaultyDisk({DB: before}, fault="dead", at=_nth_main_write(2))
    pager = _open(disk)
    _stage(pager)
    with raises(OSError):
        pager.commit()
    assert disk.snapshot(DB) != before  # half applied, and we know it
    disk.fault = None
    disk.dead = False
    for use in (lambda: pager.read(1), pager.allocate, pager.commit):
        with raises(JournalError, match="recovery"):
            use()
    with raises(JournalError, match="recovery"):
        pager.write(8, _page(0))
    assert JOURNAL in disk.nodes
    pager.close()
    assert _reopened(disk) == before


def test_rollback_recovers_a_poisoned_pager_when_the_disk_returns() -> None:
    before = _before_image()
    disk = FaultyDisk({DB: before}, fault="dead", at=_nth_main_write(2))
    with _open(disk) as pager:
        _stage(pager)
        with raises(OSError):
            pager.commit()
        with raises(JournalError):
            pager.rollback()  # still broken: must not pretend
        disk.heal()
        pager.rollback()
        assert disk.snapshot(DB) == before
        assert pager.size_pages == 8
        _stage(pager)
        pager.commit()
    assert disk.snapshot(DB) == _after_image()


# ------------------------------------------------------------------
# The fault matrix: every operation of a commit x every kind of fault.
# ------------------------------------------------------------------


@parametrize("kind", _KINDS)
def test_fault_at_every_commit_step_is_all_or_nothing(kind: str) -> None:
    before, after = _before_image(), _after_image()
    steps = len(_commit_ops())
    assert steps > 10, "matrix would be vacuous"
    for at in range(steps):
        disk = FaultyDisk({DB: before}, fault=kind, at=at)
        pager = _open(disk)
        _stage(pager)
        committed = False
        try:
            pager.commit()
            committed = True
        except (OSError, Crash):
            pass
        assert disk.triggered, f"{kind}@{at}: fault never fired"

        restarts = [None]
        if kind == "crash":
            restarts += list(_POWER_CUT_SEEDS)
        for seed in restarts:
            state = _reopened(disk.restart(power_cut_seed=seed))
            label = f"{kind}@{at} seed={seed}"
            assert state in (before, after), f"{label}: mixed state"
            if committed:
                assert state == after, f"{label}: acknowledged commit lost"
        pager.close()


def test_acknowledged_commit_survives_any_power_cut() -> None:
    before, after = _before_image(), _after_image()
    disk = FaultyDisk({DB: before})
    with _open(disk) as pager:
        _stage(pager)
        pager.commit()
    for seed in range(64):
        assert _reopened(disk.restart(power_cut_seed=seed)) == after


def test_crash_during_recovery_can_be_recovered_again() -> None:
    before = _before_image()
    crashed = FaultyDisk({DB: before}, fault="crash", at=_nth_main_write(3))
    pager = _open(crashed)
    _stage(pager)
    with raises(Crash):
        pager.commit()
    hot = crashed.restart()
    probe = hot.restart()
    _reopened(probe)
    assert probe.ops > 2, "recovery did no work"
    for at in range(probe.ops):
        disk = hot.restart()
        disk.arm("crash", at)
        with raises(Crash):
            _open(disk)
        assert _reopened(disk.restart()) == before, f"recovery crash @{at}"


# ------------------------------------------------------------------
# The same promise through the backend, judged by the real sqlite3.
# ------------------------------------------------------------------

_COLS = [ColumnDef(name="a", type_name="TEXT")]


def _rows(image: bytes, tmp_path: Path) -> list[str]:
    """Let the reference implementation read the file."""
    path = tmp_path / "oracle.db"
    path.write_bytes(image)
    con = sqlite3.connect(path)
    try:
        assert con.execute("PRAGMA integrity_check").fetchone()[0] == "ok"
        return [r[0] for r in con.execute("SELECT a FROM t ORDER BY rowid")]
    finally:
        con.close()


def _seeded_backend(disk: FaultyDisk) -> SqliteFileBackend:
    backend = SqliteFileBackend(DB, fs=disk)
    handle = backend.begin_transaction()
    backend.create_table("t", _COLS, if_not_exists=False)
    for i in range(40):
        backend.insert("t", {"a": f"old{i:02}" + "x" * 500})
    backend.commit(handle)
    return backend


def _insert_more(backend: SqliteFileBackend) -> object:
    handle = backend.begin_transaction()
    for i in range(40):
        backend.insert("t", {"a": f"new{i:02}" + "y" * 500})
    return handle


def test_backend_disk_full_then_rollback_leaves_no_trace(tmp_path: Path) -> None:
    # Dry run: find the fourth write the commit makes to the database itself.
    dry = FaultyDisk()
    backend = _seeded_backend(dry)
    handle = _insert_more(backend)
    start = len(dry.trace)
    backend.commit(handle)
    backend.close()
    writes = [i for i, op in enumerate(dry.trace[start:]) if op == ("write", DB)]

    disk = FaultyDisk()
    backend = _seeded_backend(disk)
    old = _rows(disk.snapshot(DB), tmp_path)
    handle = _insert_more(backend)
    disk.arm("enospc", writes[3])
    with raises(OSError):
        backend.commit(handle)
    backend.rollback(handle)
    handle = backend.begin_transaction()
    backend.insert("t", {"a": "later"})
    backend.commit(handle)
    backend.close()
    assert _rows(disk.snapshot(DB), tmp_path) == [*old, "later"]


def test_interrupted_database_creation_can_be_opened_again(tmp_path: Path) -> None:
    dry = FaultyDisk()
    SqliteFileBackend(DB, fs=dry).close()
    for at in range(dry.ops):
        disk = FaultyDisk(fault="crash", at=at)
        with raises(Crash):
            SqliteFileBackend(DB, fs=disk)
        for seed in [None, *_POWER_CUT_SEEDS]:
            again = disk.restart(power_cut_seed=seed)
            backend = SqliteFileBackend(DB, fs=again)
            handle = backend.begin_transaction()
            backend.create_table("t", _COLS, if_not_exists=False)
            backend.commit(handle)
            backend.close()
            assert _rows(again.snapshot(DB), tmp_path) == []


@parametrize("kind", ["enospc", "eio", "dead"])
def test_disk_fault_during_creation_can_be_opened_again(kind: str) -> None:
    dry = FaultyDisk()
    SqliteFileBackend(DB, fs=dry).close()
    for at in range(dry.ops):
        disk = FaultyDisk(fault=kind, at=at)
        with raises(OSError):
            SqliteFileBackend(DB, fs=disk)
        disk.heal()
        SqliteFileBackend(DB, fs=disk).close()
        assert disk.snapshot(DB) == dry.snapshot(DB), f"{kind}@{at}"


def test_failed_drop_index_does_not_take_effect_later() -> None:
    disk = FaultyDisk()
    backend = _seeded_backend(disk)
    backend.create_index(IndexDef(name="i", table="t", columns=["a"]))
    disk.arm("eio")
    with raises(OSError):
        backend.drop_index("i")
    handle = backend.begin_transaction()
    backend.insert("t", {"a": "later"})
    backend.commit(handle)
    assert [index.name for index in backend.list_indexes("t")] == ["i"]
    backend.close()


# ------------------------------------------------------------------
# A damaged journal is refused or harmless, never silently applied.
# ------------------------------------------------------------------


def _hot(main_writes_done: int) -> dict[str, bytes]:
    """Files left by a crash during the given write to the database."""
    disk = FaultyDisk(
        {DB: _before_image()}, fault="crash", at=_nth_main_write(main_writes_done)
    )
    pager = _open(disk)
    _stage(pager)
    with raises(Crash):
        pager.commit()
    after_crash = disk.restart()
    return {path: after_crash.snapshot(path) for path in (DB, JOURNAL)}


def _refused_or_restored(files: dict[str, bytes], label: str) -> bool:
    """Recover from *files*; return True if recovery was refused."""
    disk = FaultyDisk(files)
    try:
        with _open(disk):
            pass
    except JournalError:
        assert disk.snapshot(DB) == files[DB], f"{label}: refused, yet wrote"
        assert disk.snapshot(JOURNAL) == files[JOURNAL], f"{label}: journal lost"
        return True
    assert disk.snapshot(DB) == _before_image(), f"{label}: silently corrupted"
    return False


@parametrize("main_writes_done", [0, 3])
def test_every_single_bit_flip_in_a_hot_journal(main_writes_done: int) -> None:
    files = _hot(main_writes_done)
    journal = files[JOURNAL]
    assert len(journal) > 3 * PS, "nothing to corrupt"
    refused = 0
    for bit in range(len(journal) * 8):
        damaged = bytearray(journal)
        damaged[bit // 8] ^= 1 << (bit % 8)
        refused += _refused_or_restored(
            {DB: files[DB], JOURNAL: bytes(damaged)}, f"bit {bit}"
        )
    assert refused > 0


def test_truncated_hot_journal_is_refused() -> None:
    files = _hot(3)
    journal = files[JOURNAL]
    # Shorter than a header is indistinguishable from a commit that never
    # began (SQLite treats it the same way), so start at a whole header.
    for length in range(28, len(journal), 13):
        assert _refused_or_restored(
            {DB: files[DB], JOURNAL: journal[:length]}, f"cut at {length}"
        )


def test_record_from_an_earlier_journal_is_refused() -> None:
    """Stale disk blocks resurfacing inside a journal must not replay."""
    earlier = _hot(3)[JOURNAL]
    disk = FaultyDisk({DB: _before_image()}, fault="crash", at=_nth_main_write(3))
    disk.random_counter = 1000
    pager = _open(disk)
    _stage(pager)
    with raises(Crash):
        pager.commit()
    files = disk.restart()
    journal = files.snapshot(JOURNAL)
    record = 4 + PS + 4
    spliced = journal[:28] + earlier[28 : 28 + record] + journal[28 + record :]
    assert spliced != journal
    assert _refused_or_restored(
        {DB: files.snapshot(DB), JOURNAL: spliced}, "splice"
    )


def test_torn_finalisation_of_the_journal_header_is_recoverable() -> None:
    """Power fails while the record count is being written: nothing was lost."""
    finalising_sync = [
        i for i, op in enumerate(_commit_ops()) if op == ("sync", JOURNAL)
    ][-1]
    crashed = FaultyDisk({DB: _before_image()}, fault="crash", at=finalising_sync)
    pager = _open(crashed)
    _stage(pager)
    with raises(Crash):
        pager.commit()
    finalised = {p: crashed.restart().snapshot(p) for p in (DB, JOURNAL)}
    assert finalised[DB] == _before_image()
    journal = bytearray(finalised[JOURNAL])
    journal[12:16] = b"\x00\x00\xff\xff"  # half sentinel, half real count
    disk = FaultyDisk({DB: finalised[DB], JOURNAL: bytes(journal)})
    assert _reopened(disk) == _before_image()


def test_zeroed_journal_header_is_ignored() -> None:
    """SQLite's rule: a journal whose header is all zeroes is not hot."""
    disk = FaultyDisk({DB: _before_image(), JOURNAL: bytes(4096)})
    assert _reopened(disk) == _before_image()


def test_old_unchecksummed_journal_is_refused() -> None:
    old = b"RJRNL\x00\x01\x00" + (512).to_bytes(4, "big") + bytes(3)
    old += b"\x01" + (8).to_bytes(4, "big")
    disk = FaultyDisk({DB: _before_image(), JOURNAL: old + bytes(4 + PS)})
    with raises(JournalError, match="magic"):
        _open(disk)
