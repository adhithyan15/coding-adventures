# rust/audio-device-sink-contract

Interface-definition crate for backend-neutral PCM audio playback. This crate
owns the shared contract every real audio backend must obey:

- `PcmFormat` for the shape of PCM samples
- `PcmPlaybackBuffer` for owned signed 16-bit mono sample data
- `AudioSink` for blocking playback sinks
- `PlaybackReport` and `AudioSinkError` for observable results
- the validation guards (`validate_format`, `frame_count_checked`,
  `checked_pcm_byte_len_u64`, …) that mirror `audio-device-sink.warrant`

It has no dependencies. Implementation crates (such as
`audio-device-coreaudio`) and consumer crates (such as
`audio-mixer-realtime`) depend on this crate and never on an implementation.
Only composition crates wire implementations in. Test doubles (such as
`NoopAudioSink`) live in `audio-device-sink`, never here.

## Example

```rust
use audio_device_sink_contract::{AudioSink, PcmFormat, PcmPlaybackBuffer};

struct Silent;

impl AudioSink for Silent {
    fn play_blocking(
        &self,
        buffer: &PcmPlaybackBuffer,
    ) -> Result<audio_device_sink_contract::PlaybackReport, audio_device_sink_contract::AudioSinkError> {
        Ok(audio_device_sink_contract::PlaybackReport::for_buffer(buffer, "silent"))
    }
}

let format = PcmFormat::new(44_100, 1, 16)?;
let buffer = PcmPlaybackBuffer::new(vec![0, 1024, 0, -1024], format)?;
let report = Silent.play_blocking(&buffer)?;

assert_eq!(report.frames_played, 4);
```

Real OS output lives in backend crates such as `audio-device-coreaudio`.
