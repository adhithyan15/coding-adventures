## [Unreleased] - Require an injected byte sink and source

- **Breaking:** `write_wav(sink, pcm_buffer)` and `read_wav(source)` replace the path forms. There is no host default. `write_wav` returns the number of bytes written.
- **Breaking:** `validate_wav_path`, `OutputPath`, `HostWavFileSystem` and `WavFileSystem` moved to the new `wav_sink.host` adapter, which only programs import.
- Added `wav_file_sink` (write-only, one file) and `wav_file_source` (read-only, one file). The path is made absolute when granted.
- CWE-20: what a source returns is type- and length-checked.
