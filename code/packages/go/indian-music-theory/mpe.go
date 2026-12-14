package indianmusictheory

import (
	"fmt"
	"math"
)

// Self-Contained MIDI 1.0 / MPE Event Exporter (IND01).
//
// Exports microtonal Indian classical performances and ornament trajectories
// as standard MIDI Polyphonic Expression (MPE) byte streams:
//   - Master Channel (0 / MIDI Ch 1) MPE Configuration Message (MCM, RPN 00 06)
//     and Pitch Bend Sensitivity (RPN 00 00, default +-48 semitones).
//   - Member Channels (1..=15 / MIDI Ch 2..16) with per-note Note-On, 14-bit
//     Pitch Bend (0xE0..0xEF), CC74 Slide/Timbre (0xB0..0xBF), Channel
//     Pressure (0xD0..0xDF), and Note-Off (0x80..0x8F).
//   - Strict output bounds (MaxMPEEvents, MaxMPEBytes) preventing CWE-400.

const (
	// DefaultMPEBendRangeSemitones is +-48 semitones = +-4800 cents.
	DefaultMPEBendRangeSemitones uint8 = 48
	// MaxMPEBendRangeSemitones is +-96 semitones.
	MaxMPEBendRangeSemitones uint8 = 96
	// MIDIPitchBendCenter is the neutral 14-bit center value (0x2000 = 8192).
	MIDIPitchBendCenter uint16 = 8192
	// MIDIPitchBendMax is the maximum 14-bit MIDI Pitch Bend value (0x3FFF = 16383).
	MIDIPitchBendMax uint16 = 16383
	// MaxMPEEvents is the maximum MPE events exported in a single stream (CWE-400).
	MaxMPEEvents = 65_536
	// MaxMPEBytes is the maximum serialized MIDI 1.0 byte length emitted by EncodeMIDIMessages (CWE-400).
	MaxMPEBytes = 1_048_576
)

// PitchBend14 wraps a validated 14-bit MIDI Pitch Bend value in [0, 16383] (Warrant-bound composite).
type PitchBend14 struct {
	Value uint16
}

// MpePitchBend14BitRecord converts a signed integer cent offset to PitchBend14 (Warrant-bound).
func MpePitchBend14BitRecord(cents int64, bendRangeSemitones uint8) (PitchBend14, error) {
	v, err := MpePitchBend14Bit(cents, bendRangeSemitones)
	if err != nil {
		return PitchBend14{}, err
	}
	return PitchBend14{Value: v}, nil
}

// MpePitchBend14Bit converts a signed integer cent offset to a 14-bit MIDI Pitch Bend value [0, 16383].
// Rejects bendRangeSemitones == 0 or > 96, and rejects |cents| > bendRangeSemitones * 100.
func MpePitchBend14Bit(cents int64, bendRangeSemitones uint8) (uint16, error) {
	if bendRangeSemitones == 0 || bendRangeSemitones > MaxMPEBendRangeSemitones {
		return 0, NewInvalidInputError(fmt.Sprintf("bend_range_semitones must be in 1..=%d, got %d", MaxMPEBendRangeSemitones, bendRangeSemitones))
	}
	maxCents := int64(bendRangeSemitones) * 100
	if cents < -maxCents || cents > maxCents {
		return 0, NewInvalidInputError(fmt.Sprintf("cents %d out of range [-%d, %d]", cents, maxCents, maxCents))
	}
	delta := (cents * 8192) / maxCents
	raw := 8192 + delta
	if raw < 0 {
		raw = 0
	} else if raw > int64(MIDIPitchBendMax) {
		raw = int64(MIDIPitchBendMax)
	}
	return uint16(raw), nil
}

