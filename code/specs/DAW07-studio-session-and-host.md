# DAW07 — GarageBand-Grade Studio Session, Confined FFI Boundary & Browser Studio Host

**Status**: V1 specification (`rust/daw-studio-engine`, `rust/daw-studio-ffi`, `typescript/daw-studio-web`).

**Scope**: Unified multi-track DAW studio session engine composing the 14 pure DSP, synthesis, Indian classical, MIDI, mixing, and PCM/WAV packages across Rust (`#![forbid(unsafe_code)]`, zero-capability), a strictly confined C-ABI FFI boundary (`daw-studio-ffi`), and a browser-ready `Float64Array` TypeScript studio host (`@coding-adventures/daw-studio-web`) bridged to `web-audio-sink`.

---

## 1. Architecture & Composition

```text
  +----------------------------------------------------------------------+
  |  StudioProject (JSON <-> validated domain model, zero-regex parser)  |
  |  MAX_TRACKS = 64 | MAX_CLIPS = 4096 | MAX_PROJECT_BYTES = 4 MiB      |
  +-----------------------------------+----------------------------------+
                                      |
                                      v
  +----------------------------------------------------------------------+
  |  StudioSession                                                       |
  |   +- Timeline & Transport (daw-timeline: Bar/Beat/Tala, TempoMap)    |
  |   +- MIDI / MPE Engine (midi-core) + Indian Theory (indian-music-*)  |
  |   +- Track Rack (up to 64 tracks, 18 instrument kinds):              |
  |   |    Western: Subtractive, FmWavetable, PhysicalGranular           |
  |   |    Indian Plucked/Drone: Tanpura, Sitar, Sarod, Veena, Santoor   |
  |   |    Indian Wind/Reed/Bowed: Bansuri, Shehnai, Harmonium, Sarangi  |
  |   |    Indian Percussion: Tabla, Mridangam, Pakhawaj, Ghatam,        |
  |   |                       Kanjira, Dholak                            |
  |   +- Per-Track FX Chain (daw-eq-dynamics ParametricEq & Compressor,  |
  |   |                      daw-time-fx TapeDelay & FdnReverb,          |
  |   |                      daw-envelope-lfo LfoEngine / Smoother)      |
  |   +- Master StudioMixer + SafetyLimiter (daw-mixer)                  |
  +-----------------------+------------------------------+---------------+
                          |                              |
          render_block(L, R)                   bounce_wav_bytes(secs)
                          |                              |
                          v                              v
             daw-studio-ffi (C ABI)            pcm-audio (RIFF/WAVE)
             web-audio-sink (Browser)
```

### Composed Sibling Packages

1. **Modulation & Envelopes**: `daw-envelope-lfo` (`DAW01`)
2. **Mixing & Limiting**: `daw-mixer` (`DAW02`)
3. **MIDI / MPE / SMF**: `midi-core` (`DAW03`)
4. **Timeline & Transport**: `daw-timeline` (`DAW04`)
5. **EQ & Dynamics**: `daw-eq-dynamics` (`DAW05`)
6. **Time & Modulation FX**: `daw-time-fx` (`DAW06`)
7. **Western Synths**: `synth-subtractive` (`SYN01`), `synth-fm-wavetable` (`SYN02`), `synth-physical-granular` (`SYN03`)
8. **Indian Classical Theory & Instruments**: `indian-music-theory` (`IND01`), `indian-plucked-drone` (`IND02`), `indian-wind-bowed-reed` (`IND03`), `indian-percussion` (`IND04`)
9. **PCM & Browser Output**: `pcm-audio` (`MUS01`), `web-audio-sink` (`MUS06`, TypeScript host only)

Browser playback (`renderToWebAudioSink`) takes a required, caller-injected `AudioContext`; neither package looks up or creates an audio device.

---

## 2. Hard Bounds & Security Invariants (Zero-CVE)

