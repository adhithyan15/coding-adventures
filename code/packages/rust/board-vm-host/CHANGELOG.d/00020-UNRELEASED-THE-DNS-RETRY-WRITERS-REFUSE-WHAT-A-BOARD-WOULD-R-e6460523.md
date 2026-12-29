## Unreleased — the DNS retry writers refuse what a board would refuse

- **Behaviour change.** `write_network_dns_exchange_udp_retry_code`,
  `write_network_dns_exchange_udp_fallback_code` and the `_module` writers
  built on them used to accept any non-zero attempt count and any backoff.
  The runtime now refuses a retrying DNS call that could wait too long
  (BVM03, "Runtime Core"), so the writers refuse the same calls with
  `HostError::ProgramTooLarge` instead of emitting a program that fails
  when it runs: zero attempts (as before), more than 8 exchanges (attempts,
  or twice the attempts per resolver for the fallback writer), or more than
  65,535 ms of backoff over the whole call.
- The rule is not restated here: both sides call
  `board_vm_ir::dns_call_wait_is_bounded`.
- Tests: both writers against the rule in 64-bit arithmetic for all 256
  attempt counts and all 65,536 backoffs, with the count of accepted
  programs checked against a closed form. `board-vm-device` runs the
  writers next to the runtime (`tests/dns_wait_agreement.rs`).
