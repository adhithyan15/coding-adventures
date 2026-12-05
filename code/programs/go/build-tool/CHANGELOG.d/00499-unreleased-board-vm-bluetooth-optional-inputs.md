- Route the four optional BLE refusal paths through repository changes and
  Kiln `repo_inputs`. The BLE package hash still requires its existing eight
  inputs, then adds optional files only when present after bounded no-follow
  checks; absent, empty, changed, removed, and directory transitions have
  distinct and restored cache behavior as appropriate.
- Canonicalize test-owned scratch roots before passing them to the strict
  repository-input boundary, preserving the real symlink refusal controls.
