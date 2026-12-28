## [Unreleased] - Require an injected score source and sink

- **Breaking:** `parse_score_file` and `parse_portable_score_file` take a `ScoreSource` instead of a path, and no longer accept `fs`.
- **Breaking:** the `play_*` functions require `play_pcm_buffer` or `player`. The implicit import of `audio_device_sink` and the `load_module` parameter are gone from the library.
- Added the `music_machine.host` adapter for programs: `score_file_source` (read-only, one file, opened with `O_NOFOLLOW`) and `host_play_pcm_buffer`.
- Narrowed the declared read capability from `*` to the caller-provided score path.
