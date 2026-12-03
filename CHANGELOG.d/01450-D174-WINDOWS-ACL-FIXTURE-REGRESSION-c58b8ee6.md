### Correct the D174 Windows ACL regression fixture

- The native namespace-refusal fixture now grants the World principal filesystem `FILE_DELETE_CHILD` (`0x40`), reads that active ACE back from the created directory, and verifies the trusted owner before requiring the existing fail-closed refusal. If acquisition unexpectedly succeeds, the test closes the lease before temporary-directory cleanup.
- Added a strict `total=3 active=1` supervisor regression with an unavailable image query (`error=5`, running member). The refusal and normal cleanup remain required regardless of diagnostic details. Production ACL policy, Job rights, query count, caps, and acceptance inputs are unchanged; native Windows acceptance still requires a fresh CI run.
