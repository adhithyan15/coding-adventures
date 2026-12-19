# Remove the panic hook from generated evidence harnesses (CI-S16)

`run_main` in the generated evidence prelude installed a no-op
`std::panic::set_hook`, an RS1 monkey-patch shape. Every test body already
runs under `catch_unwind` in the test-bootstrap runner, which maps a panic
to a fixed failure, so the hook only silenced stderr. It is removed from
`evidence_prelude.rs.txt` and from every regenerated `warrant_evidence.rs`
harness; verdicts, TAP output and exit codes are unchanged. The 58 stale
RS1 entries for those files are deleted from the CI-S16 allowlist and the
tracked-follow-up cap drops from 737 to 679. Panics now print their
diagnostics on stderr again instead of being silenced; in observer-flavour
harnesses on Windows the platform hook's own allocations can be charged to
a panicking observed call's heap window, so `max_observed_heap` for such a
call may read high (the hand-written 00046 control, which bounds this
exactly, keeps its own scoped hook). Hand-written B1 fixtures keep
their own allowlisted hooks, including the allocator-observation control
in 00046, which does not go through `run_main`.
