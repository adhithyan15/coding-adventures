### Changed

- **Breaking:** `media_continuous` and `to_printer_status` take `&ModelLimits`.

### Fixed

- A reply cut at 30 or 31 bytes swallowed the next one.
- A model whose invalidate bounds exclude the encoder's preamble was accepted,
  then refused by the gate. It now takes no job.
- The cooling warning outlived a turn-off and the job.

### Added

- QL-P14 and wider generators: all six tapes, quality, cut and margin. The fuzz
  heap budget is PRN04's 2 MiB.
