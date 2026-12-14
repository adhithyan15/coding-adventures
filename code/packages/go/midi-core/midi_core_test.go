package midicore

import (
	"bytes"
	"errors"
	"math"
	"strings"
	"testing"
)

func TestErrorKindsAndFormatting(t *testing.T) {
	cases := []struct {
		err  error
		want error
		kind ErrorKind
		text string
	}{
		{errInvalidHeader("bad"), ErrInvalidHeader, ErrKindInvalidHeader, "INVALID_HEADER"},
		{errInvalidTrackHeader(2, "bad trk"), ErrInvalidTrackHeader, ErrKindInvalidTrackHeader, "INVALID_TRACK_HEADER"},
		{errUnexpectedEOF("hdr"), ErrUnexpectedEOF, ErrKindUnexpectedEOF, "UNEXPECTED_EOF"},
		{errVLQTooLong(), ErrVLQTooLong, ErrKindVLQTooLong, "VLQ_TOO_LONG"},
		{errVLQOverflow(MaxVLQValue + 1), ErrVLQOverflow, ErrKindVLQOverflow, "VLQ_OVERFLOW"},
		{errMissingStatusByte(0, 4), ErrMissingStatusByte, ErrKindMissingStatusByte, "MISSING_STATUS_BYTE"},
		{errInvalidStatusByte(0xF8, 3), ErrInvalidStatusByte, ErrKindInvalidStatusByte, "INVALID_STATUS_BYTE"},
		{errInvalidDataByte(0x80, 5), ErrInvalidDataByte, ErrKindInvalidDataByte, "INVALID_DATA_BYTE"},
		{errLimitExceeded("MAX_TRACKS", 200, MaxTracks), ErrLimitExceeded, ErrKindLimitExceeded, "LIMIT_EXCEEDED"},
		{errInvalidParameter("ppqn", "zero"), ErrInvalidParameter, ErrKindInvalidParameter, "INVALID_PARAMETER"},
		{errArithmeticOverflow("mul"), ErrArithmeticOverflow, ErrKindArithmeticOverflow, "ARITHMETIC_OVERFLOW"},
		{errTrackLengthMismatch(1, "eof"), ErrTrackLengthMismatch, ErrKindTrackLengthMismatch, "TRACK_LENGTH_MISMATCH"},
	}
	for _, tc := range cases {
		if !errors.Is(tc.err, tc.want) {
			t.Fatalf("errors.Is(%v, %v) = false", tc.err, tc.want)
		}
		if errors.Is(tc.err, errors.New("other")) {
			t.Fatalf("matched unrelated error")
		}
		if tc.kind.String() != tc.text {
			t.Fatalf("kind string = %q, want %q", tc.kind.String(), tc.text)
		}
		if tc.err.Error() == "" {
			t.Fatal("empty error string")
		}
	}
	if got := ErrorKind(255).String(); got != "UNKNOWN_ERROR" {
		t.Fatalf("unexpected kind string %q", got)
	}
	if got := (&MidiError{Kind: ErrorKind(255)}).Error(); got != "unknown MIDI error" {
		t.Fatalf("unexpected error string %q", got)
	}
}

func TestVLQCodecUnit(t *testing.T) {
	if _, err := EncodeVLQInto(0, nil); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected invalid parameter for nil out, got %v", err)
	}
	var out []byte
	n, err := EncodeVLQInto(0x4000, &out)
	if err != nil || n != 3 || !bytes.Equal(out, []byte{0x81, 0x80, 0x00}) {
		t.Fatalf("unexpected 3-byte VLQ: n=%d out=%x err=%v", n, out, err)
	}
	// Error must not mutate existing slice.
	if _, err := EncodeVLQInto(MaxVLQValue+1, &out); !errors.Is(err, ErrVLQOverflow) || len(out) != 3 {
		t.Fatalf("expected ErrVLQOverflow without mutating out, len=%d err=%v", len(out), err)
	}
}

