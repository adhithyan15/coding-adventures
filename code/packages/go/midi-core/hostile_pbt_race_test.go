package midicore

import (
	"encoding/binary"
	"errors"
	"fmt"
	"math"
	"testing"
)

type splitMix64 struct {
	state uint64
}

func (s *splitMix64) nextU64() uint64 {
	s.state += 0x9e3779b97f4a7c15
	z := s.state
	z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9
	z = (z ^ (z >> 27)) * 0x94d049bb133111eb
	return z ^ (z >> 31)
}

func (s *splitMix64) bounded(n uint64) uint64 {
	threshold := (-n) % n
	for {
		x := s.nextU64()
		if x >= threshold {
			return x % n
		}
	}
}

func buildTestSMF(format, tracks, division uint16, chunks ...[]byte) []byte {
	var out []byte
	out = append(out, 'M', 'T', 'h', 'd')
	out = binary.BigEndian.AppendUint32(out, 6)
	out = binary.BigEndian.AppendUint16(out, format)
	out = binary.BigEndian.AppendUint16(out, tracks)
	out = binary.BigEndian.AppendUint16(out, division)
	for _, ch := range chunks {
		out = append(out, 'M', 'T', 'r', 'k')
		out = binary.BigEndian.AppendUint32(out, uint32(len(ch)))
		out = append(out, ch...)
	}
	return out
}

func TestHostileVLQAndSMFHeaders(t *testing.T) {
	if _, _, err := DecodeVLQ(nil); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatalf("empty vlq: %v", err)
	}
	if _, err := DecodeVLQChecked([]byte{0x80}); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatalf("truncated vlq: %v", err)
	}
	if _, err := DecodeVLQChecked([]byte{0x81, 0x80, 0x80}); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatalf("3-byte truncated vlq: %v", err)
	}
	if _, err := DecodeVLQChecked([]byte{0x80, 0x80, 0x80, 0x80, 0x00}); !errors.Is(err, ErrVLQTooLong) {
		t.Fatalf("5-byte vlq: %v", err)
	}
	if _, _, err := DecodeVLQ([]byte{0xFF, 0xFF, 0xFF, 0xFF}); !errors.Is(err, ErrVLQTooLong) {
		t.Fatalf("4-cont vlq: %v", err)
	}
	if _, err := EncodeVLQ(MaxVLQValue + 1); !errors.Is(err, ErrVLQOverflow) {
		t.Fatalf("overflow vlq: %v", err)
	}

	// Truncated header
	if _, err := ParseSMF([]byte("MThd\x00\x00\x00\x06\x00\x00")); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatalf("truncated hdr: %v", err)
	}
	// Bad magic
	if _, err := ParseSMF([]byte("RIFF\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0")); !errors.Is(err, ErrInvalidHeader) {
		t.Fatalf("bad magic: %v", err)
	}
	// MThd length != 6
	badLen := buildTestSMF(0, 1, 480, []byte{0x00, 0xFF, 0x2F, 0x00})
	badLen[7] = 7
	if _, err := ParseSMF(badLen); !errors.Is(err, ErrInvalidHeader) {
		t.Fatalf("bad MThd len: %v", err)
	}
	// Unsupported format 3
	if _, err := ParseSMF(buildTestSMF(3, 1, 480, []byte{0x00, 0xFF, 0x2F, 0x00})); !errors.Is(err, ErrInvalidHeader) {
		t.Fatalf("format 3: %v", err)
	}
	// Format 0 with 2 tracks
	if _, err := ParseSMF(buildTestSMF(0, 2, 480, []byte{0x00, 0xFF, 0x2F, 0x00}, []byte{0x00, 0xFF, 0x2F, 0x00})); !errors.Is(err, ErrInvalidHeader) {
		t.Fatalf("format 0 2 tracks: %v", err)
	}
	// Zero tracks & > MaxTracks
	if _, err := ParseSMF(buildTestSMF(1, 0, 480)); !errors.Is(err, ErrInvalidHeader) {
		t.Fatalf("0 tracks: %v", err)
	}
	if _, err := ParseSMF(buildTestSMF(1, MaxTracks+1, 480)); !errors.Is(err, ErrLimitExceeded) {
		t.Fatalf("> MaxTracks: %v", err)
	}
	// Zero PPQN & bad SMPTE
	if _, err := ParseSMF(buildTestSMF(0, 1, 0, []byte{0x00, 0xFF, 0x2F, 0x00})); !errors.Is(err, ErrInvalidHeader) {
		t.Fatalf("0 ppqn: %v", err)
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 0x9010, []byte{0x00, 0xFF, 0x2F, 0x00})); !errors.Is(err, ErrInvalidHeader) {
		t.Fatalf("bad smpte fps: %v", err)
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 0xE800, []byte{0x00, 0xFF, 0x2F, 0x00})); !errors.Is(err, ErrInvalidHeader) {
		t.Fatalf("bad smpte sub: %v", err)
	}
	// Allocation bomb (declared MTrk len = 0xFFFFFFFF)
	bomb := append([]byte("MThd\x00\x00\x00\x06\x00\x00\x00\x01\x01\xe0"), []byte("MTrk\xff\xff\xff\xff\x00\xff\x2f\x00")...)
	if _, err := ParseSMF(bomb); !errors.Is(err, ErrTrackLengthMismatch) {
		t.Fatalf("MTrk bomb: %v", err)
	}
	// Oversized file upfront
	oversized := make([]byte, MaxMIDIBytes+1)
	if _, err := ParseSMF(oversized); !errors.Is(err, ErrLimitExceeded) {
		t.Fatalf("MaxMIDIBytes: %v", err)
	}
	// Bad MTrk magic & truncated MTrk header
	badTrkHdr := buildTestSMF(0, 1, 480, []byte{0x00, 0xFF, 0x2F, 0x00})
	badTrkHdr[14] = 'X'
	if _, err := ParseSMF(badTrkHdr); !errors.Is(err, ErrInvalidTrackHeader) {
		t.Fatalf("bad MTrk magic: %v", err)
	}
	if _, err := ParseSMF(badTrkHdr[:18]); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatalf("truncated MTrk header: %v", err)
	}
}

