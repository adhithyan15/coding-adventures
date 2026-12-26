# DB33 — A layered embedded SQL engine in Rust

Status: **spec, no code yet**. Parent: [DB00](DB00-database-backlog.md)
(roadmap issues #20838, #20845). Finishes #13945. Covers the Rust side of
**DB31** (SQL front end) and **DB33** (embedded profile: pager, rollback
journal, later WAL), and is the Rust subject of the **DB-A05** audit.

The Go reference keeps its own DB packages; nothing here changes a
`go/storage-*` package. Words such as *visible*, *durable* and *flush* mean what
[DB06b2a](DB06b2a-block-device-contract.md) says they mean.

## 1. What we are building, and in what order of importance

A database is a tower of translations. At the top, text; at the bottom, bytes
on a medium that loses power, runs out of space and sometimes lies.

This spec has two goals, and the first outranks the second.

1. **A set of parts.** Every floor of the tower is a separate crate behind a
   narrow interface, so it can be replaced without the floors above or below
   noticing. A later engine (a Postgres-style heap with a write-ahead log, or
   an ISAM-era engine) reuses most of them.
2. **One first assembly: the SQLite profile.** A *profile* is a choice of
   codecs and policies plugged into those parts. The SQLite profile reads and
   writes files that real SQLite opens, including its rollback journal and its
   file locks. It is the first profile, **not** the architecture.

A rule that follows: a type, trait or crate *above the profile line* must not
mention SQLite's page layout, journal, lock bytes, rowid or type system. If a
second engine would have to imitate SQLite to use a part, the part is wrong.

## 2. The layers

The split of the original mini-sqlite (Python reference, ported to several
languages) is kept: **lexer → parser → planner → optimizer → codegen → VM →
backend**. This spec names each boundary and continues the split downwards,
where the original had one storage package.

```text
   SQL text
      │
  [ sql-lexer ]     ── B1  tokens
  [ sql-parser ]    ── B2  syntax tree
  [ sql-planner ]   ── B3  logical plan        ◄── CatalogView (read schema)
  [ sql-optimizer ] ── B4  optimized plan
  [ sql-codegen ]   ── B5  program
  [ sql-vm ]        ── B6  RELATION PORT  (today: `Backend`)
══════╪════════════════════ engine line: above is "SQL", below is "storage"
  [ relation engine ]   catalog, constraints, index upkeep
      │             ── B7  ACCESS METHOD PORT   what stores and anchors rows
  [ b-tree | heap | isam | hash ]      ◄── B8  codecs: record, key order, node layout
      │             ── B9  PAGE STORE PORT      transactions over numbered pages
  [ pager: cache, savepoints ]         ◄── B11 page seal (checksums)
      │             ── B10 ATOMICITY PORT       rollback journal | WAL | shadow
      │             ── B12 VFS PORT             files by role, bytes, sync, range locks
  [ memory | crash disk | std files ]
      │             ── B13 MEDIUM               RAM, a host file system, a block device
```

| Boundary | What crosses it | Owner crate | Who may depend on it |
|---|---|---|---|
| B1 tokens | `Token` stream with positions | `sql-lexer` | parser |
| B2 syntax | syntax tree | `sql-parser` | planner |
| B3 logical | `LogicalPlan`, `PlanError` | `sql-planner` | optimizer |
| B4 optimized | `OptimizedPlan` | `sql-optimizer` | codegen |
| B5 program | `Program` of instructions | `sql-codegen` | VM |
| B6 relation | tables, rows, row ids, scans, transaction scopes | `sql-backend` | VM, planner (catalog half) |
| B7 access | ordered or unordered collections of byte records | `db-access` (new) | relation engines |
| B8 codecs | value and node encodings, comparison | profile (`sqlite-file`) | access methods, relation engine |
| B9 page store | fixed-size pages, transactions, savepoints | `db-pagestore` (new) | access methods |
| B10 atomicity | before and after images, commit, recovery | `db-journal` (new) | pager only |
| B11 page seal | seal and verify one page | `db-pagestore` | pager, atomicity |
| B12 VFS | roles, positional I/O, sync, range locks | `db-vfs` (new) | pager, atomicity |
| B13 medium | host specific | adapters | VFS implementations only |

`db-vfs` is the port that early notes called `sqlite-vfs`; it is named without
"sqlite" because nothing in it is SQLite-specific.

The front end is shared, but not fixed. A second SQL dialect supplies its own
grammar files (`code/grammars/sql/…`) and, where meaning differs (affinity,
NULL ordering, implicit row ids), a `Dialect` value injected into planner and
VM. Parsers are generated from grammar files, never hand written.

### 2.1 Gaps between today's crates and this picture

Each is work for a milestone in §14.

- `sql-planner` calls the parser itself (`plan_sql`). The composition must
  accept a parser as a parameter and hand the planner a B2 tree.
- The stages are free functions. Each gets a one-method trait (`Lex`, `Parse`,
  `Plan`, `Optimize`, `Generate`, `Execute`), so a stage can be swapped or
  wrapped in a fault injector.
- `Backend` rows are string-keyed maps, row ids are `usize`, and the VM
  buffers a whole table when it opens a scan.
- `storage-sqlite` holds the whole file in memory, and `mini-sqlite` reads it
  with `std::fs`. `sql-vm` reads the system clock.

## 3. Ports

Sketches, not final signatures. All ports return typed errors, never panic on
input, and are object safe. Implementations arrive by constructor parameter;
no reusable crate builds a concrete backend or reads an ambient service.

Errors travel up into logs, so **error messages MUST carry only codes, page
numbers and role names** (other plain numbers, such as a source offset, count
as codes): no row values, no SQL text, no page bytes, and no text read from a
file. This binds every port and every wrapper around one.

### 3.1 B6: the relation port

The `Backend` trait **may break**. The revised contract:

```rust
pub struct RowId(Vec<u8>);          // opaque: a rowid, a (page, slot) pair, a key
pub trait RowCursor {               // lazy; holds at most bounded memory
    fn next(&mut self) -> Result<Option<(RowId, Vec<SqlValue>)>, BackendError>;
}
pub trait Relations {
    fn tables(&self) -> Result<Vec<String>, BackendError>;
    fn describe(&self, table: &str) -> Result<TableDesc, BackendError>;
    fn scan(&self, table: &str, range: &KeyRange, via: Path) -> Result<Box<dyn RowCursor>, BackendError>;
    fn insert(&mut self, table: &str, row: Vec<SqlValue>) -> Result<RowId, BackendError>;
    fn update(&mut self, table: &str, id: &RowId, row: Vec<SqlValue>) -> Result<(), BackendError>;
    fn delete(&mut self, table: &str, id: &RowId) -> Result<(), BackendError>;
    fn schema(&mut self, change: SchemaChange) -> Result<(), BackendError>;
    fn begin(&mut self) -> Result<(), BackendError>;
    fn savepoint(&mut self) -> Result<Scope, BackendError>;
    fn release(&mut self, s: Scope) -> Result<(), BackendError>;
    fn rollback_to(&mut self, s: Scope) -> Result<(), BackendError>;
    fn commit(&mut self) -> Result<(), BackendError>;
    fn rollback(&mut self) -> Result<(), BackendError>;
}
```

The VM wraps **every statement** that writes in a scope. A cursor over a table
being modified keeps the semantics the dialect promises (the VM collects row
ids first, under a resource limit).

### 3.2 B7: the access method port

What stores rows and what anchors them.

```rust
pub trait RecordStore {             // rows anchored by an id: table b-tree, heap
    fn insert(&mut self, rec: &[u8], hint: Option<&[u8]>) -> Result<RowId, AccessError>;
    fn get(&self, id: &RowId) -> Result<Option<Vec<u8>>, AccessError>;
    fn replace(&mut self, id: &RowId, rec: &[u8]) -> Result<RowId, AccessError>;
    fn remove(&mut self, id: &RowId) -> Result<(), AccessError>;
    fn scan(&self, from: Option<&RowId>) -> Result<Box<dyn EntryCursor>, AccessError>;
}
pub trait OrderedIndex {            // key -> payload: b-tree, ISAM, skip list
    fn put(&mut self, key: &[u8], payload: &[u8]) -> Result<(), AccessError>;
    fn delete(&mut self, key: &[u8]) -> Result<bool, AccessError>;
    fn range(&self, range: &KeyRange, dir: Direction) -> Result<Box<dyn EntryCursor>, AccessError>;
}
```

Key order comes from an injected comparator (B8), so collation is not baked
into a tree. An access method sees pages only through B9 and knows nothing of
journals, files or SQL. `b-tree` and `b-plus-tree` (in memory) serve as
ordered-map oracles; they are not the paged tree.

### 3.3 B9, B10, B11: pages, atomicity, seals

```rust
pub trait PageStore {
    fn usable_size(&self) -> u32;
    fn begin_read(&mut self) -> Result<(), PageError>;
    fn begin_write(&mut self) -> Result<(), PageError>;
    fn read(&mut self, page: PageNo) -> Result<PageRef, PageError>;
    fn write(&mut self, page: PageNo) -> Result<PageMut, PageError>;
    fn allocate(&mut self) -> Result<PageNo, PageError>;
    fn free(&mut self, page: PageNo) -> Result<(), PageError>;
    fn savepoint(&mut self) -> Result<Scope, PageError>;   // + release, rollback_to
    fn commit(&mut self) -> Result<(), PageError>;
    fn rollback(&mut self) -> Result<(), PageError>;
}

pub trait Atomicity {
    fn recover(&mut self, main: &mut dyn VfsFile) -> Result<Recovery, TxnError>;  // says what happened, §6.5
    fn current(&mut self, page: PageNo) -> Option<PageImage>;  // newest committed copy (WAL); journals: None
    fn before_change(&mut self, page: PageNo, old: &[u8]) -> Result<(), TxnError>;
    fn spill(&mut self, main: &mut dyn VfsFile, dirty: &mut dyn DirtyPages) -> Result<(), TxnError>;
    fn commit(&mut self, main: &mut dyn VfsFile, dirty: &mut dyn DirtyPages) -> Result<(), TxnError>;
    fn rollback(&mut self, main: &mut dyn VfsFile) -> Result<(), TxnError>;
}

pub trait PageSeal {
    fn seal(&self, page: &mut [u8]);
    fn verify(&self, page: &[u8]) -> Result<(), Damaged>;
}
```

A rollback journal saves *old* images and writes the database in place; a
write-ahead log saves *new* images and copies them back later. Both fit
`Atomicity`, and the pager cannot tell which it holds. The allocation policy
behind `allocate`/`free` (SQLite's freelist, a free-space map) is a codec the
profile supplies. Cache size is a fixed limit given at construction.

### 3.4 B12: the VFS port

```rust
pub enum FileRole { Main, Journal, Wal }         // never a path or a name
pub trait Vfs {
    fn open(&mut self, role: FileRole, mode: OpenMode) -> Result<Box<dyn VfsFile>, VfsError>;
    fn exists(&mut self, role: FileRole) -> Result<bool, VfsError>;
    fn delete(&mut self, role: FileRole) -> Result<(), VfsError>;
    fn sync_namespace(&mut self) -> Result<(), VfsError>;   // makes create and delete durable
}
pub trait VfsFile {
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, VfsError>;  // may be short
    fn write_at(&mut self, offset: u64, data: &[u8]) -> Result<(), VfsError>;       // all or error
    fn set_len(&mut self, len: u64) -> Result<(), VfsError>;
    fn len(&mut self) -> Result<u64, VfsError>;
    fn sync(&mut self) -> Result<(), VfsError>;
    fn try_lock(&mut self, range: ByteRange, kind: LockKind) -> Result<bool, VfsError>;
    fn unlock(&mut self, range: ByteRange) -> Result<(), VfsError>;
    fn is_locked_by_other(&mut self, range: ByteRange) -> Result<bool, VfsError>;
    fn sector_size(&self) -> u32;                                                   // 32..=65536
}
pub enum VfsError { NotFound, Exists, NoSpace, Io(i64), Denied, Unsupported, TooLarge }
```

One `Vfs` value **is** one database: its authority covers that main file and
its sidecars and nothing else. Core code cannot name another file. A name read
from file contents (a super-journal name, say) is **never** used as a path,
under any recovery policy or checksum mode: it is not opened, probed, synced or
deleted.

### 3.5 Clocks and randomness

| Need | Injected as | Rule |
|---|---|---|
| busy timeout, retry pacing | `mono_clock::{MonoClock, Pacer, Wait}` (DIO01) | never persisted; every wait has a deadline and a retry cap |
| SQL `now` | `wall_clock::Clock` | read once per statement; never affects durability |
| journal nonce | a one-method `NonceSource` | tests pass a seeded one |

## 4. Fakes, faults and conformance suites

**Every boundary has three things:** the port, a *conformance suite* (a
function taking an implementation, run by real and fake alike), and a
*fault-injecting implementation* that wraps or replaces the real one.
Faults are scheduled only by `fault_plan::FaultPlan<Op, Effect>` (DIO00).
`fault-plan` and `mono-clock` are used as published crates, not copied.

| Boundary | Fake | Injected effects |
|---|---|---|
| B1–B5 stages | `Faulty<Stage>` wrapper | typed stage error, resource limit exceeded, cancellation |
| B6 relations | `FaultyRelations` over an in-memory engine | error on the n-th call of each method, busy, full, corrupt, unknown commit outcome |
| B7 access | `FaultyStore` over an in-memory ordered map | error mid-scan, split failure, full |
| B8 codecs | hostile byte corpus, failing comparator wrapper | truncated, oversized, cyclic, wrong tag |
| B9 pages | `FaultyPageStore` over memory pages | read/write/allocate errors, damaged page, commit unknown |
| B10 atomicity | `FaultyAtomicity`; plus a no-op one as negative control | failure at each method |
| B11 seal | rejecting seal | verification failure on a chosen page |
| B12/B13 | `MemoryVfs`, `CrashDisk` | below |

The rule for every injected fault has three parts: **inject it, assert it is
handled (a typed error, no panic, invariants intact), assert recovery** (the
same operation succeeds once the fault clears) **or a visible, sticky
failure**. A stage error must reach the caller unchanged in kind, with no
partial effect below B6.

A wrong layer must be caught by the layer's suite, not by luck: each suite
ships with at least one deliberately broken implementation it must reject.

### 4.1 `CrashDisk`

A simulated disk that keeps two images of each file: *visible* (what reads
return) and *durable* (what survives). `sync` moves visible to durable. A crash
throws away the fake's handles and builds the next image as: durable bytes,
plus **any subset, in any order,** of the unsynced writes, chosen by seed or by
exhaustive enumeration. The namespace (create, delete, length) is modelled the
same way and made durable by `sync_namespace`.

| Disk model | Effect |
|---|---|
| lost writes | unsynced writes vanish |
| reordering | a later unsynced write survives an earlier one |
| torn write | a prefix of sectors, or of bytes inside a sector, survives; the rest is old or garbage (two named modes) |
| lying sync | `sync` reports success and does nothing |
| failed sync | error; the fake may drop the dirty data, as real kernels do |
| short read, short transfer | fewer bytes than asked |
| I/O error | on any call, once or forever |
| disk full | after a byte budget; restorable |
| bit flip | in durable bytes, at a chosen role and offset |
| lock contention | a second simulated client holds a range; releases, or dies holding it |

It has two plans: `FaultPlan<VfsOp, VfsEffect>` for operation faults, and
`FaultPlan<(), Crash>` consulted on **every** call, so a test runs a scenario
once, reads `calls()`, then reruns it with `queue_after((), i, Crash)` for
every `i`. The clock faults (jump, stall) come from the simulated clocks.
The same seed always gives the same trace. The fake's own semantics have tests:
a simulator that never loses anything would make every other test vacuous.

## 5. Invariants

Each gets a test and a named mutant that the test must catch.

| Id | Invariant | Mutant |
|---|---|---|
| I1 atomicity | after any crash and recovery under `Strict`, the database equals the state before the transaction or after it, or the open is refused with the journal kept (§6.5 lists when) | delete journal before database sync |
| I2 durability | a commit that returned `Ok` survives any later crash on honest media | skip `sync_namespace` after delete |
| I3 order | no byte of the main file changes before the images that undo it are durable | write page before journal sync |
| I4 hot recovery | no read is served while a hot journal is unapplied | skip the hot check |
| I5 recovery is repeatable | crashing during recovery any number of times reaches the same state | delete journal before database sync in recovery |
| I6 never destroy evidence | a journal that could still be needed is never truncated, overwritten or deleted; without the whole magic, "not needed" must be proved (§6.5) | create journal with truncate before the hot check |
| I7 statement atomicity | a failed statement changes nothing | no statement scope |
| I8 scope exactness | `rollback_to(s)` undoes exactly the work since `s` | roll back the whole transaction |
| I9 isolation (v1) | while one writer is active no other client reads uncommitted bytes | write under RESERVED |
| I10 no silent corruption | under `Require`, a damaged page yields `Corrupt`, never rows, and no damage to the file turns verification off | verify only page 1 |
| I11 fail closed | an unsupported file feature, journal, statement or clause is refused before any effect | parse the first statement, ignore the rest |
| I12 bounded | memory, recursion and work have limits that yield `ResourceLimit`, not an abort | unbounded expression chain |
| I13 honest state | after an outcome that cannot be known (failed sync, failed undo) the connection refuses all work until reopened and recovered | retry the sync |
| I14 names tell the truth | a file under a SQLite sidecar name is in SQLite's format | private journal format |
| I15 layering | no crate above B7 depends on a profile crate; no core crate uses a host API | add the dependency (caught by a manifest check) |
| I16 errors leak nothing | no error message carries row values, SQL text, page bytes or file-supplied text | format the offending value into the error |
| I17 contents name nothing | no name read from a file is ever used as a path | probe the super-journal by its name |

## 6. The SQLite profile

Everything from here to §9 is one profile: a set of B8 codecs, one `Atomicity`,
one `PageSeal` and one lock protocol. Reference: the SQLite file format and
locking documents, checked against `pager.c` of release 3.51.0.

Parts: record, varint, header and node codecs (`sqlite-file`, whose public API
stays, since other packages consume it); table b-tree as `RecordStore`, index
b-tree as `OrderedIndex`; schema table as the catalog; freelist as allocation
policy. `storage-sqlite` **assembles** these and implements B6.

### 6.1 Refusals

Checked at open, before anything is written.

| Found | v1 |
|---|---|
| header write or read version 2 (WAL), or a non-empty `-wal` file | refuse `Unsupported(Wal)` |
| UTF-16 text encoding, unknown schema format | refuse |
| auto-vacuum | read only (writing without pointer maps corrupts) |
| a table with a dependent object we cannot maintain (trigger, partial or expression index, unknown collation, generated column) | read only for that table |
| journal naming a super-journal (multi-database commit) | refuse under every policy; the journal is left for real SQLite; the name is never used as a path |

### 6.2 Rollback journal, byte exact

All integers are big-endian. A journal is one or more *segments*; each starts
on a multiple of the sector size.

```text
header (padded with zeros to sector_size):
  0   8  magic  d9 d5 05 f9 20 a1 63 d7
  8   4  nRec   records in this segment; 0xffffffff = "until end of file"
 12   4  nonce  checksum initialiser
 16   4  database size in pages before the transaction
 20   4  sector size   (power of two, 32..=65536)
 24   4  page size     (power of two, 512..=65536)
record (page_size + 8 bytes), packed after the header:
  page number (4) | original page image | checksum (4)

checksum = nonce + sum of image[i] for i = page_size-200, page_size-400, … while i > 0
           (unsigned bytes, 32-bit wrap)
super-journal trailer (read only in order to refuse it):
  lock-page number (4) | name | name length (4) | name checksum (4) | magic (8)
```

A segment is created with **magic and nRec zero**. They are written only after
the records are synced, and each segment gets its own nonce. A zeroed magic
alone does **not** make a journal harmless: §6.5 says what proves that.

Every field is hostile until checked, and **all checks finish before any
effect**, under every policy:

| Field | Rule | Otherwise |
|---|---|---|
| sector size, page size | power of two in the ranges above; every segment agrees with the first | `Corrupt` |
| nRec | `0xffffffff`, or `nRec * (page_size + 8)` fits in the bytes left in the file | `Corrupt` |
| every offset and length | checked `u64` arithmetic | `Corrupt` |
| record page number | not 0, not the lock page (§6.6), not beyond the original size | a bad record |
| original size in pages | at most the configured page limit and SQLite's maximum; times page size without overflow | `TooLarge` |

A "bad record" is handled by the recovery policy of §6.5. A test drives each
row to its boundary and asserts that the database file was not touched.

The checksum samples one byte in 200. It detects torn and stale data; it
**cannot** detect most bit flips. §7 and §9 say what does.

### 6.3 Commit, step by step

`sync` is the VFS `sync`; `dir` is `sync_namespace`. Every numbered step is
one or more VFS calls, and every call boundary is a crash point.

| Step | Action | A crash here, after recovery, gives |
|---|---|---|
| C1 | take SHARED; check for a hot journal (§6.5) | old |
| C2 | take RESERVED; read pages; change them in cache only | old |
| C3 | create the journal (never over an existing one, except an empty one, §6.5); write header (magic, nRec zero); sync journal | old (not hot) |
| C4 | before first change of a page, append its old image; also every page sharing its sector | old (not hot) |
| C5 | sync journal; dir | old (not hot) |
| C6 | write magic and nRec | old (not hot; or hot and replay is a no-op; or a torn magic, refused) |
| C7 | sync journal | old |
| C8 | take PENDING, then EXCLUSIVE (waits for readers, with deadline) | old |
| C9 | write dirty pages; `set_len` if the database shrank (cut pages are journaled first) | old (replayed) |
| C10 | sync database | old (replayed) |
| C11 | delete journal | old or new |
| C12 | dir: **commit point is durable**; acknowledge | new |
| C13 | release locks | new |

The "not hot" outcomes rest on the proof of §6.5. The sync in C3 is one more
than the protocol strictly needs: it means that, on honest media, a journal
holding records also holds the nonce and sizes needed to check them.

**Spill.** When the cache fills before commit, run C5 to C9 for the dirty
pages, then start a new segment (as in C3) for later images. EXCLUSIVE is then
held until the end.

**Page 1** on every commit: increment the change counter (offset 24), set the
size in pages (28) and version-valid-for (92).

**Failure before C11** (disk full, I/O error): roll back from the journal
(§6.4). **A failed sync at any step, or a failure in C11 or C12, or a failed
rollback:** the outcome is unknown or the cache cannot be trusted. Return
`CommitUnknown` or `RollbackFailed`, poison the connection (I13), and leave the
journal in place.

### 6.4 Rollback and savepoints

Transaction rollback before C9 discards the cache and deletes the journal.
After C9 it replays the journal as recovery does, then deletes it.

Statement and savepoint scopes keep old images in a separate, size-bounded
*sub-journal* (a private pager structure, never a file another program reads).
Rolling back a scope restores those images in cache, and in the file only for
pages whose original image is already durable in the main journal.

### 6.5 Hot journals and recovery

A journal whose `len` succeeds and returns 0 is **not hot, whatever the size of
the database** (it is how a `TRUNCATE`-mode writer commits). It may be removed
or reused, under the one deletion rule below.

A journal is a **candidate** when all hold: it exists and is not empty; no
client holds RESERVED; the
database is not empty. A candidate is then classified. RESERVED is checked
**again after the journal has been read**: a writer may have taken it and begun
this very file in between, and a live writer's journal is left alone.

| First 8 bytes of the candidate | `Strict` (default) |
|---|---|
| the magic | **hot**: validate and replay |
| zero, and the database is *proved untouched* | **not hot**: may be deleted (rule below), reported |
| zero, without that proof | `Corrupt`; journal kept |
| anything else, including a torn magic | `Corrupt`; journal kept |

`Strict` never discards a journal it cannot prove unneeded.

**The one deletion rule.** The engine never deletes or truncates a leftover
journal unless it holds RESERVED (or EXCLUSIVE) **and** has re-read and
reclassified the journal from its current bytes under that lock. A verdict
reached before the lock counts for nothing. If the lock cannot be had, or
anything is uncertain, the file is kept and the result is `Busy` or `Corrupt`.

**The proof.** A writer syncs the magic (C7) before it changes the database
(C9). So a zeroed magic on an untouched database is an unfinished journal, and
a zeroed magic on a changed database is damage to a journal that is still
needed. The proof does not use journal checksums, because the nonce they start
from may be damaged too. "Proved untouched" means one of:

- the journal holds no record: its header passes §6.2 and it is no longer than
  that sector size, or its header does not pass and it is shorter than 552
  bytes (the smallest header, 32, plus the smallest record, 520), or
- its header fields pass §6.2, the database length equals the original size,
  and **every** complete record slot has an in-range page number (§6.2) and an
  image byte-identical to that database page.

Anything else is `Corrupt`. So a journal complete after C9 whose magic, nRec
and nonce are later zeroed is kept: its images differ from the changed pages.
Some honest crashes before C7 are also undecidable (a header torn inside the
C3 sync, a torn or never-filled record slot, a foreign writer that did not sync
its header). They are refused, which costs availability and never data; the
database bytes are the old ones. Crash enumeration asserts that every refusal
is one of these cases, one of the empty-database cases below, or a torn magic at
C6 (of any segment).

**Empty database.** A journal that is not empty, beside an empty database, is
deleted, under the one deletion rule, only when all hold:

- `len` of the database *succeeded* and returned 0;
- the journal's first 8 bytes are the whole magic or all zero;
- its header passes §6.2 and records an original size of 0; and
- the journal is no longer than that header's sector size (it holds no record).

This covers a crash from the completed C3 sync up to C7 in the very first
transaction of a new database. Otherwise nothing is deleted and the finding is
reported: an error from `len` as itself, anything else as `Corrupt`. So a header
torn inside the C3 sync that fails §6.2, a partly zeroed or torn magic, and an
empty database beside a journal with a non-zero original size or any record are
all still refused. Crash enumeration has a case for that very first
transaction, crashing at every call, and asserts that from the completed C3 sync
to C7 the database reopens empty, except when the C6 magic write is torn, which
is `Corrupt` with the journal kept.

| Step | Action |
|---|---|
| R1 | holding SHARED, find a candidate, read it, check RESERVED again, classify it |
| R2 | take PENDING (not through RESERVED); **release our own SHARED**; take EXCLUSIVE on the SHARED range |
| R3 | check again that no other client holds RESERVED, and classify the journal again from its current bytes |
| R4 | **validate**: headers and fields (§6.2), every counted record, what follows them, page seals |
| R5 | `set_len` the database to the original size |
| R6 | write each image (a bad record never gets this far under `Strict`) |
| R7 | sync database |
| R8 | delete journal; dir |
| R9 | downgrade to SHARED |

If PENDING or EXCLUSIVE cannot be had in R2, release **everything**, our SHARED
included, wait with the `Pacer` and restart at R1 (two recoverers that each
keep SHARED would wait on each other until the deadline). PENDING keeps new
readers out while our SHARED is released. A crash anywhere in R1 to R9 leaves
either the journal (replay again, I5) or an already synced database.

The race test runs a second writer from C3 to C6 and injects it between every
two VFS calls of a recovering reader; the reader must never replay, delete or
change the live writer's journal or database.

**Validation policy.** Records counted by `nRec` were synced before `nRec` was
written, so on honest media with a fully syncing writer they are intact. The
default policy, `Strict`, returns `Corrupt` without writing anything and keeps
the journal when:

- a counted record is missing, has a wrong checksum or breaks a rule of §6.2, or
- a page seal in an image fails, or
- after the counted records of the last finished segment, any byte up to the
  next sector boundary is not zero, or a complete record that passes this
  segment's checksum follows (this catches an `nRec` that damage made
  smaller), or
- what starts on that boundary is neither a finished segment nor an unfinished
  one proved untouched: magic and nRec zero, other fields passing §6.2, and
  every complete record slot holding an in-range page number and an image
  byte-identical to that database page. A torn or damaged magic on a later segment is therefore refused too,
  never skipped, or
- page 1 is among the images, its size field is valid, and it disagrees with
  the original size in the journal header.

With `nRec = 0xffffffff` there is no count: `Strict` requires the rest of the
segment to be a whole number of good records.

**`ReplayPrefix`, an explicit opt-in.** SQLite replays up to the first bad
record, and a writer running with `synchronous=NORMAL` or `OFF` can leave such
a journal legitimately. A caller may choose the same at open. **This policy is
not atomic**: the database may be left with some pages old and some new, and I1
does not hold. It never drops the report:

- `recover` returns `Recovery::Partial { restored, counted, first_bad_record }`
  (`counted` absent for `0xffffffff`), never an ordinary success;
- open hands back a partial-report object and **no connection**. The object
  owns the EXCLUSIVE lock and the journal handle. Dropping it releases the lock
  and keeps the journal, so a crash or a restart reports it again. Only its
  `accept_partial` method, which follows the one deletion rule, runs R8 and
  yields a connection.

The policy changes only how bad records are treated. Field checks, the proof
for a zeroed magic and the super-journal refusal are unchanged, and a torn
magic is discarded only with the same proof (else `Corrupt`). A test builds a
journal with a bad middle record, asserts the file is in a mixed state, and
asserts that every open says `Partial` until it is accepted.

Every recovery returns a `Recovery` report: nothing to do, pages restored,
discarded as proved unneeded, or partial.

### 6.6 Locks

SQLite's four states, built from B12 range locks at its offsets. The page that
contains them is never used.

```text
PENDING = 0x40000000   RESERVED = PENDING+1   SHARED = PENDING+2 .. +511 (510 bytes)

  NONE ──► SHARED      shared(PENDING), shared(SHARED range), release PENDING
  SHARED ─► RESERVED   exclusive(RESERVED)          one would-be writer; readers continue
  RESERVED ► PENDING   exclusive(PENDING)           no new readers
  PENDING ─► EXCLUSIVE exclusive(SHARED range)      readers have left
```

Busy is retried only with the injected `Pacer`, until a deadline; then `Busy`,
with no change. A client that waits for RESERVED while holding SHARED fails at
once, to avoid deadlock.

v1 is **one connection**, but takes these locks from the start, so that a real
`sqlite3` on the same file cannot trample it.

The std adapter (separate crate, the only one with FFI) must use POSIX
`fcntl` byte-range locks (`LockFileEx` on Windows), not `flock`. POSIX drops
all of a process's locks on a file when any descriptor for it closes, so the
adapter tracks open files in a registry **owned and passed in by the
application**.

## 7. Optional page checksums

SQLite's format cannot detect a flipped bit in a page. The profile offers
checksums in the layout of SQLite's own `cksumvfs` extension, so that a real
SQLite with that extension verifies them and keeps them current.

```text
header byte 20 (reserved bytes per page) = 8
page:  [ content: page_size - 8 bytes ][ s1: 4 ][ s2: 4 ]

s1 = s2 = 0
for each pair of little-endian u32 (a, b) in the content:
    s1 = s1 + a + s2 ;  s2 = s2 + b + s1          (32-bit wrap)
s1 and s2 are stored little-endian
```

The mode comes from the **caller**, never from the file, because the file is
the thing that may be damaged. It is a **required** open parameter with no
default, so no caller gets or loses verification by omission.

| Mode at open | Database has reserved = 8 | Otherwise |
|---|---|---|
| `Require`: what enabling checksums means | verify every page read, seal every page written | refuse `ChecksumsExpected`, before any row |
| `Off` | refuse: choose a mode that says what to do with them | no checksums; reserved bytes preserved |
| `Auto`: **no integrity guarantee** | as `Require` | no checksums; reserved bytes preserved |
| `ReadUnverified` (salvage) | no verification, **read only** | no verification, **read only** |

`Require` creates a new database with 8 reserved bytes; `Off` and `Auto` create
it with 0. Checksums can only be chosen at creation in v1. One flipped bit in
header byte 20 turns 8 into 0 or another value: `Require` refuses such a file,
while `Auto` silently accepts a 0 and checks nothing. Both are tested: the flip
must be refused under `Require`, and under `Auto` a negative control shows the
undetected damage, pinned as a documented gap. During hot recovery under
`Require`, journal images are seal-checked whatever byte 20 currently says, and
byte 20 is judged after replay (page 1 may be torn until then).

Limits, stated plainly:

- **Stock `sqlite3` reads such a file but does not maintain the checksums.**
  After it writes, this engine reports `Corrupt` for the changed pages. Real
  SQLite writers of a checksummed file need the extension.
- The sum does not include the page number, so a stale or misdirected page
  with a valid sum is not detected.
- It is an error detector, not a defence against deliberate tampering.

## 8. What the facade does

`mini-sqlite` is the composition: the caller passes a `Vfs`, clocks and a
nonce source; the facade wires stages and the profile. It opens no files and
reads no clock itself. `:memory:` is the SQLite profile over `MemoryVfs` or
the in-memory relation engine; both pass the B6 suite. `execute` accepts
exactly one statement and refuses trailing text before running anything.

Every crate is `#![forbid(unsafe_code)]` and declares `[]` in
`required_capabilities.json`, except the std adapter, whose manifest names
file read, write, create, delete and directory sync, **scoped to one database
path and its sidecars**. The directory-sync grant is `fsync` on a handle to the
parent directory only: that handle is used to open, list, create or remove no
other name. Core crates aim for `no_std + alloc`.

## 9. Fault matrix

"Old or new" means I1 and I2.

| Fault | Expected handling | Expected recovery or visible failure |
|---|---|---|
| power cut at any call in commit, spill, rollback, recovery | none possible | reopen gives old or new; an acknowledged commit is present |
| unsynced writes lost or reordered | protocol ordering | same |
| torn journal record or header | record checksum, magic rule, untouched proof | under `Strict`: database untouched or fully replayed, or `Corrupt` with journal kept; no garbage applied |
| torn magic write, any segment | never discarded or skipped under `Strict` | `Corrupt`; journal kept |
| magic zeroed by damage after C9 | untouched proof fails | `Corrupt`; journal kept; never deleted |
| bad counted record under `ReplayPrefix` | replay the prefix; **not atomic** | `Recovery::Partial`, journal kept until `accept_partial` |
| zeroed magic, nRec and nonce after C9 | proof compares bytes, not checksums | `Corrupt`; journal kept |
| `PERSIST` leftover | not supported in v1 | `Corrupt`; journal kept |
| journal field out of range, overflow, page 0, lock page, huge original size | checked before any effect | `Corrupt` or `TooLarge`; database untouched |
| writer starts while a reader checks for a hot journal | RESERVED checked again; R3 | the writer's journal is left alone; reader retries or gets `Busy` |
| empty database beside a journal; `len` fails | delete only on a proved zero | error or `Corrupt`; journal kept |
| torn database page | journal image replaces it | old |
| torn page under a shared sector | whole sector journaled | old |
| lying sync | **undetectable** | documented assumption; a test must show the loss being observed (negative control); seals catch damaged pages |
| failed sync | poison; no retry | `CommitUnknown`; reopen recovers to old or new |
| short read | loop; past end of file is `Corrupt` unless the protocol allows it | typed error |
| short write, I/O error on read/write/truncate | typed error, roll back | succeeds after the fault clears |
| I/O error on delete or dir sync | poison | `CommitUnknown`; reopen |
| disk full while journaling, allocating or writing | abort statement or transaction, roll back | database intact; succeeds after space returns |
| disk full or error during rollback or recovery | keep journal, poison | `RollbackFailed`; a later open completes it |
| bit flip in database page, checksums on | seal fails | `Corrupt { page }`; never rows |
| bit flip in header byte 20 | `Require` refuses | `ChecksumsExpected`; under `Auto`, **undetected, documented** |
| bit flip in database page, checksums off | structural checks only | no panic, no hang, bounded memory; `Corrupt` if structural; **silent data change possible, documented** |
| bit flip in journal nonce, magic or sampled byte | Strict validation | `Corrupt`; journal kept |
| bit flip in unsampled journal byte | seal check, if checksums on | on: `Corrupt`; off: undetectable, documented |
| bit flip reducing journal `nRec` | `Strict` sees the records that follow | `Corrupt`; journal kept. **Residual risk, documented** and pinned by a test: the omitted records are also lost or damaged, or the policy is `ReplayPrefix` |
| bit flip in the original-size field | range check; cross-check with the page 1 image | `Corrupt`; residual where page 1 gives no valid size, documented |
| journal header invalid, first 8 bytes zero | not hot only if the database is proved untouched | deleted and reported, else `Corrupt` |
| hostile name in a super-journal trailer | never used as a path | refused; no VFS call with that name |
| any failure with secret-looking data in scope | errors carry codes, page numbers, roles | a sentinel planted in rows, SQL and pages appears in no message |
| cycles, huge counts, hostile schema text | visited sets, checked arithmetic, limits | `Corrupt` or `ResourceLimit` |
| hot journal or WAL present at open | recover, or refuse | never a dirty read |
| lock held by another client | retry with deadline | `Busy`; succeeds when released |
| lock holder dies | locks released by the OS | next open recovers its hot journal |
| clock jumps or stalls | monotonic deadline plus retry cap | terminates; durability unaffected |
| deep expression, large sort, group or join | depth and memory limits | `ResourceLimit`, connection usable |
| failure or cancellation in any front-end stage | error propagates | no effect below B6; next statement works |

## 10. Reproduced bugs this design must not repeat

Found by probing the existing code. Each gets a regression test that fails
first.

| Bug | Invariant |
|---|---|
| Rust reader ignores a hot journal and returns uncommitted rows | I4 |
| Rust reader ignores the WAL and returns old data | I11 |
| Rust: a failing multi-row `INSERT` leaves earlier rows in | I7 |
| Rust: `ROLLBACK TO s1` rolls back everything and reports success | I8, I11 |
| Rust: a long flat `1+1+…` chain overflows the stack and aborts | I12 |
| Rust: `SELECT 1; DROP TABLE t` silently ignores the second statement | I11 |
| Rust: `INSERT INTO t(b)` with an `INTEGER PRIMARY KEY` fails `NOT NULL` | §11 differential parity |
| Rust core uses `std::fs` and `SystemTime` | I15 |
| Python: disk full mid-commit, then rollback, then commit, makes a partial transaction permanent | I1, I6, I13 |
| Python: one flipped bit in a journal image is replayed silently | I10 (seals); §9 residual with checksums off |
| Python: private journal format under SQLite's `-journal` name; real SQLite ignores it | I14 |
| Python: no directory sync, no locking | I2, I9 |

The Python package is fixed separately; the other language ports are frozen.

## 11. Differential testing

Real SQLite (`rusqlite`) is a **dev-dependency oracle only**; it never ships.
It is a temporary exception to the from-scratch testing goal of VER00.

| Direction | Check |
|---|---|
| same SQL to both | rows, column names, error or success |
| SQLite writes, we read | every page size, overflow, index, freelist |
| we write, SQLite reads | `PRAGMA integrity_check` after each generated history |
| we crash, SQLite recovers | our crash images, journal replayed by SQLite, give old or new |
| SQLite crashes, we recover | journals it leaves at spill points and between syncs |
| checksums | `cksumvfs` verifies our pages and we verify its pages |

`Strict` refusing a journal that SQLite would have replayed or ignored is such a
divergence, and goes in the ledger.

Divergences live in an explicit ledger with a reason, never in a silent skip.
The fixtures in `mini-sqlite-conformance/` grow by level: statement atomicity,
savepoints, row id assignment, multi-statement refusal, affinity, collation,
NULL order, reopen, byte fixtures (hot journal, WAL, corrupt pages), and crash
histories (operations, crash point, allowed outcomes). A missing fixture fails
the run. Fixture 12's "a file path is an error" applies to Level 0 ports only.

## 12. Evidence bar

The categories of [DB00](DB00-database-backlog.md#acceptance-and-reuse) apply
to each crate. No gate may pass with zero tests or a silent skip. Line coverage
is at least 95% for libraries.

| Layer | Required evidence beyond unit tests |
|---|---|
| lexer, parser | grammar-generated; fuzz with time and memory budgets; depth and size limits |
| planner, optimizer, codegen, VM | optimized and unoptimized plans agree; differential corpus; stage fault wrappers |
| relation engine | stateful property tests against the in-memory engine and SQLite; B6 suite |
| access methods | model tests against an ordered map; structure validator after every step; B7 suite |
| codecs | exhaustive small domains (varint, serial types, header); fuzz; proof candidates |
| pager, journal | **exhaustive** crash enumeration over small histories, including crash during recovery; seeded simulation for large ones; every invariant's mutant caught |
| VFS | one suite run by memory, crash disk and std adapter; fake semantics tested |
| composition | capability and dependency checks for I15 |

Stateful claims are labelled tested, not proved, until a proof exists.

## 13. Reusing the parts for other engines

| Part | SQLite profile (v1) | Postgres-style | ISAM-era | Copy-on-write (LMDB-like) |
|---|---|---|---|---|
| B1–B5 front end | SQL grammar, SQLite dialect | SQL grammar, another dialect | replaced by a record API, or SQL above B6 | optional |
| B6 relations | rowid tables | MVCC row versions, snapshot visibility | keyed records | key-value relations |
| B7 access | table and index b-trees | **heap** `RecordStore` + b-tree indexes | ISAM `OrderedIndex` + data file | COW b-tree |
| B8 codecs | SQLite record and page | tuple headers, slotted pages | fixed records | own |
| B9 page store | pager | pager or shared buffer pool | pager | pager over shadow pages |
| B10 atomicity | rollback journal | **write-ahead log**, checkpoints | journal, or none | shadow paging, dual meta pages |
| B11 seal | optional `cksumvfs` | per-page checksum | optional | optional |
| B12 VFS, CrashDisk | yes | yes (roles grow: segments) | yes | yes |
| new parts needed | — | transaction ids, lock manager, vacuum, server protocol | overflow chains | reader table |

Two assumptions would block this and are therefore forbidden above the profile
line: that a row id is an integer, and that there is one writer. `RowId` is
opaque; single-writer rules live in the profile's lock protocol. An LSM engine
replaces everything below B6 and still reuses B1–B6, B12 and the crash disk.
`FileRole` will gain variants when an engine needs them.

## 14. Milestones

Each row is one PR or a few; every PR ships its fake, faults and suite.

| # | Unit |
|---|---|
| M0 | this spec |
| M1 | fail closed in today's code: refuse hot journal and WAL; statement atomicity; refuse `ROLLBACK TO` and trailing text; bound expression chains; row id assignment; README |
| M2 | `db-vfs`: port, `MemoryVfs`, `CrashDisk`, suite |
| M3 | `db-pagestore` read side over VFS: bounded cache, seals; `FaultyPageStore` |
| M4 | `db-journal`: format codec, then hot-journal recovery against journals real SQLite leaves |
| M5 | write and commit, pages only; exhaustive crash enumeration |
| M6 | savepoint and statement scopes |
| M7 | `db-access` ports and suites; b-tree reader behind them |
| M8 | table b-tree writing and freelist |
| M9 | index b-tree writing, `WITHOUT ROWID` |
| M10 | revised relation port (B6), suite, `FaultyRelations`; move the VM and in-memory engine to it |
| M11 | writable `storage-sqlite`; facade takes injected `Vfs` and clocks; remove `std::fs` and `SystemTime` |
| M12 | std adapter with locks; cross-process tests with real SQLite |
| M13 | stage traits and fault wrappers for B1–B5; layering check |
| M14+ | SQL surface, one grammar rule family per PR |

M1, M13 and M14+ can run alongside the storage line.

## 15. Out of scope for v1

WAL mode (the `Atomicity` port is designed for it; separate spec); more than
one connection from this engine, shared cache, busy handlers beyond a timeout;
`ATTACH` and super-journals; `TRUNCATE`, `PERSIST`, `MEMORY` and `OFF` journal
modes for writing (their leftovers are handled as §6.5 says; interoperating
with `PERSIST`-mode peers, whose leftovers v1 refuses, is future work); UTF-16; writing
auto-vacuum databases; changing page or reserved size of an existing database;
virtual tables and loadable extensions; encryption; network file systems;
any engine in §13 other than the SQLite profile; other language ports.
