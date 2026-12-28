"""Host-only delivery pilot. The caller supplies storage, session and time."""

import sqlite3
from contextlib import AbstractContextManager
from dataclasses import dataclass
from enum import StrEnum
from hashlib import sha256
from typing import Protocol
from zlib import crc32


class State(StrEnum):
    QUEUED = "queued"
    SENDING = "sending"
    HELD = "held"
    DELIVERED_TO_RAM = "delivered_to_ram"


class Reason(StrEnum):
    UNAVAILABLE = "unavailable"
    WRONG_TARGET = "wrong_target"
    UNKNOWN = "completion_unknown"
    BAD_RECEIPT = "bad_receipt"
    CORRUPT_ARTIFACT = "corrupt_artifact"


@dataclass(frozen=True)
class Target:
    unit: str
    profile: str


@dataclass(frozen=True)
class Program:
    job_id: str
    target: Target
    program_id: int
    module: bytes


@dataclass(frozen=True)
class Job:
    program: Program
    digest: bytes
    state: State
    retry_at: int = 0
    reason: Reason | None = None


@dataclass(frozen=True)
class Receipt:
    program_id: int
    length: int
    crc: int


class Unavailable(Exception):
    """No authorized session could be opened before any mutating request."""


class CompletionUnknown(Exception):
    """An upload may have changed the target before the response was lost."""


class LoadSession(Protocol):
    @property
    def peer(self) -> Target:
        """Identity bound to this session by the provider."""

    def load(self, program_id: int, module: bytes) -> Receipt:
        """Return success after the board confirms the entire RAM upload."""


class SessionProvider(Protocol):
    def open_for_load(self, target: Target) -> AbstractContextManager[LoadSession]:
        """Establish a target-scoped, authorized load session."""


class Outbox(Protocol):
    def enqueue(self, program: Program) -> Job: ...

    def head(self, unit: str) -> Job | None: ...

    def update(
        self, previous: Job, state: State, retry_at: int, reason: Reason | None
    ) -> bool:
        """Compare and swap the recorded state and retry deadline."""


class DeliveryQueue:
    def __init__(self, outbox: Outbox, retry_ms: int):
        if retry_ms <= 0:
            raise ValueError("retry interval must be positive")
        self._outbox = outbox
        self._retry_ms = retry_ms

    def enqueue(
        self, job_id: str, target: Target, program_id: int, module: bytes
    ) -> Job:
        module = bytes(module)
        if not job_id or not target.unit or not target.profile:
            raise ValueError("job and target identifiers must be nonempty")
        if not 0 <= program_id < 0xFFFF or not module.startswith(b"BVM1"):
            raise ValueError("expected a BVM1 module and a nonreserved program ID")
        return self._outbox.enqueue(Program(job_id, target, program_id, module))

    def deliver_once(self, unit: str, provider: SessionProvider, now_ms: int) -> None:
        job = self._outbox.head(unit)
        if job is None or job.state != State.QUEUED or job.retry_at > now_ms:
            return
        program = job.program
        if sha256(program.module).digest() != job.digest:
            self._outbox.update(job, State.HELD, 0, Reason.CORRUPT_ARTIFACT)
            return

        # Establish identity before any mutation. Claim the job durably before calling
        # load, so a competing worker or a restart cannot send the same bytes again.
        try:
            with provider.open_for_load(program.target) as session:
                if session.peer != program.target:
                    self._outbox.update(job, State.HELD, 0, Reason.WRONG_TARGET)
                    return
                if not self._outbox.update(job, State.SENDING, 0, None):
                    return
                self._finish(Job(program, job.digest, State.SENDING), session)
        except Unavailable:
            self._outbox.update(
                job, State.QUEUED, now_ms + self._retry_ms, Reason.UNAVAILABLE
            )

    def _finish(self, job: Job, session: LoadSession) -> None:
        program = job.program
        try:
            receipt = session.load(program.program_id, program.module)
        except (CompletionUnknown, Unavailable, OSError):
            self._outbox.update(job, State.HELD, 0, Reason.UNKNOWN)
            return
        expected = Receipt(
            program.program_id, len(program.module), crc32(program.module)
        )
        if receipt != expected:
            self._outbox.update(job, State.HELD, 0, Reason.BAD_RECEIPT)
            return
        self._outbox.update(job, State.DELIVERED_TO_RAM, 0, None)


class SqliteOutbox:
    """Durable adapter for a caller-owned local SQLite connection."""

    def __init__(self, db: sqlite3.Connection):
        self._db = db
        if db.execute("PRAGMA journal_mode = WAL").fetchone() != ("wal",):
            raise RuntimeError("the local outbox requires SQLite WAL support")
        db.execute("PRAGMA synchronous = FULL")
        with db:
            db.execute("""
                CREATE TABLE IF NOT EXISTS outbox (
                    seq INTEGER PRIMARY KEY,
                    job_id TEXT UNIQUE NOT NULL,
                    unit TEXT NOT NULL,
                    profile TEXT NOT NULL,
                    program_id INTEGER NOT NULL,
                    module BLOB NOT NULL,
                    digest BLOB NOT NULL,
                    state TEXT NOT NULL,
                    retry_at INTEGER NOT NULL,
                    reason TEXT
                )
            """)
            db.execute("CREATE INDEX IF NOT EXISTS outbox_unit ON outbox (unit, seq)")

    def enqueue(self, program: Program) -> Job:
        with self._db:
            self._db.execute(
                """
                INSERT INTO outbox
                    (job_id, unit, profile, program_id, module, digest, state, retry_at)
                VALUES (?, ?, ?, ?, ?, ?, ?, 0)
                ON CONFLICT (job_id) DO NOTHING
                """,
                (
                    program.job_id,
                    program.target.unit,
                    program.target.profile,
                    program.program_id,
                    program.module,
                    sha256(program.module).digest(),
                    State.QUEUED,
                ),
            )
            job = self.get(program.job_id)
            if job is None or job.program != program:
                raise ValueError("job ID already belongs to different input")
        return job

    def get(self, job_id: str) -> Job | None:
        return self._query("WHERE job_id = ?", (job_id,))

    def head(self, unit: str) -> Job | None:
        return self._query(
            "WHERE unit = ? AND state != ? ORDER BY seq LIMIT 1",
            (unit, State.DELIVERED_TO_RAM),
        )

    def update(
        self, previous: Job, state: State, retry_at: int, reason: Reason | None
    ) -> bool:
        with self._db:
            cursor = self._db.execute(
                """
                UPDATE outbox SET state = ?, retry_at = ?, reason = ?
                WHERE job_id = ? AND state = ? AND retry_at = ?
                """,
                (
                    state,
                    retry_at,
                    reason,
                    previous.program.job_id,
                    previous.state,
                    previous.retry_at,
                ),
            )
        return cursor.rowcount == 1

    def _query(self, clause: str, args: tuple[str, ...]) -> Job | None:
        row = self._db.execute(
            "SELECT job_id, unit, profile, program_id, module, digest, state, retry_at, reason "
            "FROM outbox " + clause,
            args,
        ).fetchone()
        if row is None:
            return None
        job_id, unit, profile, program_id, module, digest, state, retry_at, reason = row
        return Job(
            Program(job_id, Target(unit, profile), program_id, module),
            digest,
            State(state),
            retry_at,
            Reason(reason) if reason is not None else None,
        )
