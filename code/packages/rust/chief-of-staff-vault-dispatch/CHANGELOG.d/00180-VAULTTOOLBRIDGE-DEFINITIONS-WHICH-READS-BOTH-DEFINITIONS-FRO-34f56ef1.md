- `VaultToolBridge::definitions`, which reads both definitions from the built-in
  catalog rather than reconstructing them, so this crate cannot register the
  vault tools at a tier the rest of the system does not validate against.
