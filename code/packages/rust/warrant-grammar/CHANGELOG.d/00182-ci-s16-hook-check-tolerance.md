## Unreleased — gen_evidence --check tolerates the panic-hook line (CI-S16)

- `gen_evidence --check` now ignores the exact
  `std::panic::set_hook(Box::new(|_| ()));` line on both sides of its
  byte comparison, so one package at a time can drop that line from its
  checked-in harness in its own PR (issue #21974) instead of every
  adopter having to regenerate in a single change. Every other byte
  must still match exactly; a driver test proves tolerance for the hook
  line only. Remove this tolerance once the prelude itself drops the
  line and every harness has regenerated.
