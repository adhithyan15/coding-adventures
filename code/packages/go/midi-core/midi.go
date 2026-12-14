package midicore

import "fmt"

// MIDI 1.0 channel voice, SysEx, and Meta event types (DAW03).
//
// In MIDI 1.0 wire framing, every status byte has bit 7 set (>= 0x80) and every
// data byte has bit 7 clear (0x00..=0x7F). Enforcing that invariant on every
// encode and decode boundary prevents status/data desynchronization when tracks
// are spliced or re-serialized.

// ValidateChannel checks that a 0-based MIDI channel index is in 0..=15.
func ValidateChannel(channel uint8) (uint8, error) {
	if channel > 15 {
		return 0, errInvalidParameter("channel", fmt.Sprintf("MIDI channel %d out of range 0..=15", channel))
	}
	return channel, nil
}

// ValidateData7 checks that a 7-bit MIDI data value is in 0..=127.
func ValidateData7(field string, value uint8) (uint8, error) {
	if value > 127 {
		return 0, errInvalidParameter(field, fmt.Sprintf("7-bit MIDI value %d out of range 0..=127", value))
	}
	return value, nil
}

// ValidatePitchBend14 checks that a 14-bit MIDI pitch-bend value is in 0..=16383.
func ValidatePitchBend14(value uint16) (uint16, error) {
	if value > PitchBendMax {
		return 0, errInvalidParameter("pitch_bend", fmt.Sprintf("14-bit pitch bend %d out of range 0..=%d", value, PitchBendMax))
	}
	return value, nil
}

// ChannelMessageKind identifies the 7 MIDI 1.0 Channel Voice message types (0x80..=0xEF).
type ChannelMessageKind uint8

const (
	ChannelNoteOff ChannelMessageKind = iota
	ChannelNoteOn
	ChannelPolyAftertouch
	ChannelControlChange
	ChannelProgramChange
	ChannelChannelPressure
	ChannelPitchBend
)

// ChannelMessage represents a strongly typed MIDI 1.0 Channel Voice message.
// Use the New* constructors or populate Kind and relevant fields directly;
// Validate() checks all active fields before encoding or processing.
type ChannelMessage struct {
	Kind       ChannelMessageKind
	Channel    uint8
	Note       uint8
	Velocity   uint8
	Pressure   uint8
	Controller uint8
	Value      uint8
	Program    uint8
	PitchBend  uint16
}

// NewNoteOff constructs a NoteOff (0x8n) ChannelMessage.
func NewNoteOff(channel, note, velocity uint8) ChannelMessage {
	return ChannelMessage{Kind: ChannelNoteOff, Channel: channel, Note: note, Velocity: velocity}
}

// NewNoteOn constructs a NoteOn (0x9n) ChannelMessage. Velocity 0 is preserved verbatim.
func NewNoteOn(channel, note, velocity uint8) ChannelMessage {
	return ChannelMessage{Kind: ChannelNoteOn, Channel: channel, Note: note, Velocity: velocity}
}

// NewPolyAftertouch constructs a Polyphonic Key Pressure (0xAn) ChannelMessage.
func NewPolyAftertouch(channel, note, pressure uint8) ChannelMessage {
	return ChannelMessage{Kind: ChannelPolyAftertouch, Channel: channel, Note: note, Pressure: pressure}
}

// NewControlChange constructs a Control Change (0xBn) ChannelMessage.
func NewControlChange(channel, controller, value uint8) ChannelMessage {
	return ChannelMessage{Kind: ChannelControlChange, Channel: channel, Controller: controller, Value: value}
}

// NewProgramChange constructs a Program Change (0xCn) ChannelMessage.
func NewProgramChange(channel, program uint8) ChannelMessage {
	return ChannelMessage{Kind: ChannelProgramChange, Channel: channel, Program: program}
}

// NewChannelPressure constructs a Channel Pressure / Aftertouch (0xDn) ChannelMessage.
func NewChannelPressure(channel, pressure uint8) ChannelMessage {
	return ChannelMessage{Kind: ChannelChannelPressure, Channel: channel, Pressure: pressure}
}