func TestChannelMessagesAndMetaEvents(t *testing.T) {
	msgs := []ChannelMessage{
		NewNoteOff(0, 60, 64),
		NewNoteOn(1, 62, 100),
		NewPolyAftertouch(2, 64, 50),
		NewControlChange(3, 74, 88),
		NewProgramChange(4, 12),
		NewChannelPressure(5, 77),
		NewPitchBend(15, PitchBendCenter),
	}
	for _, m := range msgs {
		var buf []byte
		if err := m.EncodeInto(&buf); err != nil {
			t.Fatalf("encode %+v failed: %v", m, err)
		}
		decoded, used, err := decodeChannelWithStatus(buf[0], buf[1:], 0)
		if err != nil || used != len(buf)-1 || decoded != m {
			t.Fatalf("roundtrip mismatch: decoded=%+v want=%+v used=%d err=%v", decoded, m, used, err)
		}
	}

	// Invalid ChannelMessage checks
	invalid := []ChannelMessage{
		NewNoteOff(16, 0, 0),
		NewNoteOff(0, 128, 0),
		NewNoteOff(0, 0, 128),
		NewNoteOn(0, 128, 0),
		NewNoteOn(0, 0, 128),
		NewPolyAftertouch(0, 128, 0),
		NewPolyAftertouch(0, 0, 128),
		NewControlChange(0, 128, 0),
		NewControlChange(0, 0, 128),
		NewProgramChange(0, 128),
		NewChannelPressure(0, 128),
		NewPitchBend(0, PitchBendMax+1),
		{Kind: ChannelMessageKind(99), Channel: 0},
	}
	for _, m := range invalid {
		if _, err := m.StatusByte(); !errors.Is(err, ErrInvalidParameter) {
			t.Fatalf("expected invalid parameter for %+v, got %v", m, err)
		}
		var b []byte
		if err := m.EncodeInto(&b); err == nil {
			t.Fatalf("expected encode error for %+v", m)
		}
	}
	if err := msgs[0].EncodeInto(nil); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected invalid parameter for nil out, got %v", err)
	}
	if _, _, err := decodeChannelWithStatus(0xF0, []byte{0, 0}, 0); !errors.Is(err, ErrInvalidStatusByte) {
		t.Fatalf("expected ErrInvalidStatusByte, got %v", err)
	}
	if _, _, err := decodeChannelWithStatus(0xC0, nil, 0); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatalf("expected ErrUnexpectedEOF, got %v", err)
	}
	if _, _, err := decodeChannelWithStatus(0xC0, []byte{0x80}, 0); !errors.Is(err, ErrInvalidDataByte) {
		t.Fatalf("expected ErrInvalidDataByte, got %v", err)
	}
	if _, _, err := decodeChannelWithStatus(0x90, []byte{0x3C, 0x80}, 0); !errors.Is(err, ErrInvalidDataByte) {
		t.Fatalf("expected ErrInvalidDataByte on d1, got %v", err)
	}

	// MetaEvent roundtrips
	metas := []MetaEvent{
		{Kind: MetaEndOfTrack},
		{Kind: MetaSetTempo, MicrosecondsPerQuarter: 500_000},
		{Kind: MetaTimeSignature, Numerator: 4, DenominatorPow2: 2, ClocksPerClick: 24, ThirtySecondsPerQuarter: 8},
		{Kind: MetaKeySignature, SharpsFlats: -3, IsMinor: true},
		{Kind: MetaKeySignature, SharpsFlats: 2, IsMinor: false},
		{Kind: MetaTrackName, Data: []byte("Sitar")},
		{Kind: MetaOther, MetaType: 0x01, Data: []byte("Note")},
	}
	for _, me := range metas {
		ty, raw, err := me.ToRaw()
		if err != nil {
			t.Fatalf("ToRaw %+v failed: %v", me, err)
		}
		back, err := MetaEventFromRaw(ty, raw)
		if err != nil {
			t.Fatalf("FromRaw(%x) failed: %v", ty, err)
		}
		if back.Kind != me.Kind || back.MicrosecondsPerQuarter != me.MicrosecondsPerQuarter ||
			back.SharpsFlats != me.SharpsFlats || back.IsMinor != me.IsMinor ||
			!bytes.Equal(back.Data, me.Data) {
			t.Fatalf("meta roundtrip mismatch: got %+v want %+v", back, me)
		}
	}

	// MetaEvent validation failures
	if _, _, err := (MetaEvent{Kind: MetaEventKind(99)}).ToRaw(); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected unknown meta kind error")
	}
	if _, _, err := (MetaEvent{Kind: MetaKeySignature, SharpsFlats: 8}).ToRaw(); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected sharps_flats out of range error")
	}
	oversized := make([]byte, MaxMetaBytes+1)
	if _, _, err := (MetaEvent{Kind: MetaTrackName, Data: oversized}).ToRaw(); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected MaxMetaBytes error for TrackName")
	}
	if _, _, err := (MetaEvent{Kind: MetaOther, MetaType: 0x01, Data: oversized}).ToRaw(); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected MaxMetaBytes error for Other")
	}
	if _, err := MetaEventFromRaw(0x01, oversized); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected MaxMetaBytes error in FromRaw")
	}
	if _, err := MetaEventFromRaw(0x2F, []byte{1}); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected EndOfTrack non-empty rejection")
	}
	if _, err := MetaEventFromRaw(0x51, []byte{1, 2}); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected SetTempo wrong len rejection")
	}
	if _, err := MetaEventFromRaw(0x51, []byte{0, 0, 0}); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected SetTempo zero rejection")
	}

	// MidiEvent and MidiEventKind validation & AsMeta
	evKind := NewSysExEventKind(SysExF0, []byte{0x7E, 0x7F})
	if meta, err := evKind.AsMeta(); err != nil || meta != nil {
		t.Fatalf("expected nil meta for SysEx, got %v %v", meta, err)
	}
	if _, err := NewMidiEvent(MaxVLQValue+1, evKind); !errors.Is(err, ErrVLQOverflow) {
		t.Fatal("expected VLQ overflow in NewMidiEvent")
	}
	if _, err := NewMidiEvent(0, MidiEventKind{Tag: MidiEventKindTag(99)}); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected invalid tag in NewMidiEvent")
	}
	if err := (MidiEventKind{Tag: EventSysEx, SysExKind: SysExKind(99)}).Validate(); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected invalid sysex kind")
	}
	if err := (MidiEventKind{Tag: EventSysEx, SysExKind: SysExF0, Data: make([]byte, MaxSysExBytes+1)}).Validate(); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected sysex limit exceeded")
	}
	if err := (MidiEventKind{Tag: EventMeta, MetaType: 0x2F, Data: []byte{1}}).Validate(); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected meta EOT non-empty error")
	}
	if err := (MidiEventKind{Tag: EventMeta, MetaType: 0x01, Data: oversized}).Validate(); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected meta limit exceeded")
	}
}

