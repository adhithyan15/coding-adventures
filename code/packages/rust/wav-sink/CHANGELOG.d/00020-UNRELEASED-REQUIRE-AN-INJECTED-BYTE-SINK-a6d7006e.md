## [Unreleased] - Require an injected byte sink and source

- **Breaking:** `write_wav(sink, audio)` and `read_wav(source)` take `WavByteSink` / `WavByteSource` instead of paths; `write_wav` returns the byte count.
- **Breaking:** `validate_wav_path` and `WAV_EXTENSIONS` moved to the new `wav_sink::host` adapter.
- Added `host::WavFileSink` (write-only, one file) and `host::WavFileSource` (read-only, one file).
