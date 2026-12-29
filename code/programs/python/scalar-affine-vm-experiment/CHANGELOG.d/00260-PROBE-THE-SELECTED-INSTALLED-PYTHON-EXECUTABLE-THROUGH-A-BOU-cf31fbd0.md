- Probe the selected installed Python executable through a bounded no-shell
  invocation, enforce the declared runtime pin, clean up the probe process
  group with bounded TERM/KILL waits, and bind each command to the observed
  resolved path/mode/hash. Preserve limits on stuck/detached descendants and
  external runtime attestation; reject non-Linux hosts before process creation
  while keeping pure plan preflight portable.

