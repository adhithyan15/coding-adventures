## Unreleased — the BVM25 corpus is checked, and holds the sensor drivers

- The report adds the BVM26 D1 sensor drivers' modules, read from their
  conformance transcripts (`code/fixtures/board-vm/devices/d1_transcripts.json`,
  taken unchanged from the D1 branch at `69e016fe9a`).
- Programs are named by a hash of their bytes, not a source line, and each is
  listed once.
- A test regenerates the report and compares it with the checked-in file.