| Constant | Value | Purpose / CWE Mitigated |
|---|---|---|
| `MAX_TRACKS` | `64` | Maximum tracks in a `StudioProject` / `StudioSession` (**CWE-400**) |
| `MAX_CLIPS` | `4096` | Maximum clips across all tracks (**CWE-400**) |
| `MAX_NOTES_PER_CLIP` | `4096` | Maximum note/bol events per clip (**CWE-400**) |
| `MAX_BLOCK_FRAMES` | `65536` | Maximum stereo frames per `render_block` (**CWE-400**) |
| `SUB_BLOCK_FRAMES` | `4096` | Internal chunk size respecting IND02/IND03/IND04/SYN02 `MAX_BLOCK_SAMPLES = 4096` |
| `MAX_BOUNCE_SECONDS` | `600` | Maximum offline bounce duration budget (**CWE-400**) |
| `MAX_PROJECT_BYTES` | `4194304` (`4 MiB`) | Maximum JSON project payload byte size (**CWE-400**) |
| `MAX_JSON_DEPTH` | `32` | Maximum iterative JSON nesting depth (**CWE-674**) |
| `MAX_JSON_TOKENS` | `262144` | Maximum tokens / keys / array items per JSON document (**CWE-400 / CWE-835**) |
| `MAX_ID_LEN` | `128` | Maximum identifier / track name / clip name UTF-8 length (**CWE-20 / CWE-400**) |
| `MIN_SAMPLE_RATE_HZ` / `MAX_SAMPLE_RATE_HZ` | `8000.0` / `384000.0` | Valid session sample rate (**CWE-20 / CWE-369**) |
| `MAX_WAV_SAMPLE_RATE_HZ` | `192000.0` | Maximum WAV bounce sample rate (`pcm-audio` limit) |
| `MAX_WAV_TOTAL_SAMPLES` | `16777216` | Maximum interleaved i16 samples in WAV bounce (`pcm-audio` limit) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ canonicalization threshold for output samples (**CWE-20**) |

### Security Controls

- **Pure Core (`rust/daw-studio-engine`, `typescript/daw-studio-web`)**:
  - Rust engine enforces `#![forbid(unsafe_code)]`, `required_capabilities.json` = `[]`, zero external crates.io dependencies.
  - TypeScript host has zero external npm dependencies, zero `node:` imports in `src/`, `required_capabilities.json` = `[]`, and uses `Map<string, ...>` exclusively for track/clip lookup tables (never dynamic-key plain objects).
