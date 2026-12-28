## Unreleased

- Revoke every exact active-stack copy of a handle after its typed HAL close
  succeeds, using reserved generation zero as a tombstone. Failed closes leave
  remaining aliases and slot ownership intact. The eight-bit generation still
  has finite identity outside the active runtime stack.
- Make `reset_vm()` return cleanup failures, retain failed owned GPIO/TCP/UDP
  tokens for retry, and quarantine bytecode until cleanup succeeds. Include the
  transient UDP socket used by DNS exchange in that custody. Bus identifiers
  without a HAL close method remain borrowed and are not reported as released.
- Preflight handle-table capacity before opening GPIO or network resources and
  cap portable handles at 255 entries. Keep cleanup-generation advancement
  stable across failed retries.