func TestHostileRunningStatusAndBombs(t *testing.T) {
	// Missing initial running status
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0x3C, 0x40, 0x00, 0xFF, 0x2F, 0x00})); !errors.Is(err, ErrMissingStatusByte) {
		t.Fatalf("missing initial running status: %v", err)
	}
	// Running status cleared by Meta event
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0x90, 0x3C, 0x40, 0x00, 0xFF, 0x03, 0x00, 0x00, 0x3E, 0x40, 0x00, 0xFF, 0x2F, 0x00})); !errors.Is(err, ErrMissingStatusByte) {
		t.Fatalf("running status after Meta: %v", err)
	}
	// Running status cleared by SysEx F0 / F7
	for _, tag := range []byte{0xF0, 0xF7} {
		if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0x90, 0x3C, 0x40, 0x00, tag, 0x01, 0x7F, 0x00, 0x3E, 0x40, 0x00, 0xFF, 0x2F, 0x00})); !errors.Is(err, ErrMissingStatusByte) {
			t.Fatalf("running status after SysEx 0x%02X: %v", tag, err)
		}
	}
	// Valid running status across multiple NoteOn bytes works
	rsOk := buildTestSMF(0, 1, 480, []byte{0x00, 0x90, 0x3C, 0x40, 0x10, 0x3E, 0x40, 0x00, 0xFF, 0x2F, 0x00})
	if f, err := ParseSMF(rsOk); err != nil || len(f.Tracks[0].Events) != 3 {
		t.Fatalf("valid running status failed: %v", err)
	}

	// Truncated channel msg, invalid data byte, invalid status byte
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0x90, 0x3C})); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatalf("trunc msg: %v", err)
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0x90, 0x80, 0x40, 0x00, 0xFF, 0x2F, 0x00})); !errors.Is(err, ErrInvalidDataByte) {
		t.Fatalf("bad data byte: %v", err)
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0xF8, 0x00, 0xFF, 0x2F, 0x00})); !errors.Is(err, ErrInvalidStatusByte) {
		t.Fatalf("bad status byte: %v", err)
	}
	// SysEx bomb & truncated SysEx
	sysexLen, _ := EncodeVLQ(MaxSysExBytes + 1)
	trk := append([]byte{0x00, 0xF0}, sysexLen...)
	trk = append(trk, 0x00, 0xFF, 0x2F, 0x00)
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, trk)); !errors.Is(err, ErrLimitExceeded) {
		t.Fatalf("SysEx bomb: %v", err)
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0xF0, 0x05, 0x01})); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatalf("SysEx trunc: %v", err)
	}
	// Meta bomb, truncated meta, invalid meta type >= 0x80, non-empty EOT
	metaLen, _ := EncodeVLQ(MaxMetaBytes + 1)
	mtrk := append([]byte{0x00, 0xFF, 0x01}, metaLen...)
	mtrk = append(mtrk, 0x00, 0xFF, 0x2F, 0x00)
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, mtrk)); !errors.Is(err, ErrLimitExceeded) {
		t.Fatalf("Meta bomb: %v", err)
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0xFF})); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatalf("Meta type trunc: %v", err)
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0xFF, 0x80, 0x00, 0x00, 0xFF, 0x2F, 0x00})); !errors.Is(err, ErrInvalidDataByte) {
		t.Fatalf("Meta type >= 0x80: %v", err)
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0xFF, 0x01, 0x04, 0x01})); !errors.Is(err, ErrUnexpectedEOF) {
		t.Fatalf("Meta payload trunc: %v", err)
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0xFF, 0x2F, 0x01, 0x00})); !errors.Is(err, ErrTrackLengthMismatch) {
		t.Fatalf("Non-empty EOT: %v", err)
	}

	// Missing EOT, trailing bytes inside MTrk, trailing bytes after MTrk
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0x90, 0x3C, 0x40})); !errors.Is(err, ErrTrackLengthMismatch) {
		t.Fatalf("missing EOT: %v", err)
	}
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, []byte{0x00, 0xFF, 0x2F, 0x00, 0x00, 0x90, 0x3C, 0x40})); !errors.Is(err, ErrTrackLengthMismatch) {
		t.Fatalf("trailing inside MTrk: %v", err)
	}
	trailing := append(buildTestSMF(0, 1, 480, []byte{0x00, 0xFF, 0x2F, 0x00}), 0x01, 0x02)
	if _, err := ParseSMF(trailing); !errors.Is(err, ErrInvalidTrackHeader) {
		t.Fatalf("trailing after MTrk: %v", err)
	}

	// MaxEvents cap (500_000 NoteOn + EndOfTrack = 500_001)
	bigTrk := make([]byte, 0, MaxEvents*4+4)
	for range MaxEvents {
		bigTrk = append(bigTrk, 0x00, 0x90, 0x3C, 0x40)
	}
	bigTrk = append(bigTrk, 0x00, 0xFF, 0x2F, 0x00)
	if _, err := ParseSMF(buildTestSMF(0, 1, 480, bigTrk)); !errors.Is(err, ErrLimitExceeded) {
		t.Fatalf("MaxEvents cap: %v", err)
	}
}

