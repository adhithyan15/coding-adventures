# daw-envelope-lfo (C++)

**DAW01 Envelope, LFO, Parameter Smoother & Acyclic Modulation Matrix** — header-only pure ISO C++17.
A faithful port of the [`daw-envelope-lfo`](../../rust/daw-envelope-lfo) crate in `namespace ca::daw_envelope_lfo`.

## Features

- **DAHDSR Envelope** (`DahdsrEnvelope`): 6-stage generator with `Linear`, `Exponential`, and `Logarithmic` curves and `Retrigger`, `Legato`, and `Steal` modes.
- **Multi-Stage Breakpoint Envelope** (`MsegEnvelope`): Up to `32` monotonic breakpoints with sustain index and non-zero-length loop range.
- **LFO Engine** (`LfoEngine`): `Sine`, `Triangle`, `SawUp`, `SawDown`, `Square`, and SplitMix64 `SampleAndHold` with Hz or TempoSync rates and `Bipolar` / `Unipolar` polarity.
- **Parameter Smoothers** (`OnePoleSmoother`, `LinearRampSmoother`): Zipper-free smoothing with FTZ (`1.0e-30`) and `-0.0` canonicalization.
- **Acyclic Modulation Matrix** (`ModulationMatrix`): Up to `128` nodes and `128` routes with iterative Kahn topological sorting and fail-closed cycle rejection.

## Building

```sh
sh BUILD
```