// MpePitchBend14BitFloat64 converts a finite floating-point cent offset to a 14-bit MIDI Pitch Bend value [0, 16383].
func MpePitchBend14BitFloat64(cents float64, bendRangeSemitones uint8) (uint16, error) {
	if !isFinite(cents) {
		return 0, NewInvalidInputError("cents must be finite")
	}
	if bendRangeSemitones == 0 || bendRangeSemitones > MaxMPEBendRangeSemitones {
		return 0, NewInvalidInputError(fmt.Sprintf("bend_range_semitones must be in 1..=%d, got %d", MaxMPEBendRangeSemitones, bendRangeSemitones))
	}
	maxCents := float64(bendRangeSemitones) * 100.0
	if math.Abs(cents) > maxCents {
		return 0, NewInvalidInputError(fmt.Sprintf("cents %g exceeds +-%g", cents, maxCents))
	}
	scaled := math.Round(8192.0 + (cents/maxCents)*8192.0)
	if scaled <= 0.0 {
		return 0, nil
	}
	if scaled >= float64(MIDIPitchBendMax) {
		return MIDIPitchBendMax, nil
	}
	return uint16(scaled), nil
}

// MpeEventKind identifies the variant of an MpeEvent.
type MpeEventKind uint8

const (
	MpeEventConfiguration MpeEventKind = iota
	MpeEventRpnPitchBendRange
	MpeEventNoteOn
	MpeEventNoteOff
	MpeEventPitchBend
	MpeEventSlideCC74
	MpeEventChannelPressure
)

// MpeEvent represents a standard MIDI 1.0 / MPE channel event.
type MpeEvent struct {
	Kind           MpeEventKind
	Channel        uint8
	MasterChannel  uint8
	MemberChannels uint8
	Semitones      uint8
	Cents          uint8
	Note           uint8
	Velocity       uint8
	Value14Bit     uint16
	Value          uint8
}

// NewMpeConfigEvent constructs an MpeEventConfiguration event.
func NewMpeConfigEvent(masterChannel, memberChannels uint8) MpeEvent {
	return MpeEvent{Kind: MpeEventConfiguration, MasterChannel: masterChannel, MemberChannels: memberChannels}
}

// NewMpeRpnBendRangeEvent constructs an MpeEventRpnPitchBendRange event.
func NewMpeRpnBendRangeEvent(channel, semitones, cents uint8) MpeEvent {
	return MpeEvent{Kind: MpeEventRpnPitchBendRange, Channel: channel, Semitones: semitones, Cents: cents}
}

// NewMpeNoteOnEvent constructs an MpeEventNoteOn event.
func NewMpeNoteOnEvent(channel, note, velocity uint8) MpeEvent {
	return MpeEvent{Kind: MpeEventNoteOn, Channel: channel, Note: note, Velocity: velocity}
}

// NewMpeNoteOffEvent constructs an MpeEventNoteOff event.
func NewMpeNoteOffEvent(channel, note, velocity uint8) MpeEvent {
	return MpeEvent{Kind: MpeEventNoteOff, Channel: channel, Note: note, Velocity: velocity}
}

// NewMpePitchBendEvent constructs an MpeEventPitchBend event.
func NewMpePitchBendEvent(channel uint8, value14Bit uint16) MpeEvent {
	return MpeEvent{Kind: MpeEventPitchBend, Channel: channel, Value14Bit: value14Bit}
}

// NewMpeSlideCC74Event constructs an MpeEventSlideCC74 event.
func NewMpeSlideCC74Event(channel, value uint8) MpeEvent {
	return MpeEvent{Kind: MpeEventSlideCC74, Channel: channel, Value: value}
}

// NewMpeChannelPressureEvent constructs an MpeEventChannelPressure event.
func NewMpeChannelPressureEvent(channel, value uint8) MpeEvent {
	return MpeEvent{Kind: MpeEventChannelPressure, Channel: channel, Value: value}
}

func validateChannel(ch uint8) (uint8, error) {
	if ch > 15 {
		return 0, NewInvalidInputError(fmt.Sprintf("MIDI channel must be in 0..=15, got %d", ch))
	}
	return ch, nil
}

func validateData7(name string, val uint8) (uint8, error) {
	if val > 127 {
		return 0, NewInvalidInputError(fmt.Sprintf("%s must be in 0..=127, got %d", name, val))
	}
	return val, nil
}

