## [Unreleased] - Inject the filesystem and serializer

- `validate_wav_path`, `write_wav` and `read_wav` take a keyword-only `fs` port (`WavFileSystem`; `HostWavFileSystem` is the default).
- `to_wav_bytes` takes an `encode` serializer.
- `to_wav_bytes`, `write_wav` and `read_wav` take `max_wav_bytes`, which can only lower `MAX_WAV_BYTES`.
- Tests inject fakes and no longer patch `os`, `pathlib`, `wave` or `PCMFormat` (CI-S16, #22857).
- Errors for a caller-lowered limit name `max_wav_bytes` and the effective value.
- CWE-20: an `encode` result that is not `bytes` or `bytearray` raises `TypeError`.

