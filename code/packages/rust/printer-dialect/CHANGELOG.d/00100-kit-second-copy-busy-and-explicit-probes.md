### Fixed

- Conformance kit, each of which let a broken dialect pass: faults ran with one
  copy only and failed only the middle row; a failed encoder was asked again
  four times only; a printer that says busy did not have to set
  `completion_needs_busy`; an empty completion-reply list skipped the probe.

### Changed

- Breaking: `Fixture::completion_replies` is a `CompletionReplies`, either
  `Sends(replies)` (not empty) or `PrinterHasNone`.