func TestHostileTempoAndMpeGuards(t *testing.T) {
	if _, err := TicksToSamplesChecked(math.MaxUint64, 1, 16777215, 384000); !errors.Is(err, ErrArithmeticOverflow) {
		t.Fatal("expected overflow")
	}
	if _, err := TicksToMicrosChecked(math.MaxUint64, 1, 16777215); !errors.Is(err, ErrArithmeticOverflow) {
		t.Fatal("expected overflow")
	}
	if _, err := MicrosToTicksChecked(math.MaxUint64, 32767, 1); !errors.Is(err, ErrArithmeticOverflow) {
		t.Fatal("expected overflow")
	}
	if _, err := SamplesToTicksChecked(math.MaxUint64, 32767, 1, 1); !errors.Is(err, ErrArithmeticOverflow) {
		t.Fatal("expected overflow")
	}

	for _, bad := range []float64{math.NaN(), math.Inf(1), math.Inf(-1), 0.0, -120.0} {
		if _, err := BPMToUsPerQuarter(bad); err == nil {
			t.Fatalf("BPMToUsPerQuarter(%v) should fail", bad)
		}
		if _, err := MpeNoteFrequencyHz(69, 8192, 48, bad); err == nil {
			t.Fatalf("MpeNoteFrequencyHz(%v) should fail", bad)
		}
	}
	for _, bad := range []float64{math.NaN(), math.Inf(1), math.Inf(-1)} {
		if _, err := SemitonesToPitchBend14(bad, 48); err == nil {
			t.Fatal("expected SemitonesToPitchBend14 non-finite err")
		}
		if _, err := EncodeMeendGlide(1, bad, 0.0, 48, 8, 10); err == nil {
			t.Fatal("expected EncodeMeendGlide start non-finite err")
		}
		if _, err := EncodeMeendGlide(1, 0.0, bad, 48, 8, 10); err == nil {
			t.Fatal("expected EncodeMeendGlide end non-finite err")
		}
	}
	if _, err := SemitonesToPitchBend14(0.0, 0); err == nil {
		t.Fatal("expected range 0 err")
	}

	// Overlapping MPE zones rejected
	l, _ := NewMpeZoneConfig(MpeZoneLower, 8)
	u, _ := NewMpeZoneConfig(MpeZoneUpper, 7)
	if _, err := NewMpeConfiguration(&l, &u); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected overlapping zones rejection")
	}

	// Non-monotonic and oversized tempo changes rejected
	if _, err := NewTempoMap(480, []TempoChange{{Tick: 100, MicrosecondsPerQuarter: 500000}, {Tick: 50, MicrosecondsPerQuarter: 400000}}); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected non-monotonic tempo rejection")
	}
	tooMany := make([]TempoChange, MaxTempoChanges+1)
	for i := range tooMany {
		tooMany[i] = TempoChange{Tick: uint64(i), MicrosecondsPerQuarter: 500000}
	}
	if _, err := NewTempoMap(480, tooMany); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected MaxTempoChanges rejection")
	}

	// Extreme finite meend endpoints & NRPN clearing RPN
	if _, err := EncodeMeendGlide(1, 0, 2, 48, 0, 10); !errors.Is(err, ErrInvalidParameter) {
		t.Fatal("expected steps==0 rejection")
	}
	if _, err := EncodeMeendGlide(1, 0, 2, 48, MaxEvents+1, 10); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("expected steps > MaxEvents rejection")
	}
	if _, err := EncodeMeendGlide(1, 0, 2, 48, 2, MaxVLQValue+1); !errors.Is(err, ErrVLQOverflow) {
		t.Fatal("expected stepDeltaTicks > MaxVLQValue rejection")
	}
	extreme, err := EncodeMeendGlide(1, -math.MaxFloat64, math.MaxFloat64, 48, 3, 10)
	if err != nil || len(extreme) != 3 {
		t.Fatalf("extreme finite meend failed: %v", err)
	}
	if extreme[0].Kind.Channel.PitchBend != 0 || extreme[1].Kind.Channel.PitchBend != PitchBendCenter || extreme[2].Kind.Channel.PitchBend != PitchBendMax {
		t.Fatalf("unexpected extreme meend bends: %+v", extreme)
	}

	proc, _ := NewMpeProcessor(MpeConfiguration{})
	for _, cc := range [][2]uint8{{101, 0}, {100, 6}, {6, 15}, {99, 1}, {98, 20}, {6, 0}} {
		if err := proc.ProcessMessage(NewControlChange(0, cc[0], cc[1])); err != nil {
			t.Fatal(err)
		}
	}
	if proc.Config().Lower == nil || proc.Config().Lower.MemberChannels != 15 {
		t.Fatal("NRPN Data Entry must not wipe out Lower Zone")
	}
}

