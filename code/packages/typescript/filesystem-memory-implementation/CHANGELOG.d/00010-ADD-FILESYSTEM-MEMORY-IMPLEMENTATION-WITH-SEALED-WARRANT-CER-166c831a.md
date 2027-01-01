### Add filesystem-memory-implementation with sealed warrant.cert certificate

- Add `Map`-backed `createMemoryFileSystemFactory()` passing 24 unit/promise checks, 200 PBT trials, 256 fuzz inputs, and 5 CWE closure suites.
- Seal `filesystem-memory-implementation.warrant.cert` with live source digests and `drat-check`-verified `constraint-vm` proof digests.
