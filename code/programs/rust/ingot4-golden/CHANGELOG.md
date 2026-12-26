# Changelog

## Unreleased

### Changed: the lock-step must have compared RAM, ports and selectors (issue #21557)

- `pipeline::run_all` now calls `Run::require_ext_compared(ExtFieldSet::ALL, steps + 1)` after each
  agreement, so a 4004 adapter that stops voting on extended state fails `check` with
  `GoldenError::Lockstep` instead of passing silently.

### Added: three-way lock-step (issue #20807, plan item 8)

- `check` and `gen` now run **three** models in lock step on every corpus program: the behavioural
  `intel4004-simulator`, the gate-level `intel4004-gatelevel` and the Ingot-4 netlist (`TopCpu` on the
  HNL simulator, through `ingot4_oracles::NetlistOracle`), the netlist at PC width 8 and at 12.
  Agreement is required at every instruction (the PF46 section 10.1 tuple, stack renumbered), at the
  final PC, with the PF46 section 10.3 final state, and the two widths must agree with each other.
- The netlist must report no PF46d section 10.2 undefined behaviour (out-of-subset opcode, wrapped PC,
  truncated jump target): `GoldenError::Undefined`.  A netlist that cannot be built is
  `GoldenError::Netlist`.  An image over 256 bytes does not fit W = 8 and is refused at load
  (`GoldenError::Lockstep`), never truncated.
- `pipeline::run_both` is now `pipeline::run_all`; `NETLIST_WIDTHS` is exported.  The expectation
  files record nothing new (`gen` output is byte-identical): the models agree, so they hold one state.
- Hostile-input handling, fail-closed behaviour, `printable` and the panic hook are unchanged.

### Changed (LANG106 Phase 0: drop the Route-A `nib-compiler` dependency)

- `nib-compiler` is a Route-A package (it depends on `compiler-ir`); the compiler-IR freeze gate
  (`code/scripts/compiler_ir_freeze.py check`) forbids new dependents and the allowlist may not
  grow.  The Route-B replacement cannot compile the golden programs yet (unsupported `add_u4`,
  `cmp_eq_i64`, `label`; constants above 15), so this program stops compiling Nib altogether.
- New meaning of `Kind::Nib`: the committed `<name>.hex` is the INPUT image.  `gen` and `check`
  decode it with `intel_4004_packager::decode_hex`, require origin 0, a non-empty image of at most
  4 KiB, and canonical form (re-encoding with `encode_hex(.., 0)` reproduces the file byte for
  byte).  A damaged or non-canonical `.hex` is a `BadHex` / `Drift` / `BadImage` error and is never
  rewritten.  The decoder call is wrapped in `catch_unwind` and every echoed message goes through
  `printable`.
- `gen` writes only `<name>.expect.json` for Nib entries (plus `U1.hex`, unchanged for the
  assembled entry): 10 files instead of 18.  `check` still fails on any drift in generated files.
- `<name>.nib` is no longer read.  The equivalence "nib-compiler(`G*.nib`) == the image in `G*.expect.json`"
  now lives in `nib-compiler`'s own tests (`tests/ingot4_golden.rs`, #21116); `check`
  keeps that image equal to `G*.hex`.
- New error variant `GoldenError::BadHex`.  `Kind::extension` returns `hex` for `Kind::Nib`.
- Tests: hostile-compile tests for Nib sources became hostile-`.hex` tests (bad checksum, non-hex,
  wrong origin, gap, empty, oversize, non-canonical, non-UTF-8, escaped echo); added tests that
  `gen` writes no Nib `.hex` and that `check` fails on a tampered Nib `.hex`.
- `Cargo.lock` drops `nib-compiler` and its transitive entries.

### Fixed (Windows CI, #21111)

- `DirStore::read` returned `Ok(None)` ("fixture absent") on Windows when the data directory
  had been replaced by a regular file. Windows reports a name under a file as
  ERROR_PATH_NOT_FOUND, which Rust maps to `NotFound`; POSIX gives ENOTDIR. A `NotFound` now
  means "absent" only while the store root is still a directory; otherwise it is an `Io`
  error. A lost data directory can no longer read as "no fixtures" on any platform. New test
  `a_read_after_the_data_directory_vanished_is_an_io_error` covers that path on every OS. It
  fails without the fix.

### Fixed (round-2 security review, LOW only)

- Compile and assembler messages echo hostile source; they now go through `printable`, a
  whitelist (a space or visible ASCII passes, every other character becomes its `\u{..}`
  escape), cut to 300 characters plus a `...[truncated]` marker, before they can reach a
  terminal or CI log (CWE-150, CWE-117).  A first blacklist version missed U+2028, U+061C,
  U+2060, U+00AD, tags and variation selectors (round-3 review).  Tests pin each of those, and
  fail with the escaping removed.
- `main` installs a panic hook that prints caught compiler panics through `printable` too: the
  default hook prints the payload before `catch_unwind` returns, as std formats it.
- A caught panic now reports its real message: `panic_text` was handed `&Box<dyn Any>`, which
  coerces to an `Any` of the box itself, so every panic read "unknown panic".  A test requires
  the real text (it fails on the old call).
- `gen` cleanup removes only temporaries that were not renamed.  A renamed temporary's name is
  free again, and another process could have created a file there; deleting it would make the
  `fs:delete` declaration ("removes only its own temporary files") untrue.

### Fixed (security review of the first slice)

- `U1.asm` goes through `catch_unwind`: `intel-4004-assembler` panics on `SRC P200`, `FIN P130`,
  U+0149 and U+0390; each is now a typed `Compile` error (tests added).  The assembler panics
  are a follow-up for that crate.
- Reads open the file once, require `is_file()` on the handle, read at most cap + 1 bytes, and on
  Linux open with `O_NOFOLLOW | O_NONBLOCK`: a FIFO or a raced symlink is refused, and the 64 KiB
  cap cannot be bypassed.
- `gen` is two-phase: everything is built in memory, staged in `create_new` temporaries, then
  renamed over the targets (so a hard link, symlink or FIFO at a target is replaced, never written
  through).  Per-file atomic, not atomic across files; documented and pinned by an OBSERVED test.
- Wording: the table in `src/corpus.rs` is "the recorded expectation from PF46 section 10.3
  (measured 2026-12-07 on `intel4004-simulator`)", a drift guard, not independent evidence.
  The hex test now reads the images from `code/specs/PF46-ingot-4-cpu.md` itself.
- Citation fix: `corpus.rs` cited "ING00 section 16", which does not exist; the owner decisions
  are PF46 section 16.

### Added

- Initial slice of #20807: `gen` / `check` over the Ingot-4 golden corpus (G1-G7, G5e from
  PF46 section 10.3 plus the hand-assembled carry program U1) in
  `code/specs/data/ingot4/golden/`.
- `gen` compiles each input (`nib-compiler`, or `intel-4004-assembler` for `U1.asm`), runs both
  4004 oracles in lock step through `cpu-lockstep`, and writes `<name>.hex` and
  `<name>.expect.json`; `check` re-derives them, fails on any byte of drift and compares every
  final state with the PF46 table (owner decision: G5 takes the then arm, G6/G7 required).
- File access through an injected `Store` (`DirStore` with name grammar, `..` refusal, symlink
  refusal, 64 KiB read cap; `MemStore` for tests).
- A `catch_unwind` around `nib-compiler`, which panics on lexically invalid source.
