package midicore

import (
	"bytes"
	"encoding/binary"
	"fmt"
	"math"
)

// Standard MIDI File (SMF Type 0 / 1 / 2) parser and encoder (DAW03).
//
// # Security Guarantees
//   - Iterative Only (CWE-674 / CWE-835): Zero recursion; every loop advances
//     the byte cursor strictly monotonically and checks MaxTracks and MaxEvents.
//   - Allocation Bomb Defense (CWE-400 / CWE-125): Every chunk header (MThd /
//     MTrk) and variable-length event payload (SysEx, Meta) validates its
//     declared byte length against remaining input bytes and package limits
//     before any slice allocation.
//   - Strict Running Status (CWE-20): Running status is cleared at the start
//     of each MTrk and whenever SysEx (0xF0/0xF7) or Meta (0xFF) is decoded,
//     failing closed with ErrKindMissingStatusByte if a data byte arrives while
//     running status is unset.

var (
	mthdMagic = []byte{'M', 'T', 'h', 'd'}
	mtrkMagic = []byte{'M', 'T', 'r', 'k'}
)

const (
	mthdHeaderLen  uint32 = 6
	chunkPrefixLen        = 8
)

// SmfFormat identifies the Standard MIDI File format type (0, 1, or 2).
type SmfFormat uint16

const (
	// SmfSingleTrack is Format 0: single multi-channel track (len(Tracks) == 1).
	SmfSingleTrack SmfFormat = 0
	// SmfMultiTrackSync is Format 1: multiple synchronous tracks sharing a common tempo/time map.
	SmfMultiTrackSync SmfFormat = 1
	// SmfMultiTrackAsync is Format 2: multiple independent asynchronous tracks.
	SmfMultiTrackAsync SmfFormat = 2
)

// SmfFormatFromU16 parses an SMF header format uint16 (0, 1, or 2).
func SmfFormatFromU16(raw uint16) (SmfFormat, error) {
	switch raw {
	case 0:
		return SmfSingleTrack, nil
	case 1:
		return SmfMultiTrackSync, nil
	case 2:
		return SmfMultiTrackAsync, nil
	default:
		return 0, errInvalidHeader(fmt.Sprintf("unsupported SMF format %d (expected 0, 1, or 2)", raw))
	}
}

// ToU16 encodes SmfFormat as its 16-bit header code (0, 1, or 2).
func (f SmfFormat) ToU16() uint16 {
	return uint16(f)
}

// SmpteFps enumerates validated SMPTE timecode frame rates permitted in SMF division headers.
type SmpteFps int8

const (
	SmpteFps24     SmpteFps = -24
	SmpteFps25     SmpteFps = -25
	SmpteFps29Drop SmpteFps = -29
	SmpteFps30     SmpteFps = -30
)

func smpteFpsFromSignedByte(b int8) (SmpteFps, error) {
	switch b {
	case -24:
		return SmpteFps24, nil
	case -25:
		return SmpteFps25, nil
	case -29:
		return SmpteFps29Drop, nil
	case -30:
		return SmpteFps30, nil
	default:
		return 0, errInvalidHeader(fmt.Sprintf("invalid SMPTE frame rate byte %d (expected -24, -25, -29, -30)", b))
	}
}

// TimeDivisionKind distinguishes metrical PPQN timing from SMPTE timecode.
type TimeDivisionKind uint8

const (
	TimeDivTicksPerQuarter TimeDivisionKind = iota
	TimeDivSmpte
)

// TimeDivision represents the 16-bit SMF header timing division.
type TimeDivision struct {
	Kind            TimeDivisionKind
	TicksPerQuarter uint16
	Fps             SmpteFps
	TicksPerFrame   uint8
}

// NewTicksPerQuarter constructs a metrical PPQN TimeDivision (1..=32767).
func NewTicksPerQuarter(ppqn uint16) TimeDivision {
	return TimeDivision{Kind: TimeDivTicksPerQuarter, TicksPerQuarter: ppqn}
}

