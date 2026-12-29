## Unreleased - Device detectors, report-only (#24092)

- Detect the Spec 13 device APIs: the `cpal`, `rodio`, `arboard`, `wgpu`,
  `serialport`, `hidapi` and `ctap_hid_fido2` crates (including renamed
  dependencies), linking `AudioToolbox`, `Metal` or `CoreBluetooth`, and the
  helper programs given to `Command::new`.
- A computed program name, a shell or `env`, `osascript` and a computed link
  name are reported as UNRESOLVED.
- Findings are printed as "NOT PASSED (report-only)" and do not change the exit
  status. `--device-mode enforce` turns them into violations.
- New public API: `analyze_package_with_mode`, `DeviceMode`, `DeviceFinding`,
  `AnalysisReport::device_findings`, `ScanResult::device` and
  `CargoFacts::device_renames`.
