# coding-adventures-daw-eq-dynamics

Pure Python parity port of `DAW05` (`daw-eq-dynamics`): 8-band parametric equalizer, VCA/RMS compressor, brickwall lookahead true-peak limiter, noise gate/expander, and ITU-R BS.1770-4 LUFS / 4x true-peak meter.

## Features

- **8-Band Parametric EQ (`ParametricEq`, `EqBand`, `EqBandType`, `EqTopology`)**: Up to `MAX_EQ_BANDS = 8` multichannel bands (`Hpf`, `Lpf`, `Bandpass`, `Notch`, `Peaking`, `LowShelf`, `HighShelf`) supporting ZDF State-Variable (`ZDF_SVF`) and DFII-T Biquad (`BIQUAD_DF2T`) topologies with Jury stability-triangle and pole-radius (`|p| < 1`) verification, Nyquist guard (`0 < freq_hz < 0.495 * sample_rate_hz`), `Q > 0`, gain in `[-36.0, +36.0] dB`, and FTZ denormal flushing (`1.0e-30`).
- **VCA / RMS Compressor (`Compressor`, `CompressorConfig`, `DetectionMode`)**: Peak and overflow-safe RMS detection, C1-continuous soft knee (`0.0..=48.0 dB`), ratio (`1.0..=100.0`), attack/release ms, makeup gain dB, optional external sidechain, bounded lookahead (`0.0..=50.0 ms`), and multichannel linked/unlinked detection.
- **Brickwall Lookahead Limiter (`LookaheadLimiter`, `LookaheadLimiterConfig`)**: Bounded lookahead (`0.0..=50.0 ms`), ceiling dBFS (`[-60.0, 0.0]`), monotonic sliding-window minimum gain over 4x polyphase true-peak, and closed-form per-frame true-peak ceiling enforcement (`post.true_peak <= ceiling_linear + 1e-9`).
- **Noise Gate / Expander (`NoiseGate`, `NoiseGateConfig`, `GateState`)**: Threshold, downward expansion ratio, hysteresis (`0.0..=24.0 dB`), attack/hold/release state machine (`Closed`, `Open`, `Hold`), floor/range dB (`[-120.0, 0.0]`), and optional external sidechain.
- **ITU-R BS.1770-4 Loudness & 4x True-Peak Meter (`LoudnessMeter`, `LoudnessSnapshot`)**: Exact 48 kHz K-weighting and bilinear-warped general sample rates (`8_000..=384_000 Hz`), 400 ms momentary LUFS, 3.0 s short-term LUFS, O(1)-memory two-stage gated integrated LUFS (`-70.0 LUFS` / `-10.0 LU`), unweighted RMS, and 4x polyphase True-Peak.
- **Zero-CVE Pure Computation**: Zero third-party runtime dependencies, zero regexes (**CWE-1333**), zero recursion (**CWE-674**), explicit `OverflowError` / `bool` / finiteness validation (**CWE-20**), atomic error paths, and `capabilities: []`.