func TestPBTSplitMix64(t *testing.T) {
	// 1. VLQ roundtrip & canonical length
	rng := splitMix64{state: 0x4D49_4449_564C_5131}
	for range 2000 {
		var val uint32
		switch rng.bounded(5) {
		case 0:
			val = uint32(rng.bounded(0x80))
		case 1:
			val = 0x80 + uint32(rng.bounded(0x4000-0x80))
		case 2:
			val = 0x4000 + uint32(rng.bounded(0x20_0000-0x4000))
		case 3:
			val = 0x20_0000 + uint32(rng.bounded(uint64(MaxVLQValue-0x20_0000+1)))
		default:
			val = uint32(rng.bounded(uint64(MaxVLQValue) + 1))
		}
		enc, err := EncodeVLQ(val)
		if err != nil || len(enc) < 1 || len(enc) > 4 {
			t.Fatalf("encode %d failed: %v", val, err)
		}
		dec, err := DecodeVLQChecked(enc)
		if err != nil || dec.Value != val || int(dec.Consumed) != len(enc) {
			t.Fatalf("decode(%x) = %+v, %v; want %d", enc, dec, err, val)
		}
	}

	// 2. SMF encode -> parse roundtrip
	rng = splitMix64{state: 0x534D_465F_524F_554E}
	for c := range 100 {
		format := SmfFormat(rng.bounded(3))
		trackCount := 1
		if format != SmfSingleTrack {
			trackCount = 1 + int(rng.bounded(5))
		}
		var div TimeDivision
		if c%5 == 0 {
			fpsList := []SmpteFps{SmpteFps24, SmpteFps25, SmpteFps29Drop, SmpteFps30}
			div = NewSmpteDivision(fpsList[rng.bounded(4)], 1+uint8(rng.bounded(80)))
		} else {
			div = NewTicksPerQuarter(1 + uint16(rng.bounded(1920)))
		}
		tracks := make([]MidiTrack, trackCount)
		for ti := range trackCount {
			evCount := 1 + int(rng.bounded(20))
			events := make([]MidiEvent, 0, evCount+1)
			for range evCount {
				dt := uint32(rng.bounded(50_000))
				ch := uint8(rng.bounded(16))
				var kind MidiEventKind
				switch rng.bounded(9) {
				case 0:
					kind = NewChannelEventKind(NewNoteOff(ch, uint8(rng.bounded(128)), uint8(rng.bounded(128))))
				case 1:
					kind = NewChannelEventKind(NewNoteOn(ch, uint8(rng.bounded(128)), uint8(rng.bounded(128))))
				case 2:
					kind = NewChannelEventKind(NewPolyAftertouch(ch, uint8(rng.bounded(128)), uint8(rng.bounded(128))))
				case 3:
					kind = NewChannelEventKind(NewControlChange(ch, uint8(rng.bounded(128)), uint8(rng.bounded(128))))
				case 4:
					kind = NewChannelEventKind(NewProgramChange(ch, uint8(rng.bounded(128))))
				case 5:
					kind = NewChannelEventKind(NewChannelPressure(ch, uint8(rng.bounded(128))))
				case 6:
					kind = NewChannelEventKind(NewPitchBend(ch, uint16(rng.bounded(uint64(PitchBendMax)+1))))
				case 7:
					plen := int(rng.bounded(24))
					payload := make([]byte, plen)
					for i := range payload {
						payload[i] = uint8(rng.bounded(128))
					}
					sx := SysExF0
					if rng.bounded(2) == 1 {
						sx = SysExF7
					}
					kind = NewSysExEventKind(sx, payload)
				default:
					us := 200_000 + uint32(rng.bounded(800_000))
					kind = NewMetaEventKind(0x51, []byte{byte(us >> 16), byte(us >> 8), byte(us)})
				}
				events = append(events, MidiEvent{DeltaTicks: dt, Kind: kind})
			}
			events = append(events, MidiEvent{DeltaTicks: uint32(rng.bounded(480)), Kind: NewMetaEventKind(0x2F, []byte{})})
			tracks[ti] = MidiTrack{Events: events}
		}
		file, err := NewMidiFile(format, div, tracks)
		if err != nil {
			t.Fatal(err)
		}
		raw, err := EncodeSMF(file)
		if err != nil {
			t.Fatal(err)
		}
		reparsed, err := ParseSMF(raw)
		if err != nil || len(reparsed.Tracks) != len(file.Tracks) || reparsed.Format != file.Format || reparsed.Division != file.Division {
			t.Fatalf("SMF roundtrip failed: %v", err)
		}
	}

	// 3. TempoMap monotonicity & inverse bounds
	rng = splitMix64{state: 0x5445_4D50_4F5F_4D41}
	for range 150 {
		ppqn := 1 + uint16(rng.bounded(1920))
		sr := 8_000 + uint32(rng.bounded(184_000))
		nChanges := 1 + int(rng.bounded(8))
		var tick uint64
		changes := make([]TempoChange, nChanges)
		for i := range nChanges {
			changes[i] = TempoChange{Tick: tick, MicrosecondsPerQuarter: 100_000 + uint32(rng.bounded(1_500_000))}
			tick += 1 + rng.bounded(10_000)
		}
		tm, err := NewTempoMap(ppqn, changes)
		if err != nil {
			t.Fatal(err)
		}
		var prevUs, prevSmp uint64
		for step := range uint64(16) {
			probe := step*1500 + rng.bounded(500)
			us, err := tm.TickToMicros(probe)
			if err != nil || us < prevUs {
				t.Fatalf("TickToMicros non-monotonic: %d < %d (%v)", us, prevUs, err)
			}
			smp, err := tm.TickToSamples(probe, sr)
			if err != nil || smp < prevSmp {
				t.Fatalf("TickToSamples non-monotonic: %d < %d (%v)", smp, prevSmp, err)
			}
			prevUs, prevSmp = us, smp
			backUs, err := tm.MicrosToTick(us)
			if err != nil || backUs > probe {
				t.Fatalf("MicrosToTick inverse bound failed: %d > %d (%v)", backUs, probe, err)
			}
			backSmp, err := tm.SamplesToTick(smp, sr)
			if err != nil || backSmp > probe {
				t.Fatalf("SamplesToTick inverse bound failed: %d > %d (%v)", backSmp, probe, err)
			}
		}
	}

	// 4. Random mutated bytes never panic
	rng = splitMix64{state: 0xDEAF_BEEF_CAFE_BABE}
	for range 1000 {
		length := int(rng.bounded(96))
		buf := make([]byte, length)
		for i := range buf {
			buf[i] = byte(rng.nextU64())
		}
		if length >= 14 && rng.bounded(2) == 0 {
			copy(buf[0:8], "MThd\x00\x00\x00\x06")
		}
		_, _ = DecodeVLQChecked(buf)
		_, _ = ParseSMF(buf)
	}
}

