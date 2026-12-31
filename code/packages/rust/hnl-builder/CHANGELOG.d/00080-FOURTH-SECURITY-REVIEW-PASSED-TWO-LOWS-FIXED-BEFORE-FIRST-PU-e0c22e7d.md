### Fourth security review: passed, two LOWs fixed (before first push)

The fourth review found nothing at MEDIUM or above.  Of its findings:

- **LOW-1 fixed (CWE-400, flat ledger).**  While `flatten()` expands an
  instance of a user module it holds a sorted pin-name list, a `resolved`
  table and one bit list per connection, next to the child's scope.  R
  priced only the scope, so one instance with 58 600 ports flattened in
  28.4 MB against a 19.2 MB charge (1.5 times).  `FlatAcc::inst` now
  prices all three.  R also gains a fixed `FLATTEN_BASE` of 16 KiB: on
  one-cell designs `flatten()` really allocates about 18 KiB whatever the
  design, which the per-item model did not cover.
- **New test `tests/flat_ledger_alloc.rs`.**  A counting global allocator
  measures the real peak of `flatten()` on many-port instances, flat NOT
  chains and deep hierarchies (1 to 20 000 items), then checks that a flat
  limit one byte below that peak is refused.  It failed before the fix
  (`many_ports(1)`: 18 560 bytes real, accepted at 18 559).  It runs in
  debug and in the release BUILD line.  Resident-set figures could not
  do this job: `flatten()` reuses freed but resident memory, so `VmHWM`
  moved by 1 MB where 28 MB were allocated.
- **INFO-1 fixed.**  `raised()` in `examples/worst_case.rs` now raises
  `max_name_len` (to 256) and `max_module_depth` (to 64) as well, so the
  "every limit raised" figures really raise every limit.
- **LOW-2 not fixed, documented.**  `validate()` builds a graph of the
  combinational summary edges of every instance, which the storage
  ledger prices at 12 B per pin bit; a design built for it reached
  21 MB against a 1.35 MB check charge.  The format caps it
  (`MAX_EDGES`, `MAX_TOTAL_PAIRS`) at about 20 to 30 MB, it is freed
  before `flatten()` starts, and adding it to the worst combined design
  left the peak unchanged.  The README counts it against the bar.
- **Boundary moved.**  The largest flat MUX2 chain at default limits is
  now 70 031 cells (70 032 refused), down from 70 044, because of the base
  cost.