- **Zero-Regex Iterative JSON Serializer & Parser (`CWE-20 / CWE-22 / CWE-400 / CWE-674 / CWE-835 / CWE-1321 / CWE-1333`)**:
  - Canonical `snake_case` wire schema (`id`, `name`, `sample_rate_hz`, `tempo_bpm`, `ppqn`, `time_sig_num`, `time_sig_den`, `tracks`, `midi_channel`, `gain_db`, `fx`, `clips`, `start_tick`, `duration_ticks`, `notes`, `pitch_bend_cents`, `bols`), with both Rust and TypeScript parsers accepting both `snake_case` and `camelCase` aliases (rejecting conflicting duplicates).
  - Unified parameter domains: `fx.delay_seconds` in `[0.001, 2.0]`, `note.pitch_bend_cents` in `[-4800.0, 4800.0]`, notes starting within `[0, clip.duration_ticks)` clamped to `clip_end_tick`.
  - Hand-written iterative state-machine tokenizer/parser using an explicit bounded stack (`depth <= MAX_JSON_DEPTH = 32`).
  - Zero regular expressions (`CWE-1333`), zero recursion (`CWE-674`).
  - Rejects payloads exceeding `MAX_PROJECT_BYTES` (`4 MiB`), non-UTF-8 bytes, lone UTF-16 surrogates (`\uD800..=\uDFFF`), trailing garbage tokens, duplicate object keys, non-finite numbers (`NaN`, `Infinity`, `-Infinity`), and numbers overflowing `f64`.
  - Rejects prototype-pollution keys (`__proto__`, `constructor`, `prototype`), path-traversal segments (`..`, `/`, `\`), NUL bytes, control escapes (`\b`, `\f`, `\n`, `\r`, `\t`), and C0/DEL/C1 control characters (`0x00..=0x1F`, `0x7F`, `0x80..=0x9F`) in identifiers and string fields (`CWE-20 / CWE-22 / CWE-1321`).
- **Confined C-ABI Boundary (`rust/daw-studio-ffi`)**:
  - Declares `ffi:call:daw_studio_ffi` with `banned_construct_exceptions` for `unsafe_code` and `foreign_linkage` in `required_capabilities.json` (zero OS, filesystem, network, process, or environment calls).
  - All `unsafe` is strictly confined to `extern "C"` boundary functions in `src/lib.rs`, with `#![deny(unsafe_op_in_unsafe_fn)]` and a matching C header `include/daw_studio_ffi.h`.
  - Every `extern "C"` entrypoint wraps its body in `std::panic::catch_unwind(AssertUnwindSafe(...))`.
  - Rejects NULL pointers (`CWE-476`), unaligned pointers, oversized byte/frame counts (`CWE-400 / CWE-190`), address-space wraparound (`checked_add`), overlapping `left`/`right`, `handle_ptr`/`raw`, and `last_error` buffers via `uintptr_t` byte-range checks (`CWE-787 / CWE-125`), and invalid/NUL-containing UTF-8 (`CWE-20`).
  - Thread-local last-error string buffer for `daw_studio_last_error`.
  - `daw_studio_destroy(DawStudioHandle **handle_ptr)` takes an out-pointer to the handle, checks non-null, reclaims the `Box<StudioSession>`, and writes `NULL` back to `*handle_ptr` so double-destroy is a safe idempotent no-op (`CWE-415 / CWE-416`).
  - `daw_studio_free_bytes(uint8_t *ptr, size_t len)` volatile-zeroes the buffer before freeing `Box<[u8]>`, with safe no-op on `NULL` or `len == 0`.

---

## 3. Data Model & Instrument Rack

### Supported `InstrumentKind` (18 instruments)

- **Western Synths**:
  - `Subtractive` (`synth-subtractive::SubtractiveSynth`)
  - `FmWavetable` (`synth-fm-wavetable::FmWavetableSynth`)
  - `PhysicalGranular` (`synth-physical-granular::KarplusStrongString` + `ModalResonator` + `GranularSynth`)
- **Indian Plucked & Drone (`indian-plucked-drone`)**:
  - `Tanpura`, `Sitar`, `Sarod`, `Veena`, `Santoor`
- **Indian Wind, Reed & Bowed (`indian-wind-bowed-reed`)**:
  - `Bansuri`, `Shehnai`, `Harmonium`, `Sarangi`
- **Indian Percussion (`indian-percussion`)**:
  - `Tabla`, `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, `Dholak`

### Track & Clip Structure

Each `TrackSpec` contains:
- `id`: validated identifier (`1..=128` chars, safe ASCII/UTF-8, no `..`, `/`, `\`, control chars, or `__proto__`/`constructor`/`prototype`)
- `name`: display label (`1..=128` chars, no control chars)
- `instrument`: `InstrumentKind`
- `midi_channel`: `0..=15`
- `gain_db`: `[-60.0, +12.0]`
- `pan`: `[-1.0, +1.0]`
- `mute`: `bool`, `solo`: `bool`
- `fx`: `TrackFxConfig` (`eq_low_gain_db`, `eq_mid_gain_db`, `eq_high_gain_db`, `comp_threshold_db`, `comp_ratio`, `delay_mix`, `delay_seconds`, `delay_feedback`, `reverb_mix`, `reverb_rt60`)
- `clips`: `Vec<StudioClip>` (total across project `<= MAX_CLIPS = 4096`)

Each `StudioClip` contains:
- `id`: validated identifier
- `start_tick`: `u64`
- `duration_ticks`: `u64` (`>= 1`)
- `notes`: `Vec<StudioNote>` (`start_tick`, `duration_ticks`, `note: u8 (0..=127)`, `velocity: u8 (1..=127)`, `pitch_bend_cents: f64`)
- `bols`: optional bounded string (`<= 1024` bytes) for percussion tracks (`indian-percussion::parse_bols`)

---

## 4. C-ABI FFI Surface (`daw-studio-ffi`)

1. `int32_t daw_studio_create(double sample_rate_hz, double tempo_bpm, uint16_t ppqn, DawStudioHandle **out_handle)`
2. `int32_t daw_studio_destroy(DawStudioHandle **handle_ptr)`
3. `int32_t daw_studio_load_json(DawStudioHandle *handle, const uint8_t *json_ptr, size_t json_len)`
4. `int32_t daw_studio_save_json(const DawStudioHandle *handle, uint8_t **out_ptr, size_t *out_len)`
5. `int32_t daw_studio_render_stereo(DawStudioHandle *handle, double *left_ptr, double *right_ptr, size_t frames)`
6. `int32_t daw_studio_bounce_wav(DawStudioHandle *handle, double duration_seconds, uint8_t **out_ptr, size_t *out_len)`
7. `size_t daw_studio_last_error(char *buf_ptr, size_t buf_cap)`
8. `void daw_studio_free_bytes(uint8_t *ptr, size_t len)`

---

## 5. Formal Warrant Contracts

- `code/specs/daw-studio-engine.warrant` (mirrored byte-identically in `code/packages/rust/daw-studio-engine/daw-studio-engine.warrant`)
- `code/specs/daw-studio-ffi.warrant` (mirrored byte-identically in `code/packages/rust/daw-studio-ffi/daw-studio-ffi.warrant`)
- `code/specs/daw-studio-web.warrant` (mirrored byte-identically in `code/packages/typescript/daw-studio-web/daw-studio-web.warrant`)
