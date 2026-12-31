### Pre-push security review: one HIGH fixed

- `regfile_inst` looped `0..cfg.read_ports` over the caller's count even after `regfile_check` refused the
  shape: `read_ports = usize::MAX` panicked (capacity overflow) and `1 << 40` aborted on allocation. A refused
  shape, or an already failed builder, now returns no outputs before any loop (as `out_bus` does).
  `mux_tree_inst` gets the same early return (LOW: per-input names were built on a refused shape).
  Test: `a_refused_regfile_instance_does_no_work_for_its_read_port_count`.
- The re-review found a second path: `regfile_check` runs only when the derived module name is new, so a decoy
  module of that name skipped it. `regfile_inst` now bounds `read_ports` and `write_ports` by `MAX_PORTS` itself,
  before `regfile_module`. Test: `a_decoy_module_with_the_regfile_name_does_not_skip_the_port_bound`.

