## Unreleased — the Uno R4 chip declares no features by type

- `Chip` marks every Uno R4 feature slot `Absent` (BVM22a step 3.1b), in
  place of release methods for peripherals it never had. It therefore no
  longer advertises the WiFi board's LED matrix.
