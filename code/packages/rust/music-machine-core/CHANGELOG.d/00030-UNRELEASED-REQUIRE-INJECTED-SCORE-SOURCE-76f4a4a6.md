## [Unreleased] - Require injected score sources and WAV sinks

- **Breaking:** `parse_score_file` / `parse_portable_score_file` take a `ScoreSource`; `render_score_to_wav_file` / `render_portable_score_to_wav_file` take a `WavByteSink` and return the byte count.
- Added `host::ScoreFileSource`, a read-only grant for one score file.
- Removed the `fs:write` declaration: the crate no longer creates WAV files.
