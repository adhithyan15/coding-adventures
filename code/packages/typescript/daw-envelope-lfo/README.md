# @coding-adventures/daw-envelope-lfo

Pure, deterministic, `Float64Array`-backed DAW01 envelope, LFO, parameter smoother, and acyclic modulation matrix primitives for synthesis and audio effects.

## Features

- **DAHDSR Envelope** (`DahdsrEnvelope`): 6-stage envelope generator (`Delay -> Attack -> Hold -> Decay -> Sustain -> Release`) with `Linear`, `Exponential`, and `Logarithmic` curve shaping and `Retrigger`, `Legato`, and `Steal` voice-trigger policies.
- **Multi-Stage Breakpoint Envelope** (`MsegEnvelope`): Piecewise breakpoint envelope up to `MAX_STAGES = 32` monotonic breakpoints with per-segment curve shaping, optional sustain index, and optional loop range.
- **LFO Engine** (`LfoEngine`): `Sine`, `Triangle`, `SawUp`, `SawDown`, `Square`, and deterministic `SplitMix64` `SampleAndHold` waveforms with free-running `Hz` or `TempoSync` (`BPM` + `TempoDivision`) rates, `Bipolar`/`Unipolar` polarity, and phase reset.
- **Zipper-Free Parameter Smoothers** (`OnePoleSmoother`, `LinearRampSmoother`): Exponential one-pole and sample-accurate linear ramp smoothers with Flush-to-Zero (FTZ) subnormal flushing and zero-duration guards.
- **Acyclic Modulation Matrix** (`ModulationMatrix`): Directed modulation router up to `MAX_MOD_NODES = 128` nodes and `MAX_MOD_ROUTES = 128` routes with depth/polarity clamping and iterative Kahn topological sort cycle rejection.
- **Zero-CVE & VER15 Security Hardening**:
  - Zero runtime dependencies (`dependencies: {}`), zero Node APIs, zero regexes (CWE-1333), zero recursion (CWE-674).
  - Strict `Number.isFinite`, `Number.isSafeInteger`, raw-domain bounds checking prior to FTZ flushing, `Float64Array` buffer and alias validation, `Map`-backed lookup structures (CWE-1321), and transactional atomicity.
