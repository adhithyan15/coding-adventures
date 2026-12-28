## [Unreleased] — Retain focused GC native integration inputs

- Keep the original 34/13/34 string-reclamation assertions and retain their
  native fixture executables under an explicitly supplied output path capability
  strictly inside Cargo's canonical target temporary root. Ordinary test runs
  keep their normal temporary-directory lifetime; all assertions run in both modes.
- Add a separate unmodified Twig-source arithmetic control through the parser,
  object emitter, runtime linker and native execution, expecting exit 42.
  The reclamation fixture itself remains an IIR backend/runtime integration.
- Validate and compare complete ELF bytes before and after actual child waits,
  persisting a create-new receipt before reading each result. This records
  finite input integrity, not code authentication or package qualification.
