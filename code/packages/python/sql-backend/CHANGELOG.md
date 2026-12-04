# Changelog

All notable changes to the `sql-backend` Python package are documented here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and
the project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

- Keep shared conformance helpers importable without pytest by using standard-library expected-exception assertions.
- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.22.0] - 2026-05-24

### Changed

- ``InMemoryBackend._check_unique`` now emits
  ``UNIQUE constraint failed: <table>.<col>`` for PRIMARY KEY
  uniqueness violations.  Previously emitted ``PRIMARY KEY
  constraint failed: …`` for the PK case, which sqlite3 never
  produces (PRIMARY KEY implies UNIQUE; SQLite reports both with
  the unified UNIQUE wording).
- ``ConstraintViolation`` docstring updated to reflect the unified
  wording and the addition of ``CHECK constraint failed:`` from
  sql-backend 0.21.

## [0.21.0] - 2026-05-24

### Added

- ``ColumnDef.check_expr_text: str`` — source-text rendering of the
  CHECK predicate, populated by the adapter and consumed by the VM
  so ``ConstraintViolation`` messages read
  ``CHECK constraint failed: <expr_text>`` (matches SQLite) instead
  of the older ``CHECK constraint failed: <table>.<col>``.  Defaults
  to ``""`` for back-compat with externally constructed ColumnDefs;
  the VM falls back to the older ``table.col`` form when the field
  is empty.  Non-comparing/non-hashing so existing equality
  semantics are unchanged.

## [0.20.0] - 2026-05-23

### Changed

- ``InMemoryBackend.insert`` now mutates the caller's input row
  dict in place to reflect auto-assigned (INTEGER PRIMARY KEY) and
  default-applied column values.  The hidden ``_ROWID_KEY`` stamp
  is excluded — the caller's dict represents user-visible columns
  only.  Required so the VM's ``LoadLastInsertedColumn`` path for
  ``INSERT … RETURNING`` observes the auto-assigned id instead of
  the NULL the caller originally passed in.

## [0.19.0] - 2026-05-23

### Added

- ``InMemoryBackend`` synthesizes ``sqlite_sequence`` (name, seq) on
  demand for AUTOINCREMENT tables.  Matches SQLite's lazy-
  materialization contract: querying ``sqlite_sequence`` on a fresh
  database (or one with no AUTOINCREMENT tables) raises
  ``TableNotFound``; once at least one AUTOINCREMENT table exists,
  the table appears with one row per AUTOINCREMENT table.
- The ``seq`` column reports the high-water rowid for each table
  (``_next_rowid - 1``).  Since the counter is never decremented,
  the value persists across DELETE operations — matching SQLite's
  "deleted rowids never reuse" guarantee.

### Changed

- ``create_table('sqlite_sequence', ...)``, ``drop_table('sqlite_sequence')``,
  and ``insert('sqlite_sequence', ...)`` raise ``ConstraintViolation`` with
  the same "reserved name" / "may not be modified" messages as the
  ``sqlite_master`` guards.

## [0.18.0] - 2026-05-23

### Added

- ``InMemoryBackend.insert`` now auto-assigns the next rowid to an
  ``INTEGER PRIMARY KEY`` column when the supplied value is ``None``
  or the column is missing from the input row — mirrors SQLite's
  "INTEGER PRIMARY KEY is an alias for rowid" semantics.  Unblocks
  ORM-style ``INSERT INTO t(name) VALUES ('alice')`` patterns that
  previously failed with a NOT NULL violation.
