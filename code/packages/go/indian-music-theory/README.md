# Indian Music Theory (`indianmusictheory`)

`indianmusictheory` is a standalone Go 1.26 module with zero external
dependencies modeling Hindustani and Carnatic classical music theory along with
microtonal ornament trajectories and MIDI Polyphonic Expression (MPE) export.

The normative contract is [IND01](../../../specs/IND01-indian-music-theory-shruti-raga-tala.md)
and the formal Warrant v1 specification is
[`indian-music-theory.warrant`](./indian-music-theory.warrant).

## Features

- **Exact-Rational 22-Shruti Engine**: `RationalRatio`, `GcdU64`, `GcdU128`,
  `ShrutiRatio`, `ShrutiInfoByIndex`, `ShrutiFrequencyHz` using checked 64/128-bit
  rational arithmetic and iterative Euclidean GCD reduction.
- **Bounded, Zero-Regex Scala (`.scl`) Parser & Exporter**: `ParseSCL` and
  `Export22ShrutiSCL` enforcing `MaxSCLBytes = 65_536` and `MaxSCLDegrees = 128`
  without regular expressions (`CWE-1333`).
- **10 Thaats, 72 Melakartas, 17 Canonical Ragas**: `GetThaatInfo`,
  `GetMelakartaSwaras`, `GetMelakartaInfo`, `CanonicalRagas`, `GetRaga`,
  `FindRagaByName` with *Aroha*, *Avaroha*, *Vadi*, *Samvadi*, *Pakad*, and
  per-swara 22-Shruti frequencies.
- **12 Canonical Talas & Deterministic Tihai Solver**: `CanonicalTalas`,
  `GetTala`, `TihaiSolve`, `FindTihaiCandidates` with *Vibhag*/*Anga*,
  *Sam*/*Tali*/*Khali*, *Laya*, and *Layakari* rational speed multipliers.
- **Microtonal Ornaments & MPE Export**: `GenerateMeendCurve`,
  `GenerateGamakaCurve`, `GenerateAndolanCurve`, `GenerateKanSwarCurve`,
  `MpePitchBend14Bit`, `ConfigureLowerZone`, `ExportOrnamentNote`, and
  `EncodeMIDIMessages`.

## Usage

```go
package main

import (
	imt "github.com/adhithyan15/coding-adventures/code/packages/go/indian-music-theory"
)

func example() error {
	raga, err := imt.FindRagaByName("Yaman")
	if err != nil {
		return err
	}
	freqs, err := raga.ArohaFrequenciesHz(imt.DefaultSaHz)
	if err != nil || len(freqs) == 0 {
		return err
	}
	_, err = imt.TihaiSolve(16, 5, 1)
	return err
}
```

## Verification

```sh
go vet ./...
go test -race -count=1 ./...
go test -count=1 -cover ./...
```
