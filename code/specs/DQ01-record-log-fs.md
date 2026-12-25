# DQ01 — `record-log-fs`: the record log on a file system

Parent: [DQ00](DQ00-record-log.md). Status: **build**, milestone 2.

## Purpose and layer

A `LogMedium` that maps log segments to files. It follows the practice of
`storage-fs` (`sync_all` on the file, then on the parent directory) but does not
use it: the log needs append and positional read, not whole-key replace.

## Public types

The medium takes its file access as a capability; it never takes a global
file-system API (CLAUDE.md rules 16 to 18).

```rust
pub trait SegmentDir {                          // authority over exactly one directory
    type Error;
    fn lock_exclusive(&mut self) -> Result<(), Self::Error>;       // held until drop
    fn len(&mut self, seg: u16) -> Result<Option<u64>, Self::Error>;
    fn read_at(&mut self, seg: u16, offset: u64, buf: &mut [u8]) -> Result<usize, Self::Error>;
    fn append(&mut self, seg: u16, data: &[u8]) -> Result<(), Self::Error>;
    fn sync_file(&mut self, seg: u16) -> Result<(), Self::Error>;
    fn remove(&mut self, seg: u16) -> Result<(), Self::Error>;
    fn sync_dir(&mut self) -> Result<(), Self::Error>;
}
pub struct FsMedium<D: SegmentDir> { .. }
impl<D: SegmentDir> FsMedium<D> {
    pub fn new(dir: D, segments: u16, segment_bytes: u32) -> Result<Self, FsError<D::Error>>;
}
#[cfg(all(feature = "std-fs", unix))]
pub struct StdSegmentDir { .. }                 // StdSegmentDir::open(path); built only by a program

pub enum FsError<E> { Dir(E), Locked, BadGeometry, OffsetMismatch, Unsupported }
```

## Rules

- Segment `n` is `seg-NNNNN.rlg`; no other name is read, written or removed. The
  segment number is the only variable part of any path.
- A missing file is an erased segment. Bytes beyond end of file read as the
  erased value (`0x00`); `write_unit` is 1.
- `append` requires `offset` equal to the file length (`OffsetMismatch`
  otherwise). The first append to a segment creates the file, and `sync` then
  syncs the file **and the directory**.
- `erase` removes the file and syncs the directory.
- A sync error is returned, never ignored and never retried (DQ00 poisons).
- On Apple platforms `std`'s `sync_all` requests a full flush; the adapter uses
  it, and the README states that a drive that lies about flushing defeats any
  log.
- The exclusive lock is advisory (`File::try_lock` where the toolchain has it,
  otherwise `libc::flock`) and is released by the OS when the process dies, so a
  crash leaves no stale lock. Symlinked segment files are refused.
- The directory is mode 0700 and every file in it, segments and lock, is 0600,
  set at creation whatever the umask. An existing directory or segment that
  group or others can read or write is refused (DQ00).
- Network file systems are unsupported: their sync and lock semantics vary.
- Windows: **specified only** (directory sync is not available through `std`;
  the guarantee would be weaker and needs its own decision).

## Build facts

`std`. `#![forbid(unsafe_code)]`, except that a `flock` fallback, if needed,
confines `unsafe` to one module. Dependencies: `record-log`, `fault-plan`
(tests), `libc` (allowlisted, only if `File::try_lock` is unavailable).
`required_capabilities.json`: the core declares `[]`; feature `std-fs` declares
read, write, create and delete inside one consumer-supplied directory.

## Fake

`MemorySegmentDir`, driven by `fault-plan`: unsynced file data lost, **unsynced
directory entry lost** (the file vanishes after reboot), torn append, sync
error, lock held, no space.

## Properties and tests

| ID | Property | Mutant |
|---|---|---|
| FS-P1 | RL-P1..P7 hold with `FsMedium` over the fake directory | skips `sync_dir` after create |
| FS-P2 | only `seg-NNNNN.rlg` names are ever touched | formats a caller string into a name |
| FS-P3 | a second open of a locked directory fails | ignores the lock |
| FS-P4 | a sync failure surfaces | error discarded |
| FS-P5 | under umask 000 every created directory is 0700 and file 0600; a wider existing one is refused | relies on the umask |

E3 runs the DQ00 conformance suite. One integration test on a real temporary
directory: write, drop, reopen, plus a child process killed mid-loop with the
parent verifying every acknowledged record. E4: a directory holding arbitrary
segment bytes never panics `open` (100,000 cases over the fake). Hostile:
segment as symlink, directory or FIFO; unwritable directory. E5:
`not-yet-provable` (behaviour depends on the host file system). Coverage 95%
of the core; `StdSegmentDir` is covered by the integration test.
