### Unreleased - the assurance fixture's evidence.bindings names a document

- **Test fix, no change to the tool.**
  `TestWeaknessRegistryGitDiffSelectsReporterAndDeletionKeepsOldPath` failed on
  main with "want exactly one `spec` line, found 0". #22685 made selection read
  each crate's `evidence.bindings`, and #22712 added adopter crates to the
  synthetic repository with placeholder text in those files. Each was green on
  its own: #22712's CI ran against a main without #22685. The fixture now writes
  a `spec` line.
