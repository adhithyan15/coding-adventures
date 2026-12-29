## Unreleased — RESET_VM reports pins the fault-stop could not undrive

- When `RESET_VM`'s release fails and the fault-stop hook then reports a
  release it could not make, the VM is still reset (the board does not
  lock), but the answer is `BoardFault`, "reset; pins may still be driven",
  never the empty success. Abandoned sockets are named after it.
- The abandoned-report words are now one table indexed by four bits (pins,
  TCP, UDP, DNS); the test covers all sixteen and checks each names exactly
  what was left.
- `tests/release_failure.rs`: `reset_vm_reports_a_pin_the_fault_stop_could_not_undrive`.