func TestMpeZonesProcessorAndMath(t *testing.T) {
	if _, err := NewMpeZoneConfig(MpeZoneKind(9), 1); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected invalid MpeZoneKind")
	}
	if _, err := NewMpeZoneConfig(MpeZoneLower, 16); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected member_channels > 15 error")
	}
	z, err := NewMpeZoneConfig(MpeZoneLower, 7)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := z.WithBendRanges(97, 2); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected member bend range > 96 error")
	}
	if _, err := z.WithBendRanges(48, 97); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected master bend range > 96 error")
	}
	z, err = z.WithBendRanges(48, 2)
	if err != nil || z.MasterChannel() != 0 || !z.ContainsMember(1) || !z.ContainsMember(7) || z.ContainsMember(0) || z.ContainsMember(8) {
		t.Fatalf("unexpected lower zone behavior: %+v err=%v", z, err)
	}
	zu, err := NewMpeZoneConfig(MpeZoneUpper, 4)
	if err != nil || zu.MasterChannel() != 15 || !zu.ContainsMember(11) || !zu.ContainsMember(14) || zu.ContainsMember(10) || zu.ContainsMember(15) {
		t.Fatalf("unexpected upper zone behavior: %+v err=%v", zu, err)
	}
	if (MpeZoneConfig{Kind: MpeZoneKind(9), MemberChannels: 1}).ContainsMember(1) {
		t.Fatal("invalid zone kind should not contain member")
	}

	// Zero-member zones normalize to nil
	zZero, _ := NewMpeZoneConfig(MpeZoneLower, 0)
	if zZero.ContainsMember(1) {
		t.Fatal("0-member zone should contain no members")
	}
	cfgNorm, err := NewMpeConfiguration(&zZero, &zu)
	if err != nil || cfgNorm.Lower != nil || cfgNorm.Upper == nil {
		t.Fatalf("expected zero-member lower zone normalized to nil: %+v err=%v", cfgNorm, err)
	}

	// Wrong zone kind in NewMpeConfiguration
	if _, err := NewMpeConfiguration(&zu, nil); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected error when upper passed as lower")
	}
	if _, err := NewMpeConfiguration(nil, &z); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected error when lower passed as upper")
	}
	badZ := z
	badZ.MemberPitchBendRangeSemitones = 97
	if _, err := NewMpeConfiguration(&badZ, nil); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected bend range validation error")
	}
	badZ = z
	badZ.MasterPitchBendRangeSemitones = 97
	if _, err := NewMpeConfiguration(&badZ, nil); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected master bend range validation error")
	}
	badZ = z
	badZ.MemberChannels = 16
	if _, err := NewMpeConfiguration(&badZ, nil); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected member_channels > 15 error")
	}

	cfg, err := NewMpeConfiguration(&z, &zu)
	if err != nil {
		t.Fatal(err)
	}
	for ch, want := range map[uint8]uint8{0: 2, 1: 48, 9: 2, 11: 48, 15: 2} {
		got, err := cfg.BendRangeForChannel(ch)
		if err != nil || got != want {
			t.Fatalf("BendRangeForChannel(%d) = %d, %v; want %d", ch, got, err, want)
		}
	}
	if _, err := cfg.BendRangeForChannel(16); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected channel 16 error")
	}

	mcm, err := EncodeMCMMessages(z)
	if err != nil || len(mcm) != 3 || mcm[2].Value != 7 {
		t.Fatalf("unexpected MCM messages: %+v err=%v", mcm, err)
	}
	if _, err := EncodeMCMMessages(MpeZoneConfig{Kind: MpeZoneKind(9)}); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected invalid zone kind in EncodeMCMMessages")
	}
	if _, err := EncodeMCMMessages(MpeZoneConfig{Kind: MpeZoneLower, MemberChannels: 16}); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected member_channels > 15 in EncodeMCMMessages")
	}

	// MpeNoteFrequencyHz
	f440, err := MpeNoteFrequencyHz(69, PitchBendCenter, 48, 440.0)
	if err != nil || math.Abs(f440-440.0) > 1e-12 {
		t.Fatalf("A4 freq = %v err=%v", f440, err)
	}
	if _, err := MpeNoteFrequencyHz(128, PitchBendCenter, 48, 440.0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected note > 127 error")
	}
	if _, err := MpeNoteFrequencyHz(69, PitchBendCenter, 48, 200_000.0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected a4_hz > 100000 error")
	}

	// MpeProcessor lifecycle
	proc, err := NewMpeProcessor(DefaultLower15MpeConfiguration())
	if err != nil {
		t.Fatal(err)
	}
	if _, err := proc.ChannelState(16); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected channel 16 error")
	}
	for _, msg := range []ChannelMessage{
		NewNoteOn(1, 60, 100),
		NewPitchBend(1, 10000),
		NewControlChange(1, 74, 99),
		NewChannelPressure(1, 80),
		NewPolyAftertouch(1, 60, 50),
		NewProgramChange(1, 10),
		NewControlChange(1, 101, 0),
		NewControlChange(1, 100, 0),
		NewControlChange(1, 6, 24),
	} {
		if err := proc.ProcessMessage(msg); err != nil {
			t.Fatal(err)
		}
	}
	st, err := proc.ChannelState(1)
	if err != nil || !st.Active || st.Note != 60 || st.Velocity != 100 || st.PitchBend14 != 10000 || st.SlideCC74 != 99 || st.Pressure != 80 {
		t.Fatalf("unexpected channel 1 state: %+v err=%v", st, err)
	}
	if len(proc.ActiveChannels()) != 1 {
		t.Fatalf("expected 1 active channel")
	}
	if r, err := proc.Config().BendRangeForChannel(1); err != nil || r != 24 {
		t.Fatalf("expected RPN 0x0000 to update bend range to 24, got %d %v", r, err)
	}
	// NoteOn velocity 0 acts as NoteOff
	if err := proc.ProcessMessage(NewNoteOn(1, 60, 0)); err != nil {
		t.Fatal(err)
	}
	if len(proc.ActiveChannels()) != 0 {
		t.Fatal("expected velocity 0 to deactivate note")
	}
	// NoteOff and CC123 All Notes Off
	_ = proc.ProcessMessage(NewNoteOn(2, 64, 90))
	_ = proc.ProcessMessage(NewNoteOff(2, 64, 0))
	_ = proc.ProcessMessage(NewNoteOn(3, 67, 90))
	_ = proc.ProcessMessage(NewControlChange(3, 123, 0))
	if len(proc.ActiveChannels()) != 0 {
		t.Fatal("expected NoteOff and CC123 to deactivate notes")
	}
	// Upper zone configuration & shrinking Lower via channel 15 MCM
	for _, msg := range []ChannelMessage{
		NewControlChange(15, 101, 0),
		NewControlChange(15, 100, 6),
		NewControlChange(15, 6, 6),
		NewControlChange(15, 101, 0),
		NewControlChange(15, 100, 0),
		NewControlChange(15, 6, 12),
		NewControlChange(14, 101, 0),
		NewControlChange(14, 100, 0),
		NewControlChange(14, 6, 36),
	} {
		if err := proc.ProcessMessage(msg); err != nil {
			t.Fatal(err)
		}
	}
	curCfg := proc.Config()
	if curCfg.Upper == nil || curCfg.Upper.MemberChannels != 6 || curCfg.Lower == nil || curCfg.Lower.MemberChannels != 8 {
		t.Fatalf("expected lower=8, upper=6 after upper MCM, got %+v", curCfg)
	}
	if curCfg.Upper.MasterPitchBendRangeSemitones != 12 || curCfg.Upper.MemberPitchBendRangeSemitones != 36 {
		t.Fatalf("unexpected upper bend ranges: %+v", curCfg.Upper)
	}
	// Disable zones with MCM value 0
	_ = proc.ProcessMessage(NewControlChange(0, 101, 0))
	_ = proc.ProcessMessage(NewControlChange(0, 100, 6))
	_ = proc.ProcessMessage(NewControlChange(0, 6, 0))
	_ = proc.ProcessMessage(NewControlChange(15, 101, 0))
	_ = proc.ProcessMessage(NewControlChange(15, 100, 6))
	_ = proc.ProcessMessage(NewControlChange(15, 6, 0))
	if proc.Config().Lower != nil || proc.Config().Upper != nil {
		t.Fatal("expected both zones disabled on MCM 0")
	}
}

