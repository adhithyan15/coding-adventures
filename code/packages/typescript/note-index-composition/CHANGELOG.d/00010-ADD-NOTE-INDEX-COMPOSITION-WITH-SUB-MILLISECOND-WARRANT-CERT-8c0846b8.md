### Add note-index-composition with sub-millisecond warrant.cert cutoff

- Add `warrant.capabilities` binding `filesystem-memory-implementation` with issue and justification and delegating `FileSystemReadView` to `note-index`.
- Add `verifyImplementationCertificate` (`< 1 ms`) and attenuated `composeAndBuildNoteIndex` wiring verified through `createShatterShim`.
