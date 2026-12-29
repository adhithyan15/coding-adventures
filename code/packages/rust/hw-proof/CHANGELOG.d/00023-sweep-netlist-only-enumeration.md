### Changed
- The sweep's per-mutant enumeration compares the netlist with the concrete specification only,
  and the cap is `enum_work(cut, false)`. The native cross-check (VER18 7.5) never reads the
  netlist, so each mutant redid the identical computation, and its cost kept claims with a native
  form from being enumerated at all. It is still done once, in `prove`'s `exhaustive` row for the
  unmutated design; `prove` and `adequacy` are unchanged. An enumeration that disagrees with the
  SAT verdict is still `HW08`.

### Added
- `enumerate::enumerate_netlist`: the exhaustive walk without the native cross-check, for netlists
  nobody cites (mutants).
