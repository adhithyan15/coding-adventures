# daw-studio-engine

Pure, deterministic, `#![forbid(unsafe_code)]`, zero-capability multi-track DAW studio session engine (`DAW07`) composing all 14 sibling audio, synthesis, Indian classical, MIDI, timeline, EQ/dynamics, time FX, mixing, and PCM/WAV crates:

- **18 Instruments (`InstrumentKind`)**:
  - Western synths: `Subtractive`, `FmWavetable`, `PhysicalGranular`
  - Indian plucked & drone: `Tanpura`, `Sitar`, `Sarod`, `Veena`, `Santoor`
  - Indian wind, reed & bowed: `Bansuri`, `Shehnai`, `Harmonium`, `Sarangi`
  - Indian percussion: `Tabla`, `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, `Dholak`
- **Per-Track DSP & Master Bus**: 3-band `ParametricEq`, `Compressor`, `TapeDelay`, `FdnReverb`, `StudioMixer` constant-power panning & mute/solo, and `SafetyLimiter` true-peak ceiling enforcement (`[-1.0, 1.0]`) with FTZ denormal flushing (`SUBNORMAL_THRESHOLD = 1.0e-30`).
- **Iterative Zero-Regex JSON (`to_json` / `from_json`)**: Bounded explicit-stack parser (`MAX_JSON_DEPTH = 32`, `MAX_JSON_TOKENS = 262_144`, `MAX_PROJECT_BYTES = 4 MiB`) rejecting duplicate keys, trailing data, non-finite numbers, control characters, path-traversal identifiers, and prototype-pollution keys (`__proto__`, `constructor`, `prototype`).
- **Deterministic Offline WAV Bounce**: `StudioSession::bounce_wav_bytes` renders in `<= SUB_BLOCK_FRAMES = 4096` chunks and encodes stereo 16-bit RIFF/WAVE via `pcm-audio`.

## Example

```rust
use daw_studio_engine::{
    InstrumentKind, StudioClip, StudioNote, StudioProject, StudioSession, TrackFxConfig, TrackSpec,
};

let mut project = StudioProject::new("demo-session", "Demo Session", 48_000.0, 120.0, 480).unwrap();
project.tracks.push(TrackSpec {
    id: "lead-1".to_string(),
    name: "Lead Synth".to_string(),
    instrument: InstrumentKind::Subtractive,
    midi_channel: 0,
    gain_db: -3.0,
    pan: 0.0,
    mute: false,
    solo: false,
    fx: TrackFxConfig::default(),
    clips: vec![StudioClip {
        id: "clip-1".to_string(),
        start_tick: 0,
        duration_ticks: 480,
        notes: vec![StudioNote {
            start_tick: 0,
            duration_ticks: 240,
            note: 60,
            velocity: 100,
            pitch_bend_cents: 0.0,
        }],
        bols: None,
    }],
});

let mut session = StudioSession::from_project(project).unwrap();
let mut left = vec![0.0; 1024];
let mut right = vec![0.0; 1024];
session.render_block(&mut left, &mut right).unwrap();
assert!(left.iter().all(|s| s.is_finite() && (-1.0..=1.0).contains(&s)));
```

## Verification

```bash
cargo clippy --locked -p daw-studio-engine --all-targets -- -D warnings
cargo test --locked -p daw-studio-engine
```
