## Unreleased - Device detectors, report-only (#24092)

- Detect the Spec 13 device APIs: `audio_device_sink`, `sounddevice`,
  `pyaudio`, `simpleaudio`, `winsound`, `pyperclip`, `serial`, Tk clipboard
  calls, literal `import_module` / `load_module`, and the helper programs given
  to `subprocess` and `os`.
- A computed program or module name, a shell string, a spawn function passed
  around as a value and `osascript` are reported as UNRESOLVED.
- Findings are listed as "NOT PASSED" and do not change the exit status.
  `--device-mode enforce` makes them fail. With findings, `--json` reports
  `passed: false` and `enforced_passed`.
- New public API: `scan_device`, `helper_program`, `DeviceFinding`,
  `DEVICE_MODES`, a `device_mode` argument on `analyze_file` and
  `analyze_package`, and `device_findings` on the result types.