func TestConcurrentRaceSafety(t *testing.T) {
	file, err := NewMidiFile(SmfSingleTrack, NewTicksPerQuarter(480), []MidiTrack{
		{Events: []MidiEvent{
			{DeltaTicks: 0, Kind: NewMetaEventKind(0x51, []byte{0x07, 0xA1, 0x20})},
			{DeltaTicks: 0, Kind: NewChannelEventKind(NewNoteOn(1, 60, 100))},
			{DeltaTicks: 480, Kind: NewChannelEventKind(NewPitchBend(1, 12000))},
			{DeltaTicks: 480, Kind: NewChannelEventKind(NewNoteOff(1, 60, 0))},
			{DeltaTicks: 0, Kind: NewMetaEventKind(0x2F, nil)},
		}},
	})
	if err != nil {
		t.Fatal(err)
	}
	smfBytes, err := EncodeSMF(file)
	if err != nil {
		t.Fatal(err)
	}
	tm, err := TempoMapFromMidiFile(file)
	if err != nil {
		t.Fatal(err)
	}

	t.Run("workers", func(t *testing.T) {
		for g := range 8 {
			id := g
			t.Run(fmt.Sprintf("worker_%d", id), func(t *testing.T) {
				t.Parallel()
				proc, err := NewMpeProcessor(DefaultLower15MpeConfiguration())
				if err != nil {
					t.Fatalf("worker %d NewMpeProcessor: %v", id, err)
				}
				for iter := range 50 {
					parsed, err := ParseSMF(smfBytes)
					if err != nil || len(parsed.Tracks) != 1 {
						t.Fatalf("worker %d ParseSMF: %v", id, err)
					}
					reEncoded, err := EncodeSMF(parsed)
					if err != nil || len(reEncoded) != len(smfBytes) {
						t.Fatalf("worker %d EncodeSMF: %v", id, err)
					}
					tick := uint64(480 + iter*12)
					us, err := tm.TickToMicros(tick)
					if err != nil {
						t.Fatalf("worker %d TickToMicros: %v", id, err)
					}
					if back, err := tm.MicrosToTick(us); err != nil || back != tick {
						t.Fatalf("worker %d MicrosToTick: got %d want %d (%v)", id, back, tick, err)
					}
					ch := uint8(1 + (id % 15))
					_ = proc.ProcessMessage(NewNoteOn(ch, 60, 100))
					_ = proc.ProcessMessage(NewPitchBend(ch, uint16(8192+iter)))
					_ = proc.ProcessMessage(NewNoteOff(ch, 60, 0))
					if _, err := DecodeVLQChecked([]byte{0x81, 0x00}); err != nil {
						t.Fatalf("worker %d DecodeVLQChecked: %v", id, err)
					}
					if _, err := MpePitchBendCentsX1000(12000, 48); err != nil {
						t.Fatalf("worker %d MpePitchBendCentsX1000: %v", id, err)
					}
				}
			})
		}
	})
}