func TestSMFDivisionsAndValidation(t *testing.T) {
	// SMPTE roundtrip for all 4 frame rates
	for _, fps := range []SmpteFps{SmpteFps24, SmpteFps25, SmpteFps29Drop, SmpteFps30} {
		td := NewSmpteDivision(fps, 40)
		word, err := td.ToU16()
		if err != nil {
			t.Fatal(err)
		}
		back, err := TimeDivisionFromU16(word)
		if err != nil || back != td {
			t.Fatalf("SMPTE roundtrip failed: %+v -> 0x%04X -> %+v (%v)", td, word, back, err)
		}
	}
	if _, err := NewSmpteDivision(SmpteFps(99), 40).ToU16(); err == nil {
		t.Fatal("expected invalid SmpteFps error")
	}
	if _, err := NewSmpteDivision(SmpteFps24, 0).ToU16(); err == nil {
		t.Fatal("expected zero ticks_per_frame error")
	}
	if _, err := NewTicksPerQuarter(0).ToU16(); err == nil {
		t.Fatal("expected zero PPQN error")
	}
	if _, err := (TimeDivision{Kind: TimeDivisionKind(9)}).ToU16(); err == nil {
		t.Fatal("expected unknown TimeDivisionKind error")
	}

	// MidiFile.Validate error paths
	eot := MidiEvent{DeltaTicks: 0, Kind: NewMetaEventKind(0x2F, nil)}
	if _, err := NewMidiFile(SmfSingleTrack, NewTicksPerQuarter(480), nil); !errors.Is(err, ErrInvalidHeader) {
		t.Fatal("expected empty tracks error")
	}
	if _, err := NewMidiFile(SmfSingleTrack, NewTicksPerQuarter(480), []MidiTrack{{Events: nil}}); !errors.Is(err, ErrTrackLengthMismatch) {
		t.Fatal("expected empty track events error")
	}
	if _, err := NewMidiFile(SmfSingleTrack, NewTicksPerQuarter(480), []MidiTrack{{Events: []MidiEvent{eot, eot}}}); !errors.Is(err, ErrTrackLengthMismatch) {
		t.Fatal("expected early EndOfTrack error")
	}
	noteEv := MidiEvent{DeltaTicks: 0, Kind: NewChannelEventKind(NewNoteOn(0, 60, 100))}
	if _, err := NewMidiFile(SmfSingleTrack, NewTicksPerQuarter(480), []MidiTrack{{Events: []MidiEvent{noteEv}}}); !errors.Is(err, ErrTrackLengthMismatch) {
		t.Fatal("expected missing EndOfTrack error")
	}
	if _, err := NewMidiFile(SmfFormat(9), NewTicksPerQuarter(480), []MidiTrack{{Events: []MidiEvent{eot}}}); !errors.Is(err, ErrInvalidHeader) {
		t.Fatal("expected invalid SmfFormat error")
	}
	if _, err := NewMidiFile(SmfMultiTrackSync, NewTicksPerQuarter(480), make([]MidiTrack, MaxTracks+1)); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected MaxTracks error")
	}
}