// NewSmpteDivision constructs an SMPTE TimeDivision.
func NewSmpteDivision(fps SmpteFps, ticksPerFrame uint8) TimeDivision {
	return TimeDivision{Kind: TimeDivSmpte, Fps: fps, TicksPerFrame: ticksPerFrame}
}

// TimeDivisionFromU16 decodes a 16-bit SMF header division word.
func TimeDivisionFromU16(raw uint16) (TimeDivision, error) {
	if (raw & 0x8000) == 0 {
		ppqn := raw & 0x7FFF
		if ppqn < MinPPQN || ppqn > MaxPPQN {
			return TimeDivision{}, errInvalidHeader(fmt.Sprintf("SMF PPQN division must be in %d..=%d, got %d", MinPPQN, MaxPPQN, ppqn))
		}
		return NewTicksPerQuarter(ppqn), nil
	}
	fpsByte := int8(raw >> 8)
	ticksPerFrame := uint8(raw & 0x00FF)
	fps, err := smpteFpsFromSignedByte(fpsByte)
	if err != nil {
		return TimeDivision{}, err
	}
	if ticksPerFrame == 0 {
		return TimeDivision{}, errInvalidHeader("SMPTE ticks_per_frame must be non-zero")
	}
	return NewSmpteDivision(fps, ticksPerFrame), nil
}

// ToU16 encodes TimeDivision as a 16-bit SMF header division word.
func (d TimeDivision) ToU16() (uint16, error) {
	switch d.Kind {
	case TimeDivTicksPerQuarter:
		if d.TicksPerQuarter < MinPPQN || d.TicksPerQuarter > MaxPPQN {
			return 0, errInvalidHeader(fmt.Sprintf("SMF PPQN division %d out of %d..=%d", d.TicksPerQuarter, MinPPQN, MaxPPQN))
		}
		return d.TicksPerQuarter, nil
	case TimeDivSmpte:
		if _, err := smpteFpsFromSignedByte(int8(d.Fps)); err != nil {
			return 0, err
		}
		if d.TicksPerFrame == 0 {
			return 0, errInvalidHeader("SMPTE ticks_per_frame must be non-zero")
		}
		hi := uint16(uint8(d.Fps))
		return (hi << 8) | uint16(d.TicksPerFrame), nil
	default:
		return 0, errInvalidHeader(fmt.Sprintf("unknown TimeDivision kind %d", d.Kind))
	}
}

// MidiTrack holds an ordered sequence of validated timed events ending with EndOfTrack.
type MidiTrack struct {
	Events []MidiEvent
}

// MidiFile represents a Standard MIDI File (Type 0, 1, or 2).
type MidiFile struct {
	Format   SmfFormat
	Division TimeDivision
	Tracks   []MidiTrack
}

// NewMidiFile constructs and validates a MidiFile.
func NewMidiFile(format SmfFormat, division TimeDivision, tracks []MidiTrack) (MidiFile, error) {
	file := MidiFile{
		Format:   format,
		Division: division,
		Tracks:   tracks,
	}
	if err := file.Validate(); err != nil {
		return MidiFile{}, err
	}
	return file, nil
}

// Validate checks SMF structural, security, and EndOfTrack invariants.
func (f MidiFile) Validate() error {
	if _, err := SmfFormatFromU16(uint16(f.Format)); err != nil {
		return err
	}
	if _, err := f.Division.ToU16(); err != nil {
		return err
	}
	if len(f.Tracks) == 0 {
		return errInvalidHeader("SMF must contain at least 1 track")
	}
	if len(f.Tracks) > MaxTracks {
		return errLimitExceeded("MAX_TRACKS", len(f.Tracks), MaxTracks)
	}
	if f.Format == SmfSingleTrack && len(f.Tracks) != 1 {
		return errInvalidHeader(fmt.Sprintf("SMF Format 0 requires exactly 1 track, got %d", len(f.Tracks)))
	}
	totalEvents := 0
	for trackIdx, track := range f.Tracks {
		if len(track.Events) == 0 {
			return errTrackLengthMismatch(trackIdx, "track has no events (missing EndOfTrack)")
		}
		for evIdx, ev := range track.Events {
			nextTotal, ok := checkedAddInt(totalEvents, 1)
			if !ok {
				return errArithmeticOverflow("event count")
			}
			totalEvents = nextTotal
			if totalEvents > MaxEvents {
				return errLimitExceeded("MAX_EVENTS", totalEvents, MaxEvents)
			}
			if ev.DeltaTicks > MaxVLQValue {
				return errVLQOverflow(ev.DeltaTicks)
			}
			if err := ev.Kind.Validate(); err != nil {
				return err
			}
			isEot := ev.Kind.Tag == EventMeta && ev.Kind.MetaType == 0x2F && len(ev.Kind.Data) == 0
			isLast := evIdx+1 == len(track.Events)
			if isEot && !isLast {
				return errTrackLengthMismatch(trackIdx, "EndOfTrack (FF 2F 00) appeared before end of track")
			}
			if isLast && !isEot {
				return errTrackLengthMismatch(trackIdx, "track missing terminating EndOfTrack (FF 2F 00)")
			}
		}
	}
	return nil
}

