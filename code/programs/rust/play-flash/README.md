# play-flash

Playable Flash SWF shell (**Playable Shell 4**) driving the clean-room
`flash-player-host` (`SWF07`), `swf-conformance-corpus` (`SWF08`),
`paint-vm-ascii` (`P2D02`), `window-cadence-input` (`UI11b`), and
`audio-mixer-realtime` (`MUS08`) stack.

## Architecture

```text
CLI args (--movie | --swf | --demo | --verify-corpus | --mode | --scripted | ...)
   │
   ▼  play_flash::cli (fail-closed argument & bounded file/line parsing)
FlashShellHost (compact <= 8 KiB struct; heap-allocated patch & PCM buffers)
   ├─▶ FlashPlayer (SWF07: SWF01 anti-bomb, SWF02 shapes, SWF05 display list,
   │                SWF03/04 bounded AVM1/AVM2, SWF06 audio, CWE-78/94 audit)
   ├─▶ FrameCadenceScheduler + InputStreamRecorder (UI11b: fixed cadence + WCIS)
   ├─▶ PcmRingBuffer<4096> (MUS08: mono PCM16 ring + SHA-256 + peak/RMS meter)
   └─▶ lower_flash_scene_to_ascii_scene (depth <= 64, Rect + Text)
          └─▶ paint_vm_ascii::render ──▶ stdout (ASCII viewport + HUD)
```

## Usage

```sh
# Deterministic multi-frame showcase (viewport, SHA-256 digests, PatchSummary, trace, audio meter)
cargo run --locked -- --demo

# Verify all 6 SWF08 positive conformance cases and 9 CWE adversarial defenses
cargo run --locked -- --verify-corpus

# Play one of the 6 built-in SWF08 movies
cargo run --locked -- --movie shapes --frames 2 --width 80 --height 24
cargo run --locked -- --movie corpus-06-streaming-audio --frames 3 --audio-meter

# Scripted interaction & security policy exercise
cargo run --locked -- --movie buttons --scripted "move 80 70; click 80 70; step; fscommand exec; url javascript:alert(1); quit"

# Load an external SWF (bounded <= 16 MiB) and record/replay UI11b input stream (<= 4 MiB)
cargo run --locked -- --swf path/to/movie.swf --frames 4 --record-stream session.wcis
cargo run --locked -- --movie buttons --replay-stream session.wcis

# Headless or Window-core session mode
cargo run --locked -- --movie timeline --mode headless --frames 4
cargo run --locked -- --movie shapes --mode window --frames 2
```

### Built-in Movies (`--movie <slug>`)

| Short alias | Canonical `SWF08` slug       | Description                                      |
| ----------- | ---------------------------- | ------------------------------------------------ |
| `shapes`    | `corpus-01-shapes`           | Curves, linear/radial gradients, hole cutouts    |
| `timeline`  | `corpus-02-timeline`         | `CWS` multi-frame timeline, `DefineSprite`, goto |
| `buttons`   | `corpus-03-buttons`          | Interactive `SimpleButton` Up/Over/Down hit-test |
| `avm1`      | `corpus-04-avm1-math`        | `DoAction` AVM1 math, functions, `trace(...)`    |
| `avm2`      | `corpus-05-avm2-oop`         | `DoABC` AVM2 class/method/exception execution    |
| `audio`     | `corpus-06-streaming-audio`  | `SoundStreamHead2` ADPCM + `DefineSound` mixing  |

## Testing & Gates

```sh
cargo fmt -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo test --locked --release --all-targets
```
