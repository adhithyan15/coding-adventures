## Unreleased - Device and web-storage detectors, report-only (#24092)

- Detect the Spec 13 device APIs (audio, clipboard, GPU, serial, Bluetooth,
  HID, notification), `localStorage`, `sessionStorage` and `indexedDB`, and
  literal helper programs given to `child_process`.
- Computed member names, context types, commands, module and program names,
  and host objects that are aliased, destructured or passed on are UNRESOLVED.
  Types (including `*Like` shapes) are never flagged.
- Findings are listed as "NOT PASSED" and do not change the exit status.
  `--device-mode enforce` (or `deviceMode: "enforce"`) turns them into
  violations. `// nolint` does not silence them.
- New API: `scanDevices`, `helperProgram`, `DeviceFinding`, `DeviceMode`,
  `FileAnalysisResult.devices` and `AnalysisResult.deviceFindings`.