func TestTempoMapUnit(t *testing.T) {
	us120, err := BPMToUsPerQuarter(120.0)
	if err != nil || us120 != 500_000 {
		t.Fatalf("120 BPM = %d, %v", us120, err)
	}
	if _, err := BPMToUsPerQuarter(1.0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected out-of-range BPM error (60M > 24-bit max)")
	}

	// Multi-segment TempoMap with tick > 0 start (should auto-insert tick 0 default 500_000) and duplicate tick coalescing
	tm, err := NewTempoMap(480, []TempoChange{
		{Tick: 480, MicrosecondsPerQuarter: 1_000_000},
		{Tick: 480, MicrosecondsPerQuarter: 250_000},
	})
	if err != nil {
		t.Fatal(err)
	}
	if tm.TicksPerQuarter() != 480 || len(tm.Changes()) != 2 || tm.Changes()[0].MicrosecondsPerQuarter != DefaultTempoUsPerQuarter || tm.Changes()[1].MicrosecondsPerQuarter != 250_000 {
		t.Fatalf("unexpected tempo changes: %+v", tm.Changes())
	}
	// Tick 0 -> 0 us; Tick 480 -> 500_000 us; Tick 960 -> 500_000 + 250_000 = 750_000 us
	if u0, err := tm.TickToMicros(0); err != nil || u0 != 0 {
		t.Fatalf("tick 0 = %d, %v", u0, err)
	}
	if u960, err := tm.TickToMicros(960); err != nil || u960 != 750_000 {
		t.Fatalf("tick 960 = %d, %v", u960, err)
	}
	if tBack, err := tm.MicrosToTick(750_000); err != nil || tBack != 960 {
		t.Fatalf("750_000 us -> tick %d, %v", tBack, err)
	}
	if s960, err := tm.TickToSamples(960, 48_000); err != nil || s960 != 36_000 {
		t.Fatalf("tick 960 samples = %d, %v", s960, err)
	}
	if tBack, err := tm.SamplesToTick(36_000, 48_000); err != nil || tBack != 960 {
		t.Fatalf("36_000 samples -> tick %d, %v", tBack, err)
	}

	// TempoMapFromMidiFile
	file, err := NewMidiFile(SmfMultiTrackSync, NewTicksPerQuarter(480), []MidiTrack{
		{Events: []MidiEvent{
			{DeltaTicks: 0, Kind: NewMetaEventKind(0x51, []byte{0x07, 0xA1, 0x20})},
			{DeltaTicks: 480, Kind: NewMetaEventKind(0x51, []byte{0x03, 0xD0, 0x90})},
			{DeltaTicks: 0, Kind: NewMetaEventKind(0x2F, nil)},
		}},
	})
	if err != nil {
		t.Fatal(err)
	}
	extracted, err := TempoMapFromMidiFile(file)
	if err != nil || len(extracted.Changes()) != 2 || extracted.Changes()[1].MicrosecondsPerQuarter != 250_000 {
		t.Fatalf("TempoMapFromMidiFile failed: %+v err=%v", extracted, err)
	}
	// SMPTE MidiFile rejected by TempoMapFromMidiFile
	smpteFile, _ := NewMidiFile(SmfSingleTrack, NewSmpteDivision(SmpteFps24, 40), []MidiTrack{
		{Events: []MidiEvent{{DeltaTicks: 0, Kind: NewMetaEventKind(0x2F, nil)}}},
	})
	if _, err := TempoMapFromMidiFile(smpteFile); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected SMPTE rejection in TempoMapFromMidiFile")
	}

	// Validate formatting of u128 helpers
	if got := u128From64(5).cmp(u128From64(10)); got >= 0 {
		t.Fatalf("expected cmp < 0, got %d", got)
	}
	if got := (u128{hi: 1, lo: 0}).cmp(u128{hi: 2, lo: 0}); got >= 0 {
		t.Fatalf("expected cmp < 0 on hi, got %d", got)
	}
	if got := (u128{hi: 2, lo: 0}).cmp(u128{hi: 1, lo: 0}); got <= 0 {
		t.Fatalf("expected cmp > 0 on hi, got %d", got)
	}
	if !strings.Contains(ErrArithmeticOverflow.Error(), "integer overflow") {
		t.Fatal("unexpected overflow error message")
	}
}

