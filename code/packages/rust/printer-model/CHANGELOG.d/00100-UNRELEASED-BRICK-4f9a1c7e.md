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
