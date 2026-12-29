## Unreleased - require an injected AudioContext

- **Breaking:** `renderToWebAudioSink` and `StudioAudioWorkletHost.renderToWebAudioSink` require `options.audioContext`. There is no fallback to the browser's global audio device.