// ParseSMF parses a Standard MIDI File byte slice into a validated MidiFile.
func ParseSMF(data []byte) (MidiFile, error) {
	if len(data) > MaxMIDIBytes {
		return MidiFile{}, errLimitExceeded("MAX_MIDI_BYTES", len(data), MaxMIDIBytes)
	}
	if len(data) < chunkPrefixLen+int(mthdHeaderLen) {
		return MidiFile{}, errUnexpectedEOF("MThd header")
	}
	if !bytes.Equal(data[0:4], mthdMagic) {
		return MidiFile{}, errInvalidHeader("missing 'MThd' magic bytes")
	}
	headerLen := binary.BigEndian.Uint32(data[4:8])
	if headerLen != mthdHeaderLen {
		return MidiFile{}, errInvalidHeader(fmt.Sprintf("MThd chunk length must be 6, got %d", headerLen))
	}
	format, err := SmfFormatFromU16(binary.BigEndian.Uint16(data[8:10]))
	if err != nil {
		return MidiFile{}, err
	}
	trackCount := int(binary.BigEndian.Uint16(data[10:12]))
	if trackCount == 0 {
		return MidiFile{}, errInvalidHeader("SMF header declares 0 tracks")
	}
	if trackCount > MaxTracks {
		return MidiFile{}, errLimitExceeded("MAX_TRACKS", trackCount, MaxTracks)
	}
	if format == SmfSingleTrack && trackCount != 1 {
		return MidiFile{}, errInvalidHeader(fmt.Sprintf("SMF Format 0 must declare exactly 1 track, got %d", trackCount))
	}
	division, err := TimeDivisionFromU16(binary.BigEndian.Uint16(data[12:14]))
	if err != nil {
		return MidiFile{}, err
	}

	pos := 14
	totalEvents := 0
	tracks := make([]MidiTrack, 0, trackCount)

	for trackIdx := range trackCount {
		remaining := len(data) - pos
		if remaining < chunkPrefixLen {
			return MidiFile{}, errUnexpectedEOF("MTrk chunk header")
		}
		if !bytes.Equal(data[pos:pos+4], mtrkMagic) {
			return MidiFile{}, errInvalidTrackHeader(trackIdx, fmt.Sprintf("expected 'MTrk' magic at offset %d", pos))
		}
		declaredLenU32 := binary.BigEndian.Uint32(data[pos+4 : pos+8])
		pos += chunkPrefixLen

		if uint64(declaredLenU32) > uint64(math.MaxInt) {
			return MidiFile{}, errLimitExceeded("MAX_MIDI_BYTES", math.MaxInt, MaxMIDIBytes)
		}
		declaredLen := int(declaredLenU32)
		avail := len(data) - pos
		if declaredLen > avail {
			return MidiFile{}, errTrackLengthMismatch(trackIdx, fmt.Sprintf("declared MTrk length %d exceeds remaining %d bytes", declaredLen, avail))
		}
		trackSlice := data[pos : pos+declaredLen]
		pos += declaredLen

		track, err := parseTrack(trackIdx, trackSlice, &totalEvents)
		if err != nil {
			return MidiFile{}, err
		}
		tracks = append(tracks, track)
	}

	if pos != len(data) {
		return MidiFile{}, errInvalidTrackHeader(trackCount, fmt.Sprintf("unexpected %d trailing bytes after final MTrk", len(data)-pos))
	}

	return MidiFile{
		Format:   format,
		Division: division,
		Tracks:   tracks,
	}, nil
}

