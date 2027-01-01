### Add filesystem-contracts package with capability views and warrant.cert verifier

- Add `EntryName`, `PortablePath`, `QuotaBytes`, `QuotaEntries`, and `Limits` refinement guards.
- Add append-only CWE-209-safe `FileSystemError` (`1..10`) and full `FileSystem` / `FileSystemFactory` ports.
- Add capability-projected partial views (`FileSystemReadView`, `FileSystemWriteSeedView`, `FileSystemSeedView`) with frozen null-prototype runtime attenuators.
- Add pure FIPS 180-4 SHA-256, `warrant.capabilities` parser/delegation checker, and sub-millisecond `warrant-cert v1` verifier.
