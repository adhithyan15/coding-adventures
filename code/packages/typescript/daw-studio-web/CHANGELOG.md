# Changelog

## 0.1.0

- Initial release of `@coding-adventures/daw-studio-web` (`DAW07`).
- Added `StudioProject` domain model and hand-written iterative, zero-regex, zero-recursion JSON serializer (`projectToJson`) and parser (`projectFromJson`) with strict CWE-20 / CWE-22 / CWE-400 / CWE-674 / CWE-835 / CWE-1321 / CWE-1333 validation and `Map`-only lookup tables.
- Added `StudioSession` multi-track engine composing all 15 sibling DAW, synthesis, Indian classical, MIDI, mixing, PCM, and Web Audio packages across all 18 instrument kinds.
- Added per-track `TrackFxChain` (`ParametricEq`, `Compressor`, `TapeDelay`, `FdnReverb`, `OnePoleSmoother`) and master `ChannelStrip` + `SafetyLimiter` processing over `Float64Array` buffers with `<= 4096` sub-blocking and FTZ (`1e-30`) canonicalization.
- Added `bounceWavBytes` composing `@coding-adventures/pcm-audio` and `StudioAudioWorkletHost` / `renderToWebAudioSink` composing `@coding-adventures/web-audio-sink`.
- Added `daw-studio-web.warrant` contract validators (`validateWorkletFrames`, `validateWavBounceParams`, `validateProjectBytes`, `validateJsonDepth`, `validateIdentByte`).
- Added standalone `node:test` + `@coding-adventures/test-bootstrap` test suite with >= 95% line coverage.
