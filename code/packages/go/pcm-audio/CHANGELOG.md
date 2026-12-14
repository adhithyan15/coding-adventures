# Changelog

All notable changes to the Go `pcm-audio` package will be documented in this file.

## 0.1.0 — Go 1.26 PCM audio & secure WAV codec

- Implement `PcmFormat` (`PCMFormat` alias), `PcmAudio` (`PCMBuffer` / `PcmBuffer` aliases),
  `DataSize`, and `WavFileSize` with defensive slice copying and zero-value safety.
- Implement `ClampToPCM16`, `SafeRoundSample`, `SafeRoundSampleF32`, `FloatToPCM16`,
  `PCM16ToF32`, and `PCM16ToF64` with asymmetric `[-32768, 32767]` quantization and
  denormal/signed-zero (`1e-30` FTZ, `-0.0 -> +0.0`) output normalization.
- Implement `ComputeDataSize`, `ComputeWAVFileSize`, `ToWAVBytes`, and `FromWAVBytes`
  supporting 16-bit integer PCM and 32-bit IEEE float RIFF/WAVE containers with
  checked arithmetic (CWE-190), upfront `Max*` bounds (CWE-400), and strict header/chunk
  validation (CWE-20).
- Provide `errors.Is`-compatible typed `*PcmError` values aligned with both Rust
  `PcmError` variants and `pcm-audio.warrant` categories (`INVALID_PARAMETER`,
  `MALFORMED_WAV`, `OVERSIZED_CHUNK`).
- Add unit tests, `pcm-audio.warrant` example/claim tests, hostile-input tests,
  deterministic SplitMix64 PBT tests, and concurrent goroutine race tests.
