## Unreleased — range tests shared with the signature table

- No behaviour change. The GPIO mode, read length, DNS response length and
  PWM/DAC pin range tests call the predicates in `board_vm_ir::signature`.
- The compile-time check of `returns_at_once` covers every `u16` id, not
  only the first 256.
- Test: each range fault is raised for exactly the values its predicate
  refuses.