func parseTrack(trackIdx int, trackSlice []byte, totalEvents *int) (MidiTrack, error) {
	cursor := 0
	hasRunningStatus := false
	var runningStatus uint8
	sawEndOfTrack := false
	var events []MidiEvent

	for cursor < len(trackSlice) {
		if sawEndOfTrack {
			return MidiTrack{}, errTrackLengthMismatch(trackIdx, fmt.Sprintf("trailing %d bytes after EndOfTrack (FF 2F 00)", len(trackSlice)-cursor))
		}
		if *totalEvents >= MaxEvents {
			return MidiTrack{}, errLimitExceeded("MAX_EVENTS", *totalEvents+1, MaxEvents)
		}
		deltaTicks, vlqLen, err := DecodeVLQ(trackSlice[cursor:])
		if err != nil {
			return MidiTrack{}, err
		}
		cursor += vlqLen

		if cursor >= len(trackSlice) {
			return MidiTrack{}, errUnexpectedEOF("MIDI event status byte")
		}

		first := trackSlice[cursor]
		var kind MidiEventKind
		if first < 0x80 {
			if !hasRunningStatus {
				return MidiTrack{}, errMissingStatusByte(trackIdx, cursor)
			}
			msg, used, err := decodeChannelWithStatus(runningStatus, trackSlice[cursor:], cursor)
			if err != nil {
				return MidiTrack{}, err
			}
			cursor += used
			kind = NewChannelEventKind(msg)
		} else {
			cursor++
			switch {
			case first >= 0x80 && first <= 0xEF:
				hasRunningStatus = true
				runningStatus = first
				msg, used, err := decodeChannelWithStatus(first, trackSlice[cursor:], cursor)
				if err != nil {
					return MidiTrack{}, err
				}
				cursor += used
				kind = NewChannelEventKind(msg)
			case first == 0xF0 || first == 0xF7:
				// MIDI 1.0 / SMF spec: SysEx strictly clears running status.
				hasRunningStatus = false
				lenU32, lenVLQ, err := DecodeVLQ(trackSlice[cursor:])
				if err != nil {
					return MidiTrack{}, err
				}
				cursor += lenVLQ
				if uint64(lenU32) > uint64(MaxSysExBytes) {
					if uint64(lenU32) > uint64(math.MaxInt) {
						return MidiTrack{}, errLimitExceeded("MAX_SYSEX_BYTES", math.MaxInt, MaxSysExBytes)
					}
					return MidiTrack{}, errLimitExceeded("MAX_SYSEX_BYTES", int(lenU32), MaxSysExBytes)
				}
				payloadLen := int(lenU32)
				rem := len(trackSlice) - cursor
				if payloadLen > rem {
					return MidiTrack{}, errUnexpectedEOF("SysEx payload")
				}
				payload := make([]byte, payloadLen)
				copy(payload, trackSlice[cursor:cursor+payloadLen])
				cursor += payloadLen
				sxKind := SysExF0
				if first == 0xF7 {
					sxKind = SysExF7
				}
				kind = MidiEventKind{Tag: EventSysEx, SysExKind: sxKind, Data: payload}
			case first == 0xFF:
				// MIDI 1.0 / SMF spec: Meta events strictly clear running status.
				hasRunningStatus = false
				if cursor >= len(trackSlice) {
					return MidiTrack{}, errUnexpectedEOF("Meta event type")
				}
				metaType := trackSlice[cursor]
				if metaType >= 0x80 {
					return MidiTrack{}, errInvalidDataByte(metaType, cursor)
				}
				cursor++
				lenU32, lenVLQ, err := DecodeVLQ(trackSlice[cursor:])
				if err != nil {
					return MidiTrack{}, err
				}
				cursor += lenVLQ
				if uint64(lenU32) > uint64(MaxMetaBytes) {
					if uint64(lenU32) > uint64(math.MaxInt) {
						return MidiTrack{}, errLimitExceeded("MAX_META_BYTES", math.MaxInt, MaxMetaBytes)
					}
					return MidiTrack{}, errLimitExceeded("MAX_META_BYTES", int(lenU32), MaxMetaBytes)
				}
				payloadLen := int(lenU32)
				rem := len(trackSlice) - cursor
				if payloadLen > rem {
					return MidiTrack{}, errUnexpectedEOF("Meta event payload")
				}
				if metaType == 0x2F {
					if payloadLen != 0 {
						return MidiTrack{}, errTrackLengthMismatch(trackIdx, fmt.Sprintf("EndOfTrack must have length 0, got %d", payloadLen))
					}
					sawEndOfTrack = true
				}
				payload := make([]byte, payloadLen)
				copy(payload, trackSlice[cursor:cursor+payloadLen])
				cursor += payloadLen
				kind = MidiEventKind{Tag: EventMeta, MetaType: metaType, Data: payload}
			default:
				return MidiTrack{}, errInvalidStatusByte(first, cursor-1)
			}
		}

		*totalEvents++
		events = append(events, MidiEvent{DeltaTicks: deltaTicks, Kind: kind})
	}

	if !sawEndOfTrack {
		return MidiTrack{}, errTrackLengthMismatch(trackIdx, "MTrk ended without EndOfTrack (FF 2F 00)")
	}
	return MidiTrack{Events: events}, nil
}

