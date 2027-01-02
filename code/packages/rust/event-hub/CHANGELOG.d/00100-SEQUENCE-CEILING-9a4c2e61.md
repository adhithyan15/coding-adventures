### Fixed

- One `u64::MAX` (or other huge) answer from an injected `SeqSource` pinned the
  numbering at the top, so every later event repeated it and EH-P8 was false.
  Answers above `MAX_SEQ_PROPOSAL` (`2^63`) are now refused and the hub counts
  instead.

### Added

- `MAX_SEQ_PROPOSAL` and `Hub::source_faults()`, which counts refused answers.
- A second EH-P8 mutant; `Max` and huge jumps in its generator.
