## [Unreleased]

### Added

- `merge` and `CapabilityReport`, `PrinterCapabilities::can_print_media`,
  `DeviceKey`, `JobKey`, `JobKind`, `ConfirmSource` and `PrintEvent` (PRN02).
- Properties PM-P5, PM-P14 and PM-P15; device and query fault matrices; a fuzz
  target for the seam's text constructors.
- `ScriptedDevice::answer_cancel` and `Call::PageOpened`.
- A build for a target without `std`.

### Changed

- `MediaSupport::resolve` leaves out entries that fail
  `ResolvedMedia::validate`, and `Loaded` never resolves a fixed piece to a
  continuous roll.
- `ScriptedDevice` opens a page before reporting it done, and fails the job
  when it cannot.

### Fixed

- The deliberate-defect switches are compiled for unit tests only.

### Fixed after review

- The fake device: a cancel after a step ends in an outcome and latches; a page
  failure after any step is in doubt and keeps pages already reported; a
  reconciled doubt latches.
- A report listing supported media also withdraws the custom range.
- A stopped printer with no reason sets `OTHER_FAULT`.
- `diff_status` reports a change of the reason overflow flag
  (`DeviceKind::ReasonsOverflowed`, replayed by `PrinterStatus::apply`).
- `CapabilityReport::loaded` is `Option<Loaded>`, so a report can say that
  nothing is loaded.
- Acknowledging before a cancelled job's outcome is delivered no longer
  clears the latch; the latch contract is stated on `PrintDevice`.
