- Route the four optional BLE refusal paths through repository changes and
  Kiln `repo_inputs`. The BLE package hash still requires its existing eight
  inputs, then adds optional files only when present after bounded no-follow
  checks; absent, empty, changed, removed, and directory transitions have
  distinct and restored cache behavior as appropriate.
- Canonicalize test-owned scratch roots before passing them to the strict
  repository-input boundary, preserving the real symlink refusal controls.
- Compare Windows repository-root spellings by validated components and
  opened directory identity, so a real 8.3 alias can hash while a junction is
  refused. The Windows mode-change fixture now observes a read-only transition
  and restores writability for cleanup; Cargo config inventory keys are built
  from cwd-relative POSIX paths on every host.