// NewPitchBend constructs a 14-bit Pitch Bend (0xEn) ChannelMessage centered at 8192.
func NewPitchBend(channel uint8, value uint16) ChannelMessage {
	return ChannelMessage{Kind: ChannelPitchBend, Channel: channel, PitchBend: value}
}

// Validate checks channel (<= 15), 7-bit data (<= 127), and 14-bit pitch bend (<= 16383).
func (m ChannelMessage) Validate() error {
	if _, err := ValidateChannel(m.Channel); err != nil {
		return err
	}
	switch m.Kind {
	case ChannelNoteOff:
		if _, err := ValidateData7("note", m.Note); err != nil {
			return err
		}
		if _, err := ValidateData7("velocity", m.Velocity); err != nil {
			return err
		}
	case ChannelNoteOn:
		if _, err := ValidateData7("note", m.Note); err != nil {
			return err
		}
		if _, err := ValidateData7("velocity", m.Velocity); err != nil {
			return err
		}
	case ChannelPolyAftertouch:
		if _, err := ValidateData7("note", m.Note); err != nil {
			return err
		}
		if _, err := ValidateData7("pressure", m.Pressure); err != nil {
			return err
		}
	case ChannelControlChange:
		if _, err := ValidateData7("controller", m.Controller); err != nil {
			return err
		}
		if _, err := ValidateData7("value", m.Value); err != nil {
			return err
		}
	case ChannelProgramChange:
		if _, err := ValidateData7("program", m.Program); err != nil {
			return err
		}
	case ChannelChannelPressure:
		if _, err := ValidateData7("pressure", m.Pressure); err != nil {
			return err
		}
	case ChannelPitchBend:
		if _, err := ValidatePitchBend14(m.PitchBend); err != nil {
			return err
		}
	default:
		return errInvalidParameter("channel_message_kind", fmt.Sprintf("unknown channel message kind %d", m.Kind))
	}
	return nil
}

// StatusByte returns the MIDI status byte (0x80..=0xEF) after validating the message.
func (m ChannelMessage) StatusByte() (uint8, error) {
	if err := m.Validate(); err != nil {
		return 0, err
	}
	switch m.Kind {
	case ChannelNoteOff:
		return 0x80 | m.Channel, nil
	case ChannelNoteOn:
		return 0x90 | m.Channel, nil
	case ChannelPolyAftertouch:
		return 0xA0 | m.Channel, nil
	case ChannelControlChange:
		return 0xB0 | m.Channel, nil
	case ChannelProgramChange:
		return 0xC0 | m.Channel, nil
	case ChannelChannelPressure:
		return 0xD0 | m.Channel, nil
	case ChannelPitchBend:
		return 0xE0 | m.Channel, nil
	default:
		return 0, errInvalidParameter("channel_message_kind", "unknown channel message kind")
	}
}

// EncodeInto appends the validated ChannelMessage (explicit status + data bytes) to *out.
func (m ChannelMessage) EncodeInto(out *[]byte) error {
	if out == nil {
		return errInvalidParameter("out", "output slice pointer must not be nil")
	}
	status, err := m.StatusByte()
	if err != nil {
		return err
	}
	switch m.Kind {
	case ChannelNoteOff, ChannelNoteOn:
		*out = append(*out, status, m.Note, m.Velocity)
	case ChannelPolyAftertouch:
		*out = append(*out, status, m.Note, m.Pressure)
	case ChannelControlChange:
		*out = append(*out, status, m.Controller, m.Value)
	case ChannelProgramChange:
		*out = append(*out, status, m.Program)
	case ChannelChannelPressure:
		*out = append(*out, status, m.Pressure)
	case ChannelPitchBend:
		lsb := byte(m.PitchBend & 0x7F)
		msb := byte((m.PitchBend >> 7) & 0x7F)
		*out = append(*out, status, lsb, msb)
	}
	return nil
}

