# coding-adventures-indian-percussion

Pure Python parity port of `IND04` (`indian-percussion`): physical modal-membrane and coupled Helmholtz air-cavity synthesizers for six classical and folk Indian percussion instruments, paired with a deterministic zero-regex *Bol* parser and tempo-locked *Tala* renderer.

## Features

- **Tabla (`Tabla`, `Dayan`, `Bayan`)**: *Syahi*-loaded harmonic modal *Dayan* (`Na`/`Ta`, `Tin`, `Tun`, `Te`/`Ti`, `Re`), Helmholtz-coupled kettle *Bayan* with heel-pressure *meend* (`Ge`/`Ghe`, `Ke`/`Ka`, `Kat`), and compound strokes (`Dha`, `Dhin`, `Tit`, `Tirakit`).
- **Mridangam (`Mridangam`) & Pakhawaj (`Pakhawaj`)**: Double-headed barrel drums combining *soru*/*syahi* treble harmonics and flour/*atta*-loaded deep pitch-drop bass + *chapu* / *gumki* / *thom* / *tha* / *nam* / *dhin*.
- **Ghatam (`Ghatam`)**: Baked-clay pot with coupled Helmholtz mouth-cavity air resonance, *gumki* occlusion bend, and bright ceramic shell partials.
- **Kanjira (`Kanjira`)**: Lizard-skin frame drum with finger-pressure pitch-bend and deterministic `SplitMix64`-driven metallic *ghungroo* burst resonator.
- **Dholak (`Dholak`)**: Folk barrel drum with crisp *chaati* treble membrane and pitch-bent *dugga* bass head.
- **Deterministic *Bol* Parser & *Tala* Renderer (`parse_bols`, `TalaRenderer`)**: Bounded iterative parser (`MAX_BOL_BYTES = 16_384`, `MAX_BOL_TOKENS = 2_048`, `MAX_SUBDIV = 16`, `MAX_GROUP_DEPTH = 4`, zero regexes, zero recursion) and tempo-locked `TalaRenderer` (`[20.0, 400.0]` BPM).
- **Zero-CVE Pure Computation**: Pure Python stdlib only, strict `bool`/huge-int/`NaN`/`Inf`/subnormal rejection, FTZ (`1.0e-30`) canonicalization, strict passive pole stability (`|p| <= 0.9999 < 1`), transactional atomicity, and `capabilities: []`.

## Usage

```python
from indian_percussion import (
    PercussionInstrument,
    Tabla,
    TablaConfig,
    TablaStroke,
    TalaRenderer,
    parse_bols,
)

tabla = Tabla(48_000.0, TablaConfig())
tabla.trigger(TablaStroke.DHA, 0.9)
buf = [0.0] * 1024
tabla.render_block(buf)

seq = parse_bols("Dha Dhin Dhin Dha | Dha Tin Tin Ta")
inst = PercussionInstrument.tabla_default(48_000.0)
renderer = TalaRenderer(48_000.0, 120.0, "Dha Dhin Dhin Dha | Dha Tin Tin Ta", True, inst)
renderer.render_block(buf)
```
