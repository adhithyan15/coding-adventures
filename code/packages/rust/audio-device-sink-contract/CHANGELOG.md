# Changelog

All notable changes to `audio-device-sink-contract` will be documented in this file.

## 0.1.0

- Split from `audio-device-sink`: this crate owns the `AudioSink` trait, the
  PCM types (`PcmFormat`, `PcmPlaybackBuffer`, `PlaybackReport`,
  `FrameCount`), the `AudioSinkError` type, and the validation guards. It has
  no dependencies. `audio-device-sink` re-exports everything and keeps only
  the `NoopAudioSink` test double plus the Warrant evidence harness.