// decodeChannelWithStatus decodes a channel voice message given a validated status byte (0x80..=0xEF).
func decodeChannelWithStatus(status uint8, data []byte, baseOffset int) (ChannelMessage, int, error) {
	kind := status & 0xF0
	channel := status & 0x0F
	switch kind {
	case 0x80, 0x90, 0xA0, 0xB0, 0xE0:
		if len(data) < 2 {
			return ChannelMessage{}, 0, errUnexpectedEOF("2-byte MIDI channel message")
		}
		d0 := data[0]
		d1 := data[1]
		if d0 >= 0x80 {
			return ChannelMessage{}, 0, errInvalidDataByte(d0, baseOffset)
		}
		if d1 >= 0x80 {
			return ChannelMessage{}, 0, errInvalidDataByte(d1, baseOffset+1)
		}
		var msg ChannelMessage
		switch kind {
		case 0x80:
			msg = NewNoteOff(channel, d0, d1)
		case 0x90:
			msg = NewNoteOn(channel, d0, d1)
		case 0xA0:
			msg = NewPolyAftertouch(channel, d0, d1)
		case 0xB0:
			msg = NewControlChange(channel, d0, d1)
		case 0xE0:
			msg = NewPitchBend(channel, uint16(d0)|(uint16(d1)<<7))
		}
		return msg, 2, nil
	case 0xC0, 0xD0:
		if len(data) < 1 {
			return ChannelMessage{}, 0, errUnexpectedEOF("1-byte MIDI channel message")
		}
		d0 := data[0]
		if d0 >= 0x80 {
			return ChannelMessage{}, 0, errInvalidDataByte(d0, baseOffset)
		}
		if kind == 0xC0 {
			return NewProgramChange(channel, d0), 1, nil
		}
		return NewChannelPressure(channel, d0), 1, nil
	default:
		return ChannelMessage{}, 0, errInvalidStatusByte(status, baseOffset)
	}
}

// SysExKind identifies the SMF SysEx framing prefix (0xF0 normal or 0xF7 escaped/continuation).
type SysExKind uint8

const (
	SysExF0 SysExKind = iota
	SysExF7
)

// MetaEventKind identifies structured SMF Meta event variants (0xFF <type> <len> <data...>).
type MetaEventKind uint8

const (
	MetaEndOfTrack MetaEventKind = iota
	MetaSetTempo
	MetaTimeSignature
	MetaKeySignature
	MetaTrackName
	MetaOther
)

// MetaEvent is a structured view of common SMF Meta events.
type MetaEvent struct {
	Kind                    MetaEventKind
	MicrosecondsPerQuarter  uint32
	Numerator               uint8
	DenominatorPow2         uint8
	ClocksPerClick          uint8
	ThirtySecondsPerQuarter uint8
	SharpsFlats             int8
	IsMinor                 bool
	MetaType                uint8
	Data                    []byte
}

// ToRaw validates and encodes a structured MetaEvent into (metaType, payload).
func (m MetaEvent) ToRaw() (uint8, []byte, error) {
	switch m.Kind {
	case MetaEndOfTrack:
		return 0x2F, []byte{}, nil
	case MetaSetTempo:
		us := m.MicrosecondsPerQuarter
		if us < MinTempoUsPerQuarter || us > MaxTempoUsPerQuarter {
			return 0, nil, errInvalidParameter(
				"microseconds_per_quarter",
				fmt.Sprintf("tempo %d out of 24-bit range %d..=%d", us, MinTempoUsPerQuarter, MaxTempoUsPerQuarter),
			)
		}
		return 0x51, []byte{byte(us >> 16), byte(us >> 8), byte(us)}, nil
	case MetaTimeSignature:
		return 0x58, []byte{m.Numerator, m.DenominatorPow2, m.ClocksPerClick, m.ThirtySecondsPerQuarter}, nil
	case MetaKeySignature:
		if m.SharpsFlats < -7 || m.SharpsFlats > 7 {
			return 0, nil, errInvalidParameter("sharps_flats", fmt.Sprintf("key signature sharps_flats %d out of -7..=7", m.SharpsFlats))
		}
		var mode byte
		if m.IsMinor {
			mode = 1
		}
		return 0x59, []byte{byte(m.SharpsFlats), mode}, nil
	case MetaTrackName:
		if len(m.Data) > MaxMetaBytes {
			return 0, nil, errLimitExceeded("MAX_META_BYTES", len(m.Data), MaxMetaBytes)
		}
		cp := make([]byte, len(m.Data))
		copy(cp, m.Data)
		return 0x03, cp, nil
	case MetaOther:
		if m.MetaType >= 0x80 {
			return 0, nil, errInvalidParameter("meta_type", fmt.Sprintf("SMF meta_type 0x%02X must be < 0x80", m.MetaType))
		}
		if len(m.Data) > MaxMetaBytes {
			return 0, nil, errLimitExceeded("MAX_META_BYTES", len(m.Data), MaxMetaBytes)
		}
		cp := make([]byte, len(m.Data))
		copy(cp, m.Data)
		return m.MetaType, cp, nil
	default:
		return 0, nil, errInvalidParameter("meta_event_kind", fmt.Sprintf("unknown meta event kind %d", m.Kind))
	}
}