- When the user supplies an explicit integer id, ``_next_rowid``
  advances past it so a subsequent auto-assign doesn't collide
  (SQLite's ``_next_rowid = max(_next_rowid, supplied_id + 1)``).
- The hidden ``_ROWID_KEY`` stamp is now sourced from the IPK
  column's value when one exists, so ``SELECT rowid`` and ``SELECT
  id`` return identical results — required for SQLite compat.

### Changed

- ``_apply_defaults`` now builds the row dict in *column-declaration
  order* rather than caller-supplied order.  Previously a user
  insert that omitted a column (now common with IPK auto-assign)
  would yield a row dict ordered ``(supplied_cols, then_defaults)``,
  which surfaced as wrong-order ``SELECT *`` output.  Existing
  callers that supplied all columns are unaffected — only the
  iteration order of the returned dict changed.
- ``test_not_null_from_primary_key`` renamed to
  ``test_not_null_from_primary_key_text_type`` and changed to use a
  ``TEXT PRIMARY KEY`` column (which still violates NOT NULL on
  explicit NULL — only ``INTEGER PRIMARY KEY`` gets the rowid-alias
  exemption).  Added three new tests covering the new auto-assign
  paths.

## [0.17.0] - 2026-05-23

### Changed

- ``InMemoryBackend._synthesize_master_rows`` now assigns stable
  monotonic positive integers to the ``rootpage`` column for tables
  and indexes (matching SQLite's convention that ``rootpage > 0``
  means the object exists in the b-tree).  Triggers continue to get
  ``rootpage = 0`` since they're not b-tree objects.  Page numbers
  are assigned in iteration order at synthesis time and are not
  stable across schema mutations (matches SQLite's documented
  behaviour for fresh databases).

## [0.16.0] - 2026-05-23

### Added

- ``InMemoryBackend`` now synthesizes ``sqlite_master`` (and its alias
  ``sqlite_schema``) on demand from current schema state.  The
  synthesized table exposes the canonical five-column SQLite layout
  (``type``, ``name``, ``tbl_name``, ``rootpage``, ``sql``) with one row
  per user table, user-created index, and trigger.  ORMs and migration
  tools that query ``SELECT name FROM sqlite_master WHERE type='table'``
  now get correct results against ``:memory:`` databases.
- ``rootpage`` is always 0 (the on-disk page-number concept is
  meaningless for the in-memory backend).  Auto-generated indexes
  (``sqlite_autoindex_*``) get ``NULL`` in the ``sql`` column, matching
  real SQLite.

### Changed

- ``create_table('sqlite_master', ...)`` and the same for
  ``sqlite_schema`` raise ``ConstraintViolation`` with the message
  ``object name reserved for internal use``.  ``insert``,
  ``drop_table``, and similar mutations also raise — the table is
  read-only.
- ``tables()`` listing continues to return *user* tables only;
  ``sqlite_master`` is visible by name but not in the listing (matches
  SQLite's ``.tables`` shell command).

## [0.15.0] - 2026-05-23

### Added

- ``Backend.create_table`` now takes a keyword-only ``strict: bool = False``
  parameter mirroring SQLite's ``CREATE TABLE ... STRICT`` trailing option.
  When ``strict=True``:
  * Every column's declared type must be one of ``INT``, ``INTEGER``,
    ``REAL``, ``TEXT``, ``BLOB``, or ``ANY`` (case-insensitive).  Anything
    else raises ``ConstraintViolation`` at CREATE TABLE time with the
    SQLite-compatible message ``unknown datatype for t.col: "XYZ"``.
  * Subsequent ``insert`` / ``update`` calls validate each value against
    the column's declared type, applying SQLite-style lossless coercion:
    INT ↔ TEXT (decimal), whole REAL → INT, numeric TEXT → REAL, INT → REAL
    (promotion).  Pinned against ``sqlite3`` 3.50 via oracle tests.
    ``NULL`` is always permitted unless the column is ``NOT NULL``
    (enforced separately).  Mismatches raise ``ConstraintViolation`` with
    the SQLite-compatible message ``cannot store TYPE value in TYPE column
    t.col`` (value labels use ``INT``, column labels use the declared
    name).
- ``InMemoryBackend._Table`` gains a ``strict: bool`` flag; ``ANY``
  columns inside a STRICT table opt back into lenient typing.

### Changed

- ``Backend.create_table`` signature widened with a default-False kwarg;
  all existing call sites remain valid.  ``SqliteFileBackend.create_table``
  accepts the flag for interface conformance but does not yet enforce
  strict typing on disk — documented as a known limitation.

## [0.14.0] - 2026-05-23

### Added

- ``Backend.rename_table(old_name, new_name)``,
  ``Backend.rename_column(table, old, new)``, and
  ``Backend.drop_column(table, column)`` — three new abstract methods
  on the Backend interface to support the SQLite-3.25+ /
  3.35+ ALTER TABLE forms.  Each has a default implementation that
  raises ``NotImplementedError`` so existing backends that don't
  implement them still compile.
- ``InMemoryBackend`` implements all three.  Rename operations
  rewrite any indexes that referenced the old table or column name.
  ``drop_column`` rejects: PRIMARY KEY columns, the only column of a
  table, and columns referenced by an index — matching SQLite's
  restrictions.

## [0.13.0] - 2026-05-23

### Added

- ``ColumnDef.collation: str | None`` field — carries the column's
  declared ``COLLATE name`` from ``CREATE TABLE``.  Stored upper-cased
  (or ``None`` for BINARY / unspecified).  Used by the planner to set
  the default sort collation when an ``ORDER BY`` references the
  column without an explicit ``COLLATE`` override.
- ``SchemaProvider.column_collation(table, column)`` — optional
  method returning the declared collation for a column, or ``None``.
  Default implementation returns ``None``; the ``_BackendSchemaProvider``
  override reads the underlying ``ColumnDef.collation`` field, so
  any Backend wired through ``backend_as_schema_provider`` advertises
  its column-level collations to the planner automatically.

## [0.12.0] - 2026-05-12

### Added

- **Stable rowid support in `InMemoryBackend`** — every inserted row is now
  stamped with a monotonically-increasing, 1-based integer rowid stored under
  the hidden `"\x00rowid"` key inside the row dict.  The counter (`_next_rowid`
  on `_Table`) is never decremented on DELETE, matching SQLite's stability
  guarantee: surviving rows always keep their original rowid.

- **`_ROWID_KEY` constant** (`in_memory.py`) — `"\x00rowid"` exported as a
  module-level constant so that other layers can reference the hidden-key
  convention without hard-coding strings.

- **`ListRowIterator.rowid()` method** (`row.py`) — returns the stable integer
  rowid of the last row yielded by `next()`.  Reads the hidden `"\x00rowid"`
  field from the backing list entry at `_idx - 1`.  Returns `None` before the
  first `next()` call or after the iterator is exhausted.

- **`ListCursor.rowid()` method** (`row.py`) — same semantics as
  `ListRowIterator.rowid()`, but reads from `_current` (the most recent row
  advanced to by `next()`) so that positioned DML can query row identity.

### Changed

- **Hidden-key filtering in `ListRowIterator.next()` and `ListCursor.next()` /
  `current_row()`** — returned row dicts now exclude every key whose name starts
  with `"\x00"`.  This ensures internal metadata (the `"\x00rowid"` stamp and
  any future hidden fields) never leaks into user-visible query results.

- **`InMemoryBackend.insert()` stamps the rowid** immediately after constraint
  checks pass and before appending the row to `_Table.rows`.

- **`InMemoryBackend.from_tables()` assigns rowids** to rows provided in the
  constructor, assigning rowid 1, 2, 3 … in order.

- **`_check_unknown_columns` skips `_ROWID_KEY`** so the hidden stamp field is
  never mistaken for a user-declared column.

## [0.11.0] - 2026-04-28

### Added

- **`InMemoryBackend.get_user_version` / `set_user_version` /
  `get_schema_version`** — three new methods exposing the SQLite header
  fields used by `PRAGMA user_version` / `PRAGMA schema_version`.
  - `_user_version`: a `u32` opaque to the engine (defaults to 0).
  - `_schema_version`: a counter the backend bumps automatically on every
    successful `create_table` / `drop_table` / `create_index` / `drop_index`.
  - `set_user_version` validates `0 ≤ v ≤ 2³² − 1` and raises
    `ValueError` otherwise.

## [0.10.0] - 2026-04-28

### Added

- **`ColumnDef.autoincrement`** — new boolean field, defaults to `False`.
  Set on a column declared `INTEGER PRIMARY KEY AUTOINCREMENT` to request
  monotonic rowid assignment (no reuse of deleted rowids).  The
  constraint is enforced by `storage-sqlite` 0.17+ via the
  `sqlite_sequence` table; in-memory backends may treat it as a hint.

## [0.9.0] - 2026-04-28

### Added

- **BLOB type support** — `SqlValue` union extended to include `bytes`.
  `sql_type_name()` returns `"BLOB"` for byte values. `is_sql_value()`
  accepts `bytes`.

## [0.8.0] - 2026-04-28

### Added — Phase 9: SQL Triggers

- **`TriggerDef` dataclass** (`schema.py`) — stores `name`, `table`, `timing`
  (`"BEFORE"` | `"AFTER"`), `event` (`"INSERT"` | `"UPDATE"` | `"DELETE"`),
  and `body` (raw body SQL string).
- **`TriggerAlreadyExists` / `TriggerNotFound`** (`errors.py`) — typed error
  classes for trigger DDL failures; exported from `sql_backend.__init__`.
- **`Backend.create_trigger` / `drop_trigger` / `list_triggers`** — non-
  abstract default implementations (raise `Unsupported` / return `[]`) so
  existing backend subclasses continue to work without changes.
- **`InMemoryBackend` trigger storage** — `_triggers` (name → `TriggerDef`)
  and `_triggers_by_table` (table → ordered list) keep triggers in creation
  order; `list_triggers(table)` is O(1) lookup.

## [0.7.0] - 2026-04-27

### Added — Phase 7: SAVEPOINT / RELEASE / ROLLBACK TO

- **`Backend.create_savepoint(name)`** — non-abstract method; default raises
  `Unsupported("savepoints")`.  Override in backends that support partial rollback.
- **`Backend.release_savepoint(name)`** — removes the named savepoint (and
  all savepoints after it) without changing the current data state.
- **`Backend.rollback_to_savepoint(name)`** — restores data to the snapshot
  taken at the named savepoint, but keeps the savepoint alive so it can be
  re-used.
- **`InMemoryBackend._savepoint_stack`** — `list[tuple[str, tables_snap, indexes_snap]]`
  tracking all active savepoints.  `create_savepoint` pushes a deep-copy;
  `release_savepoint` pops; `rollback_to_savepoint` restores and trims.
  Implicitly begins a transaction if one is not already active.

## [0.6.0] - 2026-04-27

### Added — Phase 4b: FOREIGN KEY constraints

- **`ColumnDef.foreign_key: object`** — optional `(ref_table, ref_col_or_None)`
  tuple typed as `object` to avoid circular import.  `compare=False, hash=False`
  preserves existing equality/hash behaviour.  `None` ref_col means "reference
  the parent's PRIMARY KEY".

## [0.5.0] - 2026-04-27

### Added — Phase 4a: CHECK constraints

- **`ColumnDef.check_expr: object`** — new optional field on the backend `ColumnDef`,
  typed as `object` to avoid a circular import with the planner's `Expr` hierarchy.
  `compare=False, hash=False` so existing equality and hash behaviour is unaffected.
  Carries the planner expression tree from the adapter layer through to codegen.

## [0.4.0] - 2026-04-27

### Added
- `ColumnAlreadyExists` error class — raised by `add_column` when the target column already exists.
- `Backend.add_column(table, column)` — new abstract method for ALTER TABLE ADD COLUMN support.
- `InMemoryBackend.add_column` — appends column to table schema and backfills existing rows with NULL.

## [0.3.0] - 2026-04-21

### Added

- **`current_transaction()` method on `Backend` ABC** — non-abstract default
  method that returns `None` for stateless backends.  Added so the VM can
  discover an already-open transaction handle when a fresh `_VmState` is
  created for a `COMMIT` or `ROLLBACK` that follows a `BEGIN` issued in an
  earlier `execute()` call.

- **`InMemoryBackend.current_transaction()`** — overrides the default to return
  `TransactionHandle(self._active_handle)` whenever a transaction is currently
  open, or `None` otherwise.  Makes multi-call transaction sequences (separate
  `execute()` calls for BEGIN, DML, COMMIT) transparent to the VM.

## [0.2.0] - 2026-04-20

### Added

- **Phase IX-2: index interface** — four new abstract methods on `Backend`:
  - `create_index(index: IndexDef) → None` — registers a named index on one or
    more columns of an existing table.  Raises `IndexAlreadyExists` on a
    duplicate name, `TableNotFound` for an unknown table, `ColumnNotFound` for
    an unknown column.
  - `drop_index(name, *, if_exists=False) → None` — removes a registered index.
    Raises `IndexNotFound` unless `if_exists=True`.
  - `list_indexes(table=None) → list[IndexDef]` — returns all registered
    `IndexDef` objects; when `table` is given, filters to that table only.
  - `scan_index(index_name, lo, hi, *, lo_inclusive, hi_inclusive) → Iterator[int]`
    — yields rowids in ascending key order within the given key-range bounds.
    Both `lo` and `hi` are `list[SqlValue] | None`; `None` means unbounded.
    Raises `IndexNotFound` for an unknown index name.
- **`IndexDef` dataclass** (`sql_backend.index`, re-exported from the root):
  - Fields: `name: str`, `table: str`, `columns: list[str]` (default `[]`),
    `unique: bool` (default `False`), `auto: bool` (default `False`).
  - The `auto` flag marks indexes created automatically by the advisor layer
    rather than explicitly by the user.
- **`IndexAlreadyExists` / `IndexNotFound`** — two new `BackendError` dataclass
  subclasses in `sql_backend.errors`:
  - `IndexAlreadyExists(index: str)` — `str()` → `"index already exists: '<name>'"`.
  - `IndexNotFound(index: str)` — `str()` → `"index not found: '<name>'"`.
  Both support equality comparison (same `index` value ↔ equal instances).
- **`InMemoryBackend`** fully implements all four index methods:
  - `_indexes: dict[str, IndexDef]` stores index definitions (B-tree is not
    materialised — `scan_index` does a linear scan so unit tests stay fast).
  - `scan_index` uses `_sql_sort_key(v)` for SQLite BINARY collation ordering:
    `NULL → (0, b"")`, `int/float → (1, v)`, `str → (2, v.encode())`,
    `bytes → (3, bytes(v))`. Guarantees NULL sorts before all other types.
  - Index snapshots included in `begin_transaction` / `rollback` so that
    `create_index` and `drop_index` are fully rolled back on abort.
- All new symbols exported from `sql_backend.__init__`:
  `IndexDef`, `IndexAlreadyExists`, `IndexNotFound`.

### Tests

- `tests/test_index_interface.py` — 46 new tests covering:
  - `IndexDef` construction, defaults, equality, flag preservation
  - `IndexAlreadyExists` / `IndexNotFound` error hierarchy and string formatting
  - `create_index` success, duplicate, bad table, bad column
  - `drop_index` success, missing, `if_exists` guard, double-drop
  - `list_indexes` all-tables and filtered views, creation-order preservation
  - `scan_index` full scan, NULL-sorts-first, equality lookup, range scan,
    exclusive lo/hi bounds, unbounded lo, ascending order, text ordering
  - Transaction rollback of `create_index` / `drop_index`; commit persistence
- Overall package coverage: **99.26%** (132 tests total).

## [0.1.0] - 2026-04-19

### Added

- Initial release. Pluggable data-source interface for the SQL query pipeline.
- `Backend` abstract base class with full read / write / DDL / transaction surface.
- Supporting value model: `SqlValue` (None | int | float | str | bool) plus
  `sql_type_name` / `is_sql_value` helpers.
- Supporting data model: `Row`, `RowIterator` protocol, `Cursor` protocol, and
  the `ListRowIterator` / `ListCursor` reference implementations.
- Schema model: `ColumnDef` with NOT NULL / UNIQUE / PRIMARY KEY flags plus
  `NO_DEFAULT` sentinel distinguishing "no default" from "default NULL".
- Error hierarchy: `BackendError` with six dataclass subclasses
  (`TableNotFound`, `TableAlreadyExists`, `ColumnNotFound`,
  `ConstraintViolation`, `Unsupported`, `Internal`).
- `SchemaProvider` minimal interface and `backend_as_schema_provider` adapter
  for use by the planner.
- `InMemoryBackend` reference implementation:
  - `from_tables` fixture helper for preloading schema and rows.
  - Constraint enforcement on insert and update (NOT NULL / UNIQUE /
    PRIMARY KEY implies NOT NULL + UNIQUE).
  - Default-value application for omitted columns.
  - Snapshot-and-restore transactions with stale-handle rejection.
  - Positioned UPDATE / DELETE via `ListCursor`.
- Shared conformance suite (`run_required`, `run_read_write`, `run_ddl`,
  `run_transaction`) plus `make_in_memory_users` golden fixture so every
  future backend is measured the same way.
- Unit tests covering values, errors, schema, iteration, InMemoryBackend,
  and the conformance suite itself.

