# MIDI Core (`midicore`)

`midicore` is a standalone Go 1.26 module with zero external dependencies
implementing MIDI 1.0 Channel Voice / SysEx / Meta messages, MIDI Polyphonic
Expression (MPE), Standard MIDI File (SMF Type 0 / 1 / 2) parsing and
encoding, and exact 128-bit integer tempo-map timing conversions.

The normative contract is [DAW03](../../../specs/DAW03-midi-mpe-smf-core.md)
and the formal Warrant v1 specification is
[`midi-core.warrant`](./midi-core.warrant).

## Features

- **Strict 4-Byte VLQ Codec**: `EncodeVLQ`, `EncodeVLQInto`, `DecodeVLQ`,
  `DecodeVLQChecked` strictly enforcing the 28-bit domain (`0..=0x0FFF_FFFF`)
  and rejecting >4-byte continuation chains (`ErrVLQTooLong`), truncated
  streams (`ErrUnexpectedEOF`), and overflow (`ErrVLQOverflow`).
- **MIDI 1.0 & MPE Expression**: `ChannelMessage`, `MetaEvent`, `MidiEvent`,
  `MpeZoneConfig`, `MpeConfiguration`, `MpeProcessor` (per-channel note,
  14-bit pitch bend, CC74 slide, pressure, RPN `0x0006` MCM, RPN `0x0000`
  pitch-bend sensitivity, NRPN clearing), `MpePitchBendCentsX1000`,
  `MpeNoteFrequencyHz`, `SemitonesToPitchBend14`, and `EncodeMeendGlide`.
- **Iterative SMF Parser & Encoder**: `ParseSMF` and `EncodeSMF` for SMF Type 0,
  1, and 2 with PPQN and SMPTE divisions, strict running-status clearing on
  SysEx/Meta, `EndOfTrack` enforcement, and pre-allocation length bounds
  (`MaxMIDIBytes`, `MaxTracks`, `MaxEvents`, `MaxSysExBytes`, `MaxMetaBytes`).
- **Exact Integer Tempo Map**: `TempoMap`, `TicksToMicrosChecked`,
  `TicksToSamplesChecked`, `MicrosToTicksChecked`, `SamplesToTicksChecked`,
  and `BPMToUsPerQuarter` using `math/bits` 128-bit checked arithmetic.

## Usage

```go
package main

import (
	midicore "github.com/adhithyan15/coding-adventures/code/packages/go/midi-core"
)

func example() error {
	track := midicore.MidiTrack{
		Events: []midicore.MidiEvent{
			{DeltaTicks: 0, Kind: midicore.NewChannelEventKind(midicore.NewNoteOn(0, 60, 100))},
			{DeltaTicks: 480, Kind: midicore.NewChannelEventKind(midicore.NewNoteOff(0, 60, 0))},
			{DeltaTicks: 0, Kind: midicore.NewMetaEventKind(0x2F, nil)},
		},
	}
	file, err := midicore.NewMidiFile(midicore.SmfSingleTrack, midicore.NewTicksPerQuarter(480), []midicore.MidiTrack{track})
	if err != nil {
		return err
	}
	raw, err := midicore.EncodeSMF(file)
	if err != nil {
		return err
	}
	_, err = midicore.ParseSMF(raw)
	return err
}
```

## Verification

```sh
go vet ./...
go test -race -count=1 ./...
go test -count=1 -cover ./...
```
