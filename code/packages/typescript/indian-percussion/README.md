# @coding-adventures/indian-percussion

Pure, deterministic, zero-dependency physical modal-membrane and coupled Helmholtz air-cavity synthesizers for Indian percussion (`IND04`), paired with a deterministic zero-regex *Bol* notation parser and tempo-locked *Tala* audio renderer (`Float64Array` / `Uint8Array`):

- **Tabla** (`Tabla`, `Dayan`, `Bayan`): *syahi*-loaded harmonic modal membrane (`Na`/`Ta`, `Tin`, `Tun`, `Te`/`Ti`, `Re`), bass kettle membrane + Helmholtz cavity + heel-pressure *meend* (`Ge`/`Ghe`, `Ke`/`Ka`, `Kat`), and compound strokes (`Dha`, `Dhin`, `Tit`, `Tirakit`).
- **Mridangam** & **Pakhawaj** (`Mridangam`, `Pakhawaj`): double-headed barrel drums with *soru*/*syahi* treble modes, flour/*atta*-loaded bass pitch-drop modes, *chapu*, *gumki*, *tha*, *nam*, *dhin*, and *thom*.
- **Ghatam** (`Ghatam`): clay pot with coupled Helmholtz air-cavity resonance, *gumki* aperture modulation, and bright ceramic shell partials (`Tha`, `Ki`, `Ta`, `Nam`, `Gumki`).
- **Kanjira** (`Kanjira`): lizard-skin frame drum with finger-pressure pitch-bend and metallic *ghungroo*/*jingle* burst resonator.
- **Dholak** (`Dholak`): folk barrel drum with crisp *chaati* treble membrane and *dugga* bass pitch-bend.
- **Bol Parser & Tala Renderer** (`parseBols`, `TalaRenderer`): bounded iterative zero-regex parser (`MAX_BOL_BYTES = 16_384`, `MAX_BOL_TOKENS = 2_048`) and tempo-locked renderer (`20.0..=400.0` BPM, `MAX_BLOCK_SAMPLES = 4_096`).

## Verification

```bash
npm ci --silent
npm run build
npm test
node ../ca-capability-analyzer/bin/cli.mjs --strict --dir .
```