// ConfigureLowerZone emits Lower-Zone MPE configuration and +-bendRangeSemitones sensitivity setup events.
func ConfigureLowerZone(memberChannels, bendRangeSemitones uint8) ([]MpeEvent, error) {
	if memberChannels == 0 || memberChannels > 15 {
		return nil, NewInvalidInputError(fmt.Sprintf("MPE lower-zone member_channels must be in 1..=15, got %d", memberChannels))
	}
	if bendRangeSemitones == 0 || bendRangeSemitones > MaxMPEBendRangeSemitones {
		return nil, NewInvalidInputError(fmt.Sprintf("bend_range_semitones must be in 1..=%d, got %d", MaxMPEBendRangeSemitones, bendRangeSemitones))
	}
	events := make([]MpeEvent, 0, 2+int(memberChannels))
	events = append(events,
		NewMpeConfigEvent(0, memberChannels),
		NewMpeRpnBendRangeEvent(0, 2, 0),
	)
	for ch := uint8(1); ch <= memberChannels; ch++ {
		events = append(events, NewMpeRpnBendRangeEvent(ch, bendRangeSemitones, 0))
	}
	return events, nil
}

// ExportOrnamentNote converts an ornament CurvePoint slice into a bounded sequence of MPE channel events.
func ExportOrnamentNote(
	memberChannel uint8,
	baseMIDINote uint8,
	velocity uint8,
	curve []CurvePoint,
	bendRangeSemitones uint8,
) ([]MpeEvent, error) {
	if memberChannel == 0 || memberChannel > 15 {
		return nil, NewInvalidInputError(fmt.Sprintf("MPE member_channel must be in 1..=15, got %d", memberChannel))
	}
	if _, err := validateData7("base_midi_note", baseMIDINote); err != nil {
		return nil, err
	}
	if _, err := validateData7("velocity", velocity); err != nil {
		return nil, err
	}
	if len(curve) == 0 {
		return nil, NewInvalidInputError("ornament curve cannot be empty")
	}
	// 3 initial/final events (initial PitchBend + NoteOn + NoteOff) + 3 events per curve point.
	if len(curve) > (MaxMPEEvents-3)/3 {
		return nil, NewCapacityExceededError(fmt.Sprintf("exported event count exceeds MAX_MPE_EVENTS (%d)", MaxMPEEvents))
	}
	estimatedEvents := len(curve)*3 + 3

	firstBend, err := MpePitchBend14BitFloat64(curve[0].PitchCents, bendRangeSemitones)
	if err != nil {
		return nil, err
	}
	events := make([]MpeEvent, 0, estimatedEvents)
	events = append(events,
		NewMpePitchBendEvent(memberChannel, firstBend),
		NewMpeNoteOnEvent(memberChannel, baseMIDINote, velocity),
	)
	for _, pt := range curve {
		bend, err := MpePitchBend14BitFloat64(pt.PitchCents, bendRangeSemitones)
		if err != nil {
			return nil, err
		}
		cc74, err := validateData7("timbre_cc74", pt.TimbreCC74)
		if err != nil {
			return nil, err
		}
		press, err := validateData7("pressure", pt.Pressure)
		if err != nil {
			return nil, err
		}
		events = append(events,
			NewMpePitchBendEvent(memberChannel, bend),
			NewMpeSlideCC74Event(memberChannel, cc74),
			NewMpeChannelPressureEvent(memberChannel, press),
		)
	}
	events = append(events, NewMpeNoteOffEvent(memberChannel, baseMIDINote, 0))
	return events, nil
}

func appendCheckedMIDIBytes(buf *[]byte, chunk ...byte) error {
	if len(*buf) > MaxMPEBytes-len(chunk) {
		return NewCapacityExceededError(fmt.Sprintf("MIDI byte stream exceeds MAX_MPE_BYTES (%d)", MaxMPEBytes))
	}
	*buf = append(*buf, chunk...)
	return nil
}

