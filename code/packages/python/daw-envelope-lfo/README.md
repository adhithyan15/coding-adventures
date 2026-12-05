# coding-adventures-daw-envelope-lfo

Pure Python parity port of `DAW01` (`daw-envelope-lfo`): DAHDSR envelope, multi-stage breakpoint envelope (MSEG), tempo-synced and deterministic Sample-and-Hold LFO engine, zipper-free parameter smoothers, and acyclic modulation matrix.

## Features

- **DAHDSR Envelope (`DahdsrEnvelope`)**: 6-stage (`Delay -> Attack -> Hold -> Decay -> Sustain -> Release`) envelope with `Linear`, `Exponential`, and `Logarithmic` curve shaping and `Retrigger`, `Legato`, and `Steal` trigger modes.
- **Multi-Stage Breakpoint Envelope (`MsegEnvelope`)**: Up to `MAX_STAGES = 32` monotonic breakpoints with per-segment curve shaping, optional sustain index, and optional loop range.
- **LFO Engine (`LfoEngine`)**: `Sine`, `Triangle`, `SawUp`, `SawDown`, `Square`, and deterministic `SplitMix64` `SampleAndHold`, supporting free-running Hz and tempo-synced (`BPM` + `TempoDivision`) rates.
- **Parameter Smoothers (`OnePoleSmoother`, `LinearRampSmoother`)**: Zipper-free smoothing with FTZ (`1.0e-30`) denormal flushing and overflow-safe extreme-range stepping.
- **Acyclic Modulation Matrix (`ModulationMatrix`)**: Up to `MAX_MOD_NODES = 128` nodes and `MAX_MOD_ROUTES = 128` routes with iterative Kahn topological sort rejecting cycles fail-closed (**CWE-674 / CWE-835**).
- **Zero-CVE Pure Computation**: Zero third-party runtime dependencies, zero regexes (**CWE-1333**), zero recursion (**CWE-674**), explicit `u64`/`u16` range bounds (**CWE-190**), and `capabilities: []`.

## Usage

```python
from daw_envelope_lfo import (
    DahdsrConfig,
    DahdsrEnvelope,
    LfoConfig,
    LfoEngine,
    ModRoute,
    ModulationMatrix,
)

env = DahdsrEnvelope(48_000.0, DahdsrConfig())
env.note_on()
block = [0.0] * 128
env.process_block(block)

lfo = LfoEngine(48_000.0, LfoConfig())
mod_val = lfo.next_sample()

mat = ModulationMatrix(2)
mat.add_route(ModRoute(source=0, target=1, depth=0.5, bipolar=True))
out = [0.0, 0.0]
mat.evaluate([mod_val, 0.2], out)
```
