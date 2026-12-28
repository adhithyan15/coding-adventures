### A faster safe byte scan behind an interface

- The byte scan of the start skip looks at many bytes at once, in safe code: a
  set of lead bytes is classified once at compile (one, two or three bytes,
  four ranges, or the bit set), and a 32-byte chunk is asked as a whole whether
  it could hold one. The characters passed are counted separately, so charges
  stay exact. No dependency and no `unsafe`.
- New public interface: `StartScan`, `Scanned`, `LeadSet` and `SafeScan`, the
  built-in implementation. `with_start_scan` injects another and checks all it
  answers. `with_trusted_start_scan` injects one that is relied on never to
  land late; the budgets and the character count are still the VM's own.
- `safex_vm::conformance::check_start_scan` runs an implementation against the
  contract and against searches that walk.
- Tests: the fast scan against two references with five wrong scans as
  controls; lying injected scanners.