// EncodeMIDIMessages encodes a slice of MpeEvents into standard MIDI 1.0 channel voice bytes (bounded).
func EncodeMIDIMessages(events []MpeEvent) ([]byte, error) {
	if len(events) > MaxMPEEvents {
		return nil, NewCapacityExceededError(fmt.Sprintf("event count %d exceeds MAX_MPE_EVENTS (%d)", len(events), MaxMPEEvents))
	}
	initCap := min(len(events)*3, MaxMPEBytes)
	out := make([]byte, 0, initCap)

	for _, ev := range events {
		switch ev.Kind {
		case MpeEventConfiguration:
			if ev.MasterChannel != 0 && ev.MasterChannel != 15 {
				return nil, NewInvalidInputError("MPE master_channel must be 0 or 15")
			}
			if ev.MemberChannels > 15 {
				return nil, NewInvalidInputError("member_channels must be in 0..=15")
			}
			if err := appendCheckedMIDIBytes(&out,
				0xB0|ev.MasterChannel, 101, 0,
				0xB0|ev.MasterChannel, 100, 6,
				0xB0|ev.MasterChannel, 6, ev.MemberChannels,
			); err != nil {
				return nil, err
			}
		case MpeEventRpnPitchBendRange:
			ch, err := validateChannel(ev.Channel)
			if err != nil {
				return nil, err
			}
			st, err := validateData7("semitones", ev.Semitones)
			if err != nil {
				return nil, err
			}
			ct, err := validateData7("cents", ev.Cents)
			if err != nil {
				return nil, err
			}
			if err := appendCheckedMIDIBytes(&out,
				0xB0|ch, 101, 0,
				0xB0|ch, 100, 0,
				0xB0|ch, 6, st,
				0xB0|ch, 38, ct,
			); err != nil {
				return nil, err
			}
		case MpeEventNoteOn:
			ch, err := validateChannel(ev.Channel)
			if err != nil {
				return nil, err
			}
			n, err := validateData7("note", ev.Note)
			if err != nil {
				return nil, err
			}
			v, err := validateData7("velocity", ev.Velocity)
			if err != nil {
				return nil, err
			}
			if err := appendCheckedMIDIBytes(&out, 0x90|ch, n, v); err != nil {
				return nil, err
			}
		case MpeEventNoteOff:
			ch, err := validateChannel(ev.Channel)
			if err != nil {
				return nil, err
			}
			n, err := validateData7("note", ev.Note)
			if err != nil {
				return nil, err
			}
			v, err := validateData7("velocity", ev.Velocity)
			if err != nil {
				return nil, err
			}
			if err := appendCheckedMIDIBytes(&out, 0x80|ch, n, v); err != nil {
				return nil, err
			}
		case MpeEventPitchBend:
			ch, err := validateChannel(ev.Channel)
			if err != nil {
				return nil, err
			}
			if ev.Value14Bit > MIDIPitchBendMax {
				return nil, NewInvalidInputError(fmt.Sprintf("14-bit pitch bend %d exceeds %d", ev.Value14Bit, MIDIPitchBendMax))
			}
			lsb := byte(ev.Value14Bit & 0x7F)
			msb := byte((ev.Value14Bit >> 7) & 0x7F)
			if err := appendCheckedMIDIBytes(&out, 0xE0|ch, lsb, msb); err != nil {
				return nil, err
			}
		case MpeEventSlideCC74:
			ch, err := validateChannel(ev.Channel)
			if err != nil {
				return nil, err
			}
			val, err := validateData7("cc74", ev.Value)
			if err != nil {
				return nil, err
			}
			if err := appendCheckedMIDIBytes(&out, 0xB0|ch, 74, val); err != nil {
				return nil, err
			}
		case MpeEventChannelPressure:
			ch, err := validateChannel(ev.Channel)
			if err != nil {
				return nil, err
			}
			val, err := validateData7("pressure", ev.Value)
			if err != nil {
				return nil, err
			}
			if err := appendCheckedMIDIBytes(&out, 0xD0|ch, val); err != nil {
				return nil, err
			}
		default:
			return nil, NewInvalidInputError(fmt.Sprintf("unknown MpeEventKind %d", ev.Kind))
		}
	}
	return out, nil
}
