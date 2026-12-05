# daw-envelope-lfo (C)

**DAW01 Envelope, LFO, Parameter Smoother & Acyclic Modulation Matrix** — pure ISO C17.
A faithful port of the [`daw-envelope-lfo`](../../rust/daw-envelope-lfo) crate with zero `<math.h>` / `-lm` dependency.

## Features

- **DAHDSR Envelope** (`daw_el_dahdsr_t`): 6-stage generator with `Linear`, `Exponential`, and `Logarithmic` curves and `Retrigger`, `Legato`, and `Steal` modes.
- **Multi-Stage Breakpoint Envelope** (`daw_el_mseg_t`): Up to `32` monotonic breakpoints with sustain index and non-zero-length loop range.
- **LFO Engine** (`daw_el_lfo_t`): `Sine`, `Triangle`, `SawUp`, `SawDown`, `Square`, and SplitMix64 `SampleAndHold` with Hz or TempoSync rates and `Bipolar` / `Unipolar` polarity.
- **Parameter Smoothers** (`daw_el_one_pole_smoother_t`, `daw_el_linear_ramp_smoother_t`): Zipper-free smoothing with FTZ (`1.0e-30`) and `-0.0` canonicalization.
- **Acyclic Modulation Matrix** (`daw_el_mod_matrix_t`): Up to `128` nodes and `128` routes with iterative Kahn topological sorting and fail-closed cycle rejection.

## Building

```sh
sh BUILD
```
