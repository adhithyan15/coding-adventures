# @coding-adventures/daw-time-fx

Pure, deterministic, zero-dependency DAW06 studio time and modulation DSP processors in `Float64Array` for digital audio workstations.

## Processors

- **Modulated Stereo & Ping-Pong Tape Delay (`TapeDelay`, `DelayMode`)**:
  `DelayMode.Stereo` and `DelayMode.PingPong` with 4-point cubic Hermite fractional delay interpolation up to `MAX_DELAY_SECONDS` (`10.0 s`), bounded feedback (`|g| <= 0.995`) with proved passive energy decay, optional LFO wow/flutter delay modulation, 1-pole tape damping lowpass, soft `tanh` saturation, and FTZ denormal flushing.
- **Multi-Voice Chorus (`Chorus`)**:
  Up to `MAX_VOICES` (`8`) LFO-modulated cubic-Hermite delay taps per channel with phase spread, optional bounded feedback (`|g| <= 0.995`), overflow-safe voice averaging, wet/dry mix, and FTZ.
- **Through-Zero Flanger (`ThroughZeroFlanger`)**:
  Dual delay lines per channel (fixed reference + LFO-modulated delay line) smoothly crossing exact zero relative delay, configurable polarity inversion (`invert`), bounded feedback, stereo phase spread, and FTZ.
- **All-Pass Phaser (`Phaser`)**:
  Up to `MAX_STAGES` (`16`) cascaded 1st-order bilinear all-pass stages per channel with exponential LFO sweep strictly below Nyquist (`< 0.495 * sampleRateHz`), bounded feedback (`|g| <= 0.995`), and FTZ.
- **Algorithmic Reverb (`FdnReverb`, `FdnMatrix`)**:
  8-channel unitary Feedback Delay Network supporting normalized `Hadamard` (`H_8`) and `Householder` (`I - 0.25 * 1 * 1^T`) orthogonal scattering matrices, 8 mutually prime delay lengths scaled by sample rate and room size, bounded RT60 (`0.05..=30.0 s`), 1-pole high-frequency damping, optional pre-delay (`<= 250 ms`), proved Lyapunov energy decay, and FTZ.

## Zero-CVE Hardening

- Zero runtime dependencies (`dependencies: {}`), zero Node APIs in `src/`, zero regular expressions (CWE-1333), zero recursion (CWE-674).
- Planar `Float64Array` channel validation (`instanceof Float64Array`, rejects `null`/`undefined`/non-`Float64Array`/`DataView` and aliased channel or input/output buffers).
- Pre-FTZ raw numeric bounds validation (`-5e-324` rejected on `[0.0, ...]` or positive domains before FTZ canonicalization).
- Strict transactional `processBlock` atomicity: errors roll back cleanly without mutating processor state or caller buffers.
