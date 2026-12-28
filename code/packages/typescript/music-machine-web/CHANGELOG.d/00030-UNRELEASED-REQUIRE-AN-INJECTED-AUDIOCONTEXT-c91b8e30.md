## Unreleased - require an injected AudioContext

- **Breaking:** `playScore`, `playScoreText`, `playPortableScore` and `playPortableScoreText` require `options.audioContext` (type `MusicPlaybackOptions`). They no longer fall back to the browser's global audio device.
- **Breaking:** `playPcmBuffer` is no longer re-exported, because it has that fallback; import it from `@coding-adventures/web-audio-sink` if needed.