// MetaEventFromRaw decodes a raw SMF Meta event (metaType, data) into a structured MetaEvent.
func MetaEventFromRaw(metaType uint8, data []byte) (MetaEvent, error) {
	if metaType >= 0x80 {
		return MetaEvent{}, errInvalidParameter("meta_type", fmt.Sprintf("SMF meta_type 0x%02X must be < 0x80", metaType))
	}
	if len(data) > MaxMetaBytes {
		return MetaEvent{}, errLimitExceeded("MAX_META_BYTES", len(data), MaxMetaBytes)
	}
	switch metaType {
	case 0x2F:
		if len(data) != 0 {
			return MetaEvent{}, errInvalidParameter("end_of_track", fmt.Sprintf("EndOfTrack meta event must be empty, got %d bytes", len(data)))
		}
		return MetaEvent{Kind: MetaEndOfTrack}, nil
	case 0x51:
		if len(data) != 3 {
			return MetaEvent{}, errInvalidParameter("set_tempo", fmt.Sprintf("SetTempo meta event must be 3 bytes, got %d", len(data)))
		}
		us := (uint32(data[0]) << 16) | (uint32(data[1]) << 8) | uint32(data[2])
		if us < MinTempoUsPerQuarter {
			return MetaEvent{}, errInvalidParameter("microseconds_per_quarter", "SetTempo value cannot be zero")
		}
		return MetaEvent{Kind: MetaSetTempo, MicrosecondsPerQuarter: us}, nil
	case 0x58:
		if len(data) != 4 {
			return MetaEvent{}, errInvalidParameter("time_signature", fmt.Sprintf("TimeSignature meta event must be 4 bytes, got %d", len(data)))
		}
		return MetaEvent{
			Kind:                    MetaTimeSignature,
			Numerator:               data[0],
			DenominatorPow2:         data[1],
			ClocksPerClick:          data[2],
			ThirtySecondsPerQuarter: data[3],
		}, nil
	case 0x59:
		if len(data) != 2 {
			return MetaEvent{}, errInvalidParameter("key_signature", fmt.Sprintf("KeySignature meta event must be 2 bytes, got %d", len(data)))
		}
		sf := int8(data[0])
		if sf < -7 || sf > 7 {
			return MetaEvent{}, errInvalidParameter("sharps_flats", fmt.Sprintf("key signature sharps_flats %d out of -7..=7", sf))
		}
		if data[1] > 1 {
			return MetaEvent{}, errInvalidParameter("is_minor", fmt.Sprintf("key signature mode byte %d must be 0 or 1", data[1]))
		}
		return MetaEvent{
			Kind:        MetaKeySignature,
			SharpsFlats: sf,
			IsMinor:     data[1] != 0,
		}, nil
	case 0x03:
		cp := make([]byte, len(data))
		copy(cp, data)
		return MetaEvent{Kind: MetaTrackName, Data: cp}, nil
	default:
		cp := make([]byte, len(data))
		copy(cp, data)
		return MetaEvent{Kind: MetaOther, MetaType: metaType, Data: cp}, nil
	}
}

