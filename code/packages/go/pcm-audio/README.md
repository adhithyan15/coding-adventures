# pcm-audio

`pcmaudio` is a standalone Go 1.26 leaf package implementing Pulse Code
Modulation (PCM) audio containers, asymmetric 16-bit quantization/clamping,
WAV size accounting, and secure RIFF/WAVE serialization and parsing (`MUS01`
Stage 5).

## Overview

In the note-to-sound signal chain:

```text
typed note -> frequency -> oscillator -> sampler -> PCM audio -> DAC -> speaker
```

`pcmaudio` sits at the boundary between normalized continuous floating-point
samples (`[-1.0, 1.0]`) and discrete signed 16-bit two's-complement integers
(`[-32768, 32767]`), and provides canonical RIFF/WAVE framing around those
samples.

## Usage

```go
package main

import (
    pcmaudio "github.com/adhithyan15/coding-adventures/code/packages/go/pcm-audio"
)

func roundTrip() (pcmaudio.PcmAudio, error) {
    format := pcmaudio.DefaultPcmFormat() // 44.1 kHz, mono, 16-bit
    samples := []float64{0.0, 0.5, -0.5, 1.0}

    audio, err := pcmaudio.FromFloat64Slice(samples, format, 0.0)
    if err != nil {
        return pcmaudio.PcmAudio{}, err
    }

    wavBytes, err := audio.ToWAVBytes()
    if err != nil {
        return pcmaudio.PcmAudio{}, err
    }

    return pcmaudio.FromWAVBytes(wavBytes)
}
```

## Security and Verification Invariants

- **Zero external dependencies**: Go standard library only.
- **Zero ambient authority**: empty `capabilities` in
  `required_capabilities.json`; no `os`, `net`, `io/fs`, `reflect`, `time`,
  `math/rand`, `crypto/rand`, `unsafe`, `regexp`, or `fmt.Print*`.
- **CWE-400 (Resource Exhaustion)**: strict upfront bounds
  (`MaxSampleRateHz = 192000.0`, `MaxDurationSeconds = 60.0`,
  `MaxSamples = 16777216`, `MaxChannels = 8`, `MaxWAVBytes = 67108864`).
  `FromWAVBytes` verifies declared chunk sizes against actual slice bounds
  before allocating.
- **CWE-190 / CWE-369**: checked integer arithmetic before allocations and
  strict zero-divisor guards in format/grid/WAV math.
- **Finite & FTZ DSP outputs**: rejects `NaN`/`±Inf` inputs fail-closed and
  flushes denormal floating outputs (`|x| < 1e-30`) and `-0.0` to `+0.0`.
- **Warrant contract**: `pcm-audio.warrant` is kept byte-identical to
  `code/specs/pcm-audio.warrant`.

## Verification

```sh
go vet ./...
go test -race -count=1 ./...
go test -count=1 -cover ./...
```
