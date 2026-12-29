## Unreleased — the fast form on the host (BVM25 work item 3)

- New module `fast`, behind the off-by-default feature `fast-form`: the type
  pass, the translator (fusion, destination retargeting, `COUNT`, the
  trailing `HALT`, every "no image" reason), the independent image check and
  the replay. `no_std`, no host service, no `unsafe`.
- Feature `fast-model` adds a host model of the fast loop, for tests and the
  corpus tool. **The runtime's run path does not use any of this** (that is
  work item 5), so no board behaves differently.
- Tests: a fail-closed differential against the stack interpreter over
  generated and random bytecode (every budget, every slicing quantum, every
  `HalError` at every call), directed tests, containment of unchecked and
  mutated images, and `code/scripts/check_board_vm_fast_mutants.py`, whose
  23 deliberate weakenings must each make a test fail.
