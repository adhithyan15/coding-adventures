## Unreleased - require an injected AudioContext

- **Breaking:** `playPcmBuffer` requires `options.audioContext`. It no longer creates a context from `globalThis.AudioContext` or `webkitAudioContext`, and rejects with a `TypeError` when none is passed, including for empty buffers.
- **Breaking:** `AudioContextLike` no longer declares `sampleRate`, which the sink never read.
- `AudioBufferSourceNodeLike.onended` no longer declares a `this` type, so a real `AudioContext` now type-checks as `AudioContextLike` (it did not before).