// MidiEventKindTag identifies the payload variant of a MidiEventKind.
type MidiEventKindTag uint8

const (
	EventChannel MidiEventKindTag = iota
	EventSysEx
	EventMeta
)

// MidiEventKind is the payload of a timed SMF event.
type MidiEventKind struct {
	Tag       MidiEventKindTag
	Channel   ChannelMessage
	SysExKind SysExKind
	MetaType  uint8
	Data      []byte
}

// NewChannelEventKind constructs a Channel Voice MidiEventKind.
func NewChannelEventKind(msg ChannelMessage) MidiEventKind {
	return MidiEventKind{Tag: EventChannel, Channel: msg}
}

// NewSysExEventKind constructs a SysEx MidiEventKind (cloning data).
func NewSysExEventKind(kind SysExKind, data []byte) MidiEventKind {
	var cp []byte
	if data != nil {
		cp = make([]byte, len(data))
		copy(cp, data)
	}
	return MidiEventKind{Tag: EventSysEx, SysExKind: kind, Data: cp}
}

// NewMetaEventKind constructs a Meta MidiEventKind (cloning data).
func NewMetaEventKind(metaType uint8, data []byte) MidiEventKind {
	var cp []byte
	if data != nil {
		cp = make([]byte, len(data))
		copy(cp, data)
	}
	return MidiEventKind{Tag: EventMeta, MetaType: metaType, Data: cp}
}

// Validate checks invariants of the MidiEventKind payload.
func (k MidiEventKind) Validate() error {
	switch k.Tag {
	case EventChannel:
		return k.Channel.Validate()
	case EventSysEx:
		if k.SysExKind != SysExF0 && k.SysExKind != SysExF7 {
			return errInvalidParameter("sysex_kind", fmt.Sprintf("invalid SysExKind %d", k.SysExKind))
		}
		if len(k.Data) > MaxSysExBytes {
			return errLimitExceeded("MAX_SYSEX_BYTES", len(k.Data), MaxSysExBytes)
		}
		return nil
	case EventMeta:
		if k.MetaType >= 0x80 {
			return errInvalidParameter("meta_type", fmt.Sprintf("SMF meta_type 0x%02X must be < 0x80", k.MetaType))
		}
		if len(k.Data) > MaxMetaBytes {
			return errLimitExceeded("MAX_META_BYTES", len(k.Data), MaxMetaBytes)
		}
		if k.MetaType == 0x2F && len(k.Data) != 0 {
			return errInvalidParameter("end_of_track", "EndOfTrack meta payload must have length 0")
		}
		return nil
	default:
		return errInvalidParameter("event_kind", fmt.Sprintf("unknown MidiEventKind tag %d", k.Tag))
	}
}

// AsMeta interprets this event as a structured MetaEvent if Tag == EventMeta.
// Returns (nil, nil) for non-Meta events.
func (k MidiEventKind) AsMeta() (*MetaEvent, error) {
	if k.Tag != EventMeta {
		return nil, nil
	}
	meta, err := MetaEventFromRaw(k.MetaType, k.Data)
	if err != nil {
		return nil, err
	}
	return &meta, nil
}

// MidiEvent is a single SMF track event with its 28-bit delta-time in ticks.
type MidiEvent struct {
	DeltaTicks uint32
	Kind       MidiEventKind
}

// NewMidiEvent constructs and validates a MidiEvent.
func NewMidiEvent(deltaTicks uint32, kind MidiEventKind) (MidiEvent, error) {
	if deltaTicks > MaxVLQValue {
		return MidiEvent{}, errVLQOverflow(deltaTicks)
	}
	if err := kind.Validate(); err != nil {
		return MidiEvent{}, err
	}
	return MidiEvent{DeltaTicks: deltaTicks, Kind: kind}, nil
}