func TestRound1AuditRegressions(t *testing.T) {
	// 1. Typed-nil and zero-value MidiError guards.
	var nilME *MidiError
	if got := nilME.Error(); got == "" {
		t.Fatal("expected non-empty string from (*MidiError)(nil).Error()")
	}
	if nilME.Is(ErrInvalidHeader) {
		t.Fatal("expected (*MidiError)(nil).Is(ErrInvalidHeader) == false")
	}
	if ErrInvalidHeader.Is(nilME) {
		t.Fatal("expected ErrInvalidHeader.Is((*MidiError)(nil)) == false")
	}
	if ErrInvalidHeader.Is(nil) {
		t.Fatal("expected ErrInvalidHeader.Is(nil) == false")
	}
	if got := (&MidiError{}).Error(); got == "" {
		t.Fatal("expected non-empty string from zero-value MidiError")
	}

	// 2. Struct-literal MpeConfiguration / MpeZoneConfig validation in BendRangeForChannel & accessors.
	badMemberRange := MpeConfiguration{
		Lower: &MpeZoneConfig{
			Kind:                          MpeZoneLower,
			MemberChannels:                15,
			MemberPitchBendRangeSemitones: 200,
		},
	}
	if _, err := badMemberRange.BendRangeForChannel(1); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected ErrInvalidParameter for MemberPitchBendRangeSemitones=200, got %v", err)
	}
	badMasterRange := MpeConfiguration{
		Upper: &MpeZoneConfig{
			Kind:                          MpeZoneUpper,
			MemberChannels:                4,
			MasterPitchBendRangeSemitones: 200,
		},
	}
	if _, err := badMasterRange.BendRangeForChannel(15); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected ErrInvalidParameter for MasterPitchBendRangeSemitones=200, got %v", err)
	}
	badOverlap := MpeConfiguration{
		Lower: &MpeZoneConfig{Kind: MpeZoneLower, MemberChannels: 8},
		Upper: &MpeZoneConfig{Kind: MpeZoneUpper, MemberChannels: 7},
	}
	if _, err := badOverlap.BendRangeForChannel(1); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected ErrInvalidParameter for overlapping struct-literal zones, got %v", err)
	}
	if (MpeZoneConfig{Kind: MpeZoneUpper, MemberChannels: 200}).ContainsMember(71) {
		t.Fatal("expected ContainsMember to reject MemberChannels > 15 without uint8 underflow")
	}
	if _, err := (MpeZoneConfig{Kind: MpeZoneKind(99)}).WithBendRanges(48, 2); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected ErrInvalidParameter for invalid zone kind in WithBendRanges, got %v", err)
	}
	if _, err := (MpeZoneConfig{Kind: MpeZoneLower, MemberChannels: 16}).WithBendRanges(48, 2); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected ErrInvalidParameter for member_channels > 15 in WithBendRanges, got %v", err)
	}

	// 3. Zero-value MpeProcessor initialization & nil receiver guards.
	var zeroProc MpeProcessor
	st, err := zeroProc.ChannelState(3)
	if err != nil || st.Channel != 3 || st.PitchBend14 != PitchBendCenter || st.SlideCC74 != 64 {
		t.Fatalf("unexpected zero-value MpeProcessor ChannelState(3): %+v, %v", st, err)
	}
	if active := zeroProc.ActiveChannels(); len(active) != 0 {
		t.Fatalf("expected zero active channels on zero MpeProcessor, got %v", active)
	}
	if cfg := zeroProc.Config(); cfg.Lower != nil || cfg.Upper != nil {
		t.Fatalf("expected empty Config on zero MpeProcessor, got %+v", cfg)
	}
	if err := zeroProc.ProcessMessage(NewControlChange(0, 6, 99)); err != nil {
		t.Fatalf("unexpected ProcessMessage error on zero MpeProcessor: %v", err)
	}
	if zeroProc.rpnMSB[0] != 127 || zeroProc.rpnLSB[0] != 127 {
		t.Fatalf("expected null RPN (127,127) on zero MpeProcessor, got (%d,%d)", zeroProc.rpnMSB[0], zeroProc.rpnLSB[0])
	}
	zeroWithCfg := MpeProcessor{config: DefaultLower15MpeConfiguration()}
	if err := zeroWithCfg.ProcessMessage(NewControlChange(0, 6, 12)); err != nil {
		t.Fatalf("unexpected ProcessMessage error: %v", err)
	}
	if br, err := zeroWithCfg.Config().BendRangeForChannel(0); err != nil || br != 2 {
		t.Fatalf("zero MpeProcessor must not pre-arm RPN 0x0000: got bendRange=%d err=%v", br, err)
	}

	var nilProc *MpeProcessor
	if cfg := nilProc.Config(); cfg.Lower != nil || cfg.Upper != nil {
		t.Fatalf("expected empty Config on nil MpeProcessor, got %+v", cfg)
	}
	if active := nilProc.ActiveChannels(); active != nil {
		t.Fatalf("expected nil ActiveChannels on nil MpeProcessor, got %v", active)
	}
	if _, err := nilProc.ChannelState(0); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected ErrInvalidParameter for nil MpeProcessor.ChannelState, got %v", err)
	}
	if err := nilProc.ProcessMessage(NewNoteOn(0, 60, 100)); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected ErrInvalidParameter for nil MpeProcessor.ProcessMessage, got %v", err)
	}

	// 4. Nil *TempoMap receiver guards.
	var nilTM *TempoMap
	if ppqn := nilTM.TicksPerQuarter(); ppqn != 0 {
		t.Fatalf("expected 0 PPQN on nil TempoMap, got %d", ppqn)
	}
	if chg := nilTM.Changes(); chg != nil {
		t.Fatalf("expected nil Changes on nil TempoMap, got %v", chg)
	}
	if _, err := nilTM.TickToMicros(480); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected ErrInvalidParameter on nil TempoMap.TickToMicros, got %v", err)
	}
	if _, err := nilTM.TickToSamples(480, 48000); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected ErrInvalidParameter on nil TempoMap.TickToSamples, got %v", err)
	}
	if _, err := nilTM.MicrosToTick(500_000); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected ErrInvalidParameter on nil TempoMap.MicrosToTick, got %v", err)
	}
	if _, err := nilTM.SamplesToTick(24_000, 48000); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected ErrInvalidParameter on nil TempoMap.SamplesToTick, got %v", err)
	}

	// 5. MpeNoteFrequencyHz subnormal input & output rejection.
	for _, badA4 := range []float64{5e-324, 1e-31, math.Copysign(0.0, -1.0)} {
		if _, err := MpeNoteFrequencyHz(69, PitchBendCenter, 48, badA4); !errors.Is(err, ErrInvalidParameter) {
			t.Fatalf("expected ErrInvalidParameter for a4Hz=%g, got %v", badA4, err)
		}
	}
	if _, err := MpeNoteFrequencyHz(0, 0, 96, 1e-26); !errors.Is(err, ErrInvalidParameter) {
		t.Fatalf("expected ErrInvalidParameter for subnormal computed freq, got %v", err)
	}
	if hz, err := MpeNoteFrequencyHz(69, PitchBendCenter, 48, 1e-30); err != nil || hz != 1e-30 {
		t.Fatalf("expected 1e-30 Hz at boundary, got %g, %v", hz, err)
	}
}