// EncodeSMF encodes a validated MidiFile into canonical Standard MIDI File bytes.
func EncodeSMF(file MidiFile) ([]byte, error) {
	if err := file.Validate(); err != nil {
		return nil, err
	}
	divisionU16, err := file.Division.ToU16()
	if err != nil {
		return nil, err
	}
	trackCountU16 := uint16(len(file.Tracks))

	out := make([]byte, 0, 14+len(file.Tracks)*16)
	out = append(out, mthdMagic...)
	out = binary.BigEndian.AppendUint32(out, mthdHeaderLen)
	out = binary.BigEndian.AppendUint16(out, file.Format.ToU16())
	out = binary.BigEndian.AppendUint16(out, trackCountU16)
	out = binary.BigEndian.AppendUint16(out, divisionU16)

	var trackBuf []byte
	for _, track := range file.Tracks {
		trackBuf = trackBuf[:0]
		for _, ev := range track.Events {
			if _, err := EncodeVLQInto(ev.DeltaTicks, &trackBuf); err != nil {
				return nil, err
			}
			switch ev.Kind.Tag {
			case EventChannel:
				if err := ev.Kind.Channel.EncodeInto(&trackBuf); err != nil {
					return nil, err
				}
			case EventSysEx:
				if ev.Kind.SysExKind == SysExF0 {
					trackBuf = append(trackBuf, 0xF0)
				} else {
					trackBuf = append(trackBuf, 0xF7)
				}
				if _, err := EncodeVLQInto(uint32(len(ev.Kind.Data)), &trackBuf); err != nil {
					return nil, err
				}
				trackBuf = append(trackBuf, ev.Kind.Data...)
			case EventMeta:
				trackBuf = append(trackBuf, 0xFF, ev.Kind.MetaType)
				if _, err := EncodeVLQInto(uint32(len(ev.Kind.Data)), &trackBuf); err != nil {
					return nil, err
				}
				trackBuf = append(trackBuf, ev.Kind.Data...)
			}
			projected, ok := checkedAddInt(len(out), chunkPrefixLen)
			if ok {
				projected, ok = checkedAddInt(projected, len(trackBuf))
			}
			if !ok {
				return nil, errArithmeticOverflow("SMF encoded byte size")
			}
			if projected > MaxMIDIBytes {
				return nil, errLimitExceeded("MAX_MIDI_BYTES", projected, MaxMIDIBytes)
			}
		}
		out = append(out, mtrkMagic...)
		out = binary.BigEndian.AppendUint32(out, uint32(len(trackBuf)))
		out = append(out, trackBuf...)
	}

	return out, nil
}