func TestCoverageCompleteness(t *testing.T) {
	// checkedAddInt & checkedAddUint64 overflow
	if _, ok := checkedAddInt(math.MaxInt, 1); ok {
		t.Fatal("expected checkedAddInt overflow")
	}
	if _, ok := checkedAddUint64(math.MaxUint64, 1); ok {
		t.Fatal("expected checkedAddUint64 overflow")
	}

	// u128 overflow & cmp branches
	maxU128 := u128{hi: math.MaxUint64, lo: math.MaxUint64}
	if _, ok := maxU128.checkedAdd(u128From64(1)); ok {
		t.Fatal("expected u128 checkedAdd overflow")
	}
	if _, ok := (u128{hi: math.MaxUint64, lo: 0}).checkedMul64(2); ok {
		t.Fatal("expected u128 checkedMul64 hi2 overflow")
	}
	if _, ok := (u128{hi: 1 << 63, lo: 1 << 63}).checkedMul64(2); ok {
		t.Fatal("expected u128 checkedMul64 carry overflow")
	}
	if (u128{hi: 1, lo: 5}).cmp(u128{hi: 1, lo: 5}) != 0 {
		t.Fatal("expected u128 cmp == 0")
	}

	// Constant-tempo error paths
	if _, err := MicrosToTicksChecked(100, 0, 500000); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected ppqn 0 err")
	}
	if _, err := MicrosToTicksChecked(100, 480, 0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected us 0 err")
	}
	if _, err := SamplesToTicksChecked(100, 0, 500000, 48000); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected ppqn 0 err")
	}
	if _, err := SamplesToTicksChecked(100, 480, 0, 48000); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected us 0 err")
	}
	if _, err := SamplesToTicksChecked(100, 480, 500000, 0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected sr 0 err")
	}
	// TempoMap error & multi-segment paths
	if _, err := NewTempoMap(0, nil); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected ppqn 0 err")
	}
	tmEmpty, err := NewTempoMap(480, nil)
	if err != nil || len(tmEmpty.Changes()) != 1 {
		t.Fatalf("empty changes should default to tick 0: %v", err)
	}
	maxChanges := make([]TempoChange, MaxTempoChanges)
	for i := range maxChanges {
		maxChanges[i] = TempoChange{Tick: uint64(i + 1), MicrosecondsPerQuarter: 500000}
	}
	if _, err := NewTempoMap(480, maxChanges); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected MaxTempoChanges exceeded when tick 0 default prepended")
	}
	tmMulti, err := NewTempoMap(480, []TempoChange{
		{Tick: 0, MicrosecondsPerQuarter: 500000},
		{Tick: 480, MicrosecondsPerQuarter: 250000},
		{Tick: 960, MicrosecondsPerQuarter: 1000000},
	})
	if err != nil {
		t.Fatal(err)
	}
	if tick, err := tmMulti.MicrosToTick(625_000); err != nil || tick != 720 {
		t.Fatalf("mid-segment MicrosToTick: got %d, %v", tick, err)
	}
	if tick, err := tmMulti.SamplesToTick(30_000, 48000); err != nil || tick != 720 {
		t.Fatalf("mid-segment SamplesToTick: got %d, %v", tick, err)
	}
	if _, err := tmMulti.TickToMicros(math.MaxUint64); !errors.Is(err, ErrArithmeticOverflow) {
		t.Fatal("expected TickToMicros overflow")
	}
	if _, err := tmMulti.TickToSamples(math.MaxUint64, 384000); !errors.Is(err, ErrArithmeticOverflow) {
		t.Fatal("expected TickToSamples overflow")
	}
	if _, err := tmMulti.TickToSamples(100, 0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected TickToSamples invalid sr")
	}
	tmFast, _ := NewTempoMap(MaxPPQN, []TempoChange{{Tick: 0, MicrosecondsPerQuarter: MinTempoUsPerQuarter}})
	if _, err := tmFast.MicrosToTick(math.MaxUint64); !errors.Is(err, ErrArithmeticOverflow) {
		t.Fatal("expected MicrosToTick overflow")
	}
	if _, err := tmFast.SamplesToTick(math.MaxUint64, 1); !errors.Is(err, ErrArithmeticOverflow) {
		t.Fatal("expected SamplesToTick overflow")
	}
	if _, err := tmMulti.SamplesToTick(100, 0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected SamplesToTick invalid sr")
	}
	// TempoMapFromMidiFile multi-track sorting & tick overflow & bad meta
	mtFile, err := NewMidiFile(SmfMultiTrackSync, NewTicksPerQuarter(480), []MidiTrack{
		{Events: []MidiEvent{
			{DeltaTicks: 960, Kind: NewMetaEventKind(0x51, []byte{0x07, 0xA1, 0x20})},
			{DeltaTicks: 0, Kind: NewMetaEventKind(0x2F, nil)},
		}},
		{Events: []MidiEvent{
			{DeltaTicks: 480, Kind: NewMetaEventKind(0x51, []byte{0x03, 0xD0, 0x90})},
			{DeltaTicks: 0, Kind: NewMetaEventKind(0x2F, nil)},
		}},
	})
	if err != nil {
		t.Fatal(err)
	}
	if extracted, err := TempoMapFromMidiFile(mtFile); err != nil || len(extracted.Changes()) != 3 {
		t.Fatalf("multi-track TempoMapFromMidiFile failed: %v", err)
	}
	// Invalid MetaEventFromRaw cases
	for _, tc := range []struct {
		mt   uint8
		data []byte
	}{
		{0x80, nil},
		{0x58, []byte{4, 2, 24}},
		{0x59, []byte{0}},
		{0x59, []byte{10, 0}},
		{0x59, []byte{0, 2}},
	} {
		if _, err := MetaEventFromRaw(tc.mt, tc.data); !errors.Is(err, ErrInvalidParameter) {
			t.Fatalf("expected invalid parameter for meta 0x%02X %x", tc.mt, tc.data)
		}
	}
	if _, _, err := (MetaEvent{Kind: MetaOther, MetaType: 0x80}).ToRaw(); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected MetaOther >= 0x80 error")
	}
	if _, _, err := (MetaEvent{Kind: MetaSetTempo, MicrosecondsPerQuarter: 0}).ToRaw(); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected MetaSetTempo 0 error")
	}

	// MidiFile.Validate & EncodeSMF edge cases
	if err := (MidiFile{Format: SmfSingleTrack, Division: NewTicksPerQuarter(480), Tracks: []MidiTrack{{Events: []MidiEvent{{DeltaTicks: MaxVLQValue + 1, Kind: NewMetaEventKind(0x2F, nil)}}}}}).Validate(); !errors.Is(err, ErrVLQOverflow) {
		t.Fatal("expected DeltaTicks VLQ overflow in Validate")
	}
	if _, err := EncodeSMF(MidiFile{Format: SmfSingleTrack, Division: NewTicksPerQuarter(480), Tracks: []MidiTrack{{Events: []MidiEvent{{DeltaTicks: 0, Kind: NewChannelEventKind(NewNoteOn(0, 60, 100))}}}}}); !errors.Is(err, ErrTrackLengthMismatch) {
		t.Fatal("expected EncodeSMF validation failure")
	}
	// EncodeSMF exceeding MaxMIDIBytes via repeated SysEx events
	bigPayload := make([]byte, MaxSysExBytes)
	bigEvs := make([]MidiEvent, 0, 260)
	for range 260 {
		bigEvs = append(bigEvs, MidiEvent{DeltaTicks: 0, Kind: MidiEventKind{Tag: EventSysEx, SysExKind: SysExF0, Data: bigPayload}})
	}
	bigEvs = append(bigEvs, MidiEvent{DeltaTicks: 0, Kind: NewMetaEventKind(0x2F, nil)})
	if _, err := EncodeSMF(MidiFile{Format: SmfSingleTrack, Division: NewTicksPerQuarter(480), Tracks: []MidiTrack{{Events: bigEvs}}}); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected EncodeSMF MaxMIDIBytes limit exceeded")
	}

	// MpeProcessor shrink opposite zone to nil & NewMpeProcessor invalid config
	badLower, _ := NewMpeZoneConfig(MpeZoneLower, 10)
	badUpper, _ := NewMpeZoneConfig(MpeZoneUpper, 10)
	if _, err := NewMpeProcessor(MpeConfiguration{Lower: &badLower, Upper: &badUpper}); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected NewMpeProcessor overlap rejection")
	}
	dualProc, _ := NewMpeProcessor(MpeConfiguration{
		Lower: func() *MpeZoneConfig { z, _ := NewMpeZoneConfig(MpeZoneLower, 5); return &z }(),
		Upper: func() *MpeZoneConfig { z, _ := NewMpeZoneConfig(MpeZoneUpper, 5); return &z }(),
	})
	// Lower expands to 14 -> Upper shrinks to 0 -> nil
	_ = dualProc.ProcessMessage(NewControlChange(0, 101, 0))
	_ = dualProc.ProcessMessage(NewControlChange(0, 100, 6))
	_ = dualProc.ProcessMessage(NewControlChange(0, 6, 14))
	if dualProc.Config().Upper != nil {
		t.Fatal("expected upper zone to become nil when lower expands to 14")
	}
	// Upper expands to 14 -> Lower shrinks to 0 -> nil
	_ = dualProc.ProcessMessage(NewControlChange(15, 101, 0))
	_ = dualProc.ProcessMessage(NewControlChange(15, 100, 6))
	_ = dualProc.ProcessMessage(NewControlChange(15, 6, 14))
	if dualProc.Config().Lower != nil || dualProc.Config().Upper == nil || dualProc.Config().Upper.MemberChannels != 14 {
		t.Fatalf("expected lower=nil, upper=14; got %+v", dualProc.Config())
	}
	// RPN 0x0000 on lower master and member channels
	_ = dualProc.ProcessMessage(NewControlChange(0, 101, 0))
	_ = dualProc.ProcessMessage(NewControlChange(0, 100, 6))
	_ = dualProc.ProcessMessage(NewControlChange(0, 6, 4))
	_ = dualProc.ProcessMessage(NewControlChange(0, 101, 0))
	_ = dualProc.ProcessMessage(NewControlChange(0, 100, 0))
	_ = dualProc.ProcessMessage(NewControlChange(0, 6, 12))
	if r, _ := dualProc.Config().BendRangeForChannel(0); r != 12 {
		t.Fatalf("expected lower master bend range 12, got %d", r)
	}
	if _, err := EncodeMeendGlide(16, 0, 1, 48, 2, 10); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected channel 16 error in EncodeMeendGlide")
	}
	if _, err := EncodeMeendGlide(1, 0, 1, 0, 2, 10); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected bend range 0 error in EncodeMeendGlide")
	}
	if _, err := EncodeMeendGlide(1, 0, 1, 48, 1, 10); err != nil {
		t.Fatalf("1-step EncodeMeendGlide failed: %v", err)
	}
	if _, err := MpePitchBendSemitones(PitchBendMax+1, 48); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected MpePitchBendSemitones error")
	}
	if _, err := MpeNoteFrequencyHz(127, PitchBendMax, 96, 100_000.0); err != nil {
		// Check extreme frequency or error
	}
	if _, err := MpeNoteFrequencyHz(127, 0, 96, 100_000.0); err != nil {
		t.Fatalf("expected valid low frequency: %v", err)
	}
	if _, err := MpeNoteFrequencyHz(60, PitchBendMax+1, 48, 440.0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected MpeNoteFrequencyHz invalid bend")
	}
	// Test computed frequency +Inf rejection by using note=127, bend=Max, range=96 -> 2^((58+96)/12) = 2^12.83 = ~7300 * 100000 still finite;
	// verify ProcessMessage error & unhandled CCs
	if err := dualProc.ProcessMessage(NewNoteOn(16, 60, 100)); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected ProcessMessage invalid channel")
	}
	if err := dualProc.ProcessMessage(NewControlChange(0, 1, 64)); err != nil {
		t.Fatal(err)
	}
	if err := dualProc.ProcessMessage(NewControlChange(0, 99, 1)); err != nil {
		t.Fatal(err)
	}
	if err := dualProc.ProcessMessage(NewControlChange(0, 6, 10)); err != nil {
		t.Fatal(err)
	}
	// AsMeta error & Validate metaType >= 0x80
	badMetaEv := NewMetaEventKind(0x51, []byte{0x01})
	if _, err := badMetaEv.AsMeta(); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected AsMeta invalid SetTempo error")
	}
	if err := (MidiEventKind{Tag: EventMeta, MetaType: 0x80}).Validate(); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected Validate metaType >= 0x80 error")
	}
	// MidiFile Format 0 with 2 tracks & EncodeSMF invalid division
	eot := MidiEvent{DeltaTicks: 0, Kind: NewMetaEventKind(0x2F, nil)}
	if err := (MidiFile{Format: SmfSingleTrack, Division: NewTicksPerQuarter(480), Tracks: []MidiTrack{{Events: []MidiEvent{eot}}, {Events: []MidiEvent{eot}}}}).Validate(); !errors.Is(err, ErrInvalidHeader) {
		t.Fatal("expected Format 0 2-track error")
	}
	// TempoMapFromMidiFile > MaxTempoChanges
	manyTempos := make([]MidiEvent, 0, MaxTempoChanges+2)
	for range MaxTempoChanges + 1 {
		manyTempos = append(manyTempos, MidiEvent{DeltaTicks: 0, Kind: NewMetaEventKind(0x51, []byte{0x07, 0xA1, 0x20})})
	}
	manyTempos = append(manyTempos, eot)
	if _, err := TempoMapFromMidiFile(MidiFile{Format: SmfSingleTrack, Division: NewTicksPerQuarter(480), Tracks: []MidiTrack{{Events: manyTempos}}}); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected TempoMapFromMidiFile MaxTempoChanges error")
	}
	// TempoMapFromMidiFile bad SetTempo
	if _, err := TempoMapFromMidiFile(MidiFile{Format: SmfSingleTrack, Division: NewTicksPerQuarter(480), Tracks: []MidiTrack{{Events: []MidiEvent{{DeltaTicks: 0, Kind: badMetaEv}, eot}}}}); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected TempoMapFromMidiFile bad meta error")
	}
	// Large segment MicrosToTick & SamplesToTick
	tmSeg, _ := NewTempoMap(480, []TempoChange{
		{Tick: 0, MicrosecondsPerQuarter: 500_000},
		{Tick: 480, MicrosecondsPerQuarter: 250_000},
	})
	if tick, err := tmSeg.MicrosToTick(200_000); err != nil || tick != 192 {
		t.Fatalf("first segment MicrosToTick: got %d, %v", tick, err)
	}
	if tick, err := tmSeg.SamplesToTick(9_600, 48_000); err != nil || tick != 192 {
		t.Fatalf("first segment SamplesToTick: got %d, %v", tick, err)
	}

	// Tail tick overflow in MicrosToTick & SamplesToTick
	tmTail, _ := NewTempoMap(2, []TempoChange{
		{Tick: 0, MicrosecondsPerQuarter: 1},
		{Tick: math.MaxUint64 - 5, MicrosecondsPerQuarter: 2},
	})
	if _, err := tmTail.MicrosToTick(math.MaxUint64); !errors.Is(err, ErrArithmeticOverflow) {
		t.Fatal("expected MicrosToTick tail tick overflow")
	}
	tmTailSmp, _ := NewTempoMap(2, []TempoChange{
		{Tick: 0, MicrosecondsPerQuarter: 1},
		{Tick: math.MaxUint64 - 5, MicrosecondsPerQuarter: 2},
	})
	if _, err := tmTailSmp.SamplesToTick(math.MaxUint64, 1); !errors.Is(err, ErrArithmeticOverflow) {
		t.Fatal("expected SamplesToTick tail tick overflow")
	}

	// Partial zone shrink in MpeProcessor
	pShrink, _ := NewMpeProcessor(MpeConfiguration{
		Lower: func() *MpeZoneConfig { z, _ := NewMpeZoneConfig(MpeZoneLower, 7); return &z }(),
		Upper: func() *MpeZoneConfig { z, _ := NewMpeZoneConfig(MpeZoneUpper, 7); return &z }(),
	})
	_ = pShrink.ProcessMessage(NewControlChange(0, 101, 0))
	_ = pShrink.ProcessMessage(NewControlChange(0, 100, 6))
	_ = pShrink.ProcessMessage(NewControlChange(0, 6, 10))
	if pShrink.Config().Upper == nil || pShrink.Config().Upper.MemberChannels != 4 {
		t.Fatalf("expected upper shrunk to 4, got %+v", pShrink.Config().Upper)
	}

	// MidiFile.Validate MaxEvents & parseTrack truncated VLQs
	overEvs := make([]MidiEvent, MaxEvents+1)
	for i := range MaxEvents {
		overEvs[i] = MidiEvent{DeltaTicks: 0, Kind: NewChannelEventKind(NewNoteOn(0, 60, 100))}
	}
	overEvs[MaxEvents] = eot
	if err := (MidiFile{Format: SmfSingleTrack, Division: NewTicksPerQuarter(480), Tracks: []MidiTrack{{Events: overEvs}}}).Validate(); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected MidiFile.Validate MaxEvents exceeded")
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x80})); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatal("expected truncated delta VLQ error")
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00})); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatal("expected missing status after delta VLQ error")
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0xF0, 0x80})); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatal("expected truncated SysEx len VLQ error")
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0xFF, 0x01, 0x80})); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatal("expected truncated Meta len VLQ error")
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0xF0, 0xFF, 0xFF, 0xFF, 0x7F})); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected SysEx MaxVLQValue limit exceeded")
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0xFF, 0x01, 0xFF, 0xFF, 0xFF, 0x7F})); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected Meta MaxVLQValue limit exceeded")
	}
	// Channel 15 partial shrink of lower zone
	pShrink2, _ := NewMpeProcessor(MpeConfiguration{
		Lower: func() *MpeZoneConfig { z, _ := NewMpeZoneConfig(MpeZoneLower, 7); return &z }(),
		Upper: func() *MpeZoneConfig { z, _ := NewMpeZoneConfig(MpeZoneUpper, 7); return &z }(),
	})
	_ = pShrink2.ProcessMessage(NewControlChange(15, 101, 0))
	_ = pShrink2.ProcessMessage(NewControlChange(15, 100, 6))
	_ = pShrink2.ProcessMessage(NewControlChange(15, 6, 10))
	if pShrink2.Config().Lower == nil || pShrink2.Config().Lower.MemberChannels != 4 {
		t.Fatalf("expected lower shrunk to 4, got %+v", pShrink2.Config().Lower)
	}
	// Zero-value TempoMap defensive safety
	zeroTM := &TempoMap{ticksPerQuarter: 0, changes: []TempoChange{{Tick: 0, MicrosecondsPerQuarter: 0}}}
	if _, err := zeroTM.TickToMicros(1); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected zero ppqn error")
	}
	if _, err := zeroTM.TickToSamples(1, 48000); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected zero ppqn error")
	}
	if _, err := zeroTM.MicrosToTick(1); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected zero ppqn error")
	}
	if _, err := zeroTM.SamplesToTick(1, 48000); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected zero ppqn error")
	}
	zeroTempoTM := &TempoMap{ticksPerQuarter: 480, changes: []TempoChange{{Tick: 0, MicrosecondsPerQuarter: 0}}}
	if _, err := zeroTempoTM.MicrosToTick(1); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected zero tempo error")
	}
	if _, err := zeroTempoTM.SamplesToTick(1, 48000); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected zero tempo error")
	}
}
