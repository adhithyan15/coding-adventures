## [Unreleased] - Harden the host adapter's open

- CWE-59 / CWE-367: score opens use `wav_sink::host::guard_open_flags`.
- Documented the gaps that remain between the path check and the open.
