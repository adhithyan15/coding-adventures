package midicore

import (
	"bytes"
	"errors"
	"math"
	"testing"
)

// Pure oracle models matching code/specs/midi-core.warrant verbatim.

func low7U32(b uint8) uint32 {
	return uint32(b & 127)
}

func vlq1Model(b0 uint8) (VlqDecoded, ErrorKind, bool) {
	if b0 < 128 {
		return VlqDecoded{Value: low7U32(b0), Consumed: 1}, 0, true
	}
	return VlqDecoded{}, ErrKindUnexpectedEOF, false
}

func vlq2Model(b0, b1 uint8) (VlqDecoded, ErrorKind, bool) {
	if b0 < 128 {
		return VlqDecoded{Value: low7U32(b0), Consumed: 1}, 0, true
	}
	if b1 < 128 {
		return VlqDecoded{Value: (low7U32(b0) << 7) | low7U32(b1), Consumed: 2}, 0, true
	}
	return VlqDecoded{}, ErrKindUnexpectedEOF, false
}

func vlq3Model(b0, b1, b2 uint8) (VlqDecoded, ErrorKind, bool) {
	if b0 < 128 || b1 < 128 {
		return vlq2Model(b0, b1)
	}
	if b2 < 128 {
		v := (low7U32(b0) << 14) | (low7U32(b1) << 7) | low7U32(b2)
		return VlqDecoded{Value: v, Consumed: 3}, 0, true
	}
	return VlqDecoded{}, ErrKindUnexpectedEOF, false
}

func vlq4Model(b0, b1, b2, b3 uint8) (VlqDecoded, ErrorKind, bool) {
	if b0 < 128 || b1 < 128 || b2 < 128 {
		return vlq3Model(b0, b1, b2)
	}
	if b3 < 128 {
		v := (low7U32(b0) << 21) | (low7U32(b1) << 14) | (low7U32(b2) << 7) | low7U32(b3)
		return VlqDecoded{Value: v, Consumed: 4}, 0, true
	}
	return VlqDecoded{}, ErrKindVLQTooLong, false
}

func encodeVLQModel(v uint32) ([]byte, ErrorKind, bool) {
	if v > 268435455 {
		return nil, ErrKindVLQOverflow, false
	}
	if v < 128 {
		return []byte{byte(v & 127)}, 0, true
	}
	if v < 16384 {
		return []byte{byte((v>>7)&127) | 128, byte(v & 127)}, 0, true
	}
	if v < 2097152 {
		return []byte{byte((v>>14)&127) | 128, byte((v>>7)&127) | 128, byte(v & 127)}, 0, true
	}
	return []byte{
		byte((v>>21)&127) | 128,
		byte((v>>14)&127) | 128,
		byte((v>>7)&127) | 128,
		byte(v & 127),
	}, 0, true
}

func assertResultEq[T comparable](t *testing.T, label string, got T, err error, want T, wantKind ErrorKind, wantOk bool) {
	t.Helper()
	if wantOk {
		if err != nil {
			t.Fatalf("%s: unexpected err %v", label, err)
		}
		if got != want {
			t.Fatalf("%s: got %+v, want %+v", label, got, want)
		}
		return
	}
	if err == nil {
		t.Fatalf("%s: expected error kind %s, got ok %+v", label, wantKind, got)
	}
	var me *MidiError
	if !errors.As(err, &me) || me.Kind != wantKind {
		t.Fatalf("%s: got error %v, want kind %s", label, err, wantKind)
	}
}

func TestWarrantExamples(t *testing.T) {
	// VLQ decode examples
	dec, err := DecodeVLQChecked([]byte{})
	assertResultEq(t, "vlq_decode_empty_rejected", dec, err, VlqDecoded{}, ErrKindUnexpectedEOF, false)

	dec, err = DecodeVLQChecked([]byte{0x00})
	assertResultEq(t, "vlq_decode_zero", dec, err, VlqDecoded{0, 1}, 0, true)

	dec, err = DecodeVLQChecked([]byte{0x7f})
	assertResultEq(t, "vlq_decode_127", dec, err, VlqDecoded{127, 1}, 0, true)

	dec, err = DecodeVLQChecked([]byte{0x81, 0x00})
	assertResultEq(t, "vlq_decode_128", dec, err, VlqDecoded{128, 2}, 0, true)

	dec, err = DecodeVLQChecked([]byte{0xff, 0xff, 0xff, 0x7f})
	assertResultEq(t, "vlq_decode_max_28bit", dec, err, VlqDecoded{268435455, 4}, 0, true)

	dec, err = DecodeVLQChecked([]byte{0x81, 0x80, 0x80, 0x80, 0x00})
	assertResultEq(t, "vlq_decode_five_byte_rejected", dec, err, VlqDecoded{}, ErrKindVLQTooLong, false)

	dec, err = DecodeVLQChecked([]byte{0x81})
	assertResultEq(t, "vlq_decode_truncated_rejected", dec, err, VlqDecoded{}, ErrKindUnexpectedEOF, false)

	// VLQ encode examples
	enc, err := EncodeVLQ(0)
	if err != nil || !bytes.Equal(enc, []byte{0x00}) {
		t.Fatalf("vlq_encode_zero: %x %v", enc, err)
	}
	enc, err = EncodeVLQ(127)
	if err != nil || !bytes.Equal(enc, []byte{0x7f}) {
		t.Fatalf("vlq_encode_127: %x %v", enc, err)
	}
	enc, err = EncodeVLQ(128)
	if err != nil || !bytes.Equal(enc, []byte{0x81, 0x00}) {
		t.Fatalf("vlq_encode_128: %x %v", enc, err)
	}
	enc, err = EncodeVLQ(268435455)
	if err != nil || !bytes.Equal(enc, []byte{0xff, 0xff, 0xff, 0x7f}) {
		t.Fatalf("vlq_encode_max: %x %v", enc, err)
	}
	_, err = EncodeVLQ(268435456)
	assertResultEq(t, "vlq_encode_overflow_rejected", uint32(0), err, 0, ErrKindVLQOverflow, false)

	// MPE pitch bend examples
	mc, err := MpePitchBendMillicents(8192, 48)
	assertResultEq(t, "mpe_bend_center", mc, err, Millicents{0}, 0, true)

	mc, err = MpePitchBendMillicents(0, 48)
	assertResultEq(t, "mpe_bend_min_48", mc, err, Millicents{-4800000}, 0, true)

	mc, err = MpePitchBendMillicents(16383, 48)
	assertResultEq(t, "mpe_bend_max_48", mc, err, Millicents{4799414}, 0, true)

	mc, err = MpePitchBendMillicents(16384, 48)
	assertResultEq(t, "mpe_bend_over_14bit_rejected", mc, err, Millicents{}, ErrKindInvalidParameter, false)

	mc, err = MpePitchBendMillicents(8192, 97)
	assertResultEq(t, "mpe_bend_over_range_rejected", mc, err, Millicents{}, ErrKindInvalidParameter, false)

	// Tempo examples
	sc, err := TicksToSampleCount(480, 480, 500000, 48000)
	assertResultEq(t, "ticks_to_samples_quarter_120bpm_48k", sc, err, SampleCount{24000}, 0, true)

	sc, err = TicksToSampleCount(480, 0, 500000, 48000)
	assertResultEq(t, "ticks_to_samples_zero_ppqn_rejected", sc, err, SampleCount{}, ErrKindInvalidParameter, false)

	sc, err = TicksToSampleCount(480, 480, 0, 48000)
	assertResultEq(t, "ticks_to_samples_zero_tempo_rejected", sc, err, SampleCount{}, ErrKindInvalidParameter, false)

	sc, err = TicksToSampleCount(480, 480, 500000, 0)
	assertResultEq(t, "ticks_to_samples_zero_sr_rejected", sc, err, SampleCount{}, ErrKindInvalidParameter, false)

	sc, err = TicksToSampleCount(math.MaxUint64, 1, 16777215, 384000)
	assertResultEq(t, "ticks_to_samples_overflow_rejected", sc, err, SampleCount{}, ErrKindArithmeticOverflow, false)

	mic, err := TicksToMicrosCount(480, 480, 500000)
	assertResultEq(t, "ticks_to_micros_quarter_120bpm", mic, err, MicrosCount{500000}, 0, true)

	mic, err = TicksToMicrosCount(480, 0, 500000)
	assertResultEq(t, "ticks_to_micros_zero_ppqn_rejected", mic, err, MicrosCount{}, ErrKindInvalidParameter, false)
}

func TestWarrantClaims(t *testing.T) {
	// Claim: decode_vlq_one_byte_matches_model (exhaustive 256)
	for b0 := range 256 {
		got, err := DecodeVLQChecked([]byte{uint8(b0)})
		want, wk, ok := vlq1Model(uint8(b0))
		assertResultEq(t, "vlq1", got, err, want, wk, ok)
	}

	// Claim: decode_vlq_two_bytes_matches_model (exhaustive 65536)
	buf2 := make([]byte, 2)
	for b0 := range 256 {
		buf2[0] = uint8(b0)
		for b1 := range 256 {
			buf2[1] = uint8(b1)
			got, err := DecodeVLQChecked(buf2)
			want, wk, ok := vlq2Model(uint8(b0), uint8(b1))
			assertResultEq(t, "vlq2", got, err, want, wk, ok)
		}
	}

	// Claims: decode_vlq_three_bytes_matches_model & four_bytes_matches_model (exhaustive w in 0..65535)
	buf3 := []byte{129, 0, 0}
	buf4 := []byte{129, 128, 0, 0}
	for w := range 65536 {
		hi := uint8(w >> 8)
		lo := uint8(w)
		buf3[1], buf3[2] = hi, lo
		got3, err3 := DecodeVLQChecked(buf3)
		want3, wk3, ok3 := vlq3Model(129, hi, lo)
		assertResultEq(t, "vlq3", got3, err3, want3, wk3, ok3)

		buf4[2], buf4[3] = hi, lo
		got4, err4 := DecodeVLQChecked(buf4)
		want4, wk4, ok4 := vlq4Model(129, 128, hi, lo)
		assertResultEq(t, "vlq4", got4, err4, want4, wk4, ok4)
	}

	// Claim: decode_vlq_five_cont_bytes_rejected
	buf5 := []byte{0, 0, 0x80, 0x80, 0x00}
	for b0 := 0; b0 < 256; b0 += 17 {
		for b1 := 0; b1 < 256; b1 += 17 {
			buf5[0] = uint8(b0) | 128
			buf5[1] = uint8(b1) | 128
			got, err := DecodeVLQChecked(buf5)
			assertResultEq(t, "vlq5", got, err, VlqDecoded{}, ErrKindVLQTooLong, false)
		}
	}

	// Claims: encode_vlq_matches_model, encode_vlq_decode_roundtrip, encode_vlq_rejects_overflow
	var rng splitMix64
	rng.state = 0x5741_5252_414E_5431
	testVals := []uint32{0, 1, 127, 128, 16383, 16384, 2097151, 2097152, MaxVLQValue, MaxVLQValue + 1, math.MaxUint32}
	for range 2000 {
		testVals = append(testVals, uint32(rng.bounded(uint64(MaxVLQValue)+1)))
		testVals = append(testVals, MaxVLQValue+1+uint32(rng.bounded(1_000_000)))
	}
	for _, v := range testVals {
		got, err := EncodeVLQ(v)
		want, wk, ok := encodeVLQModel(v)
		if ok {
			if err != nil || !bytes.Equal(got, want) {
				t.Fatalf("encode_vlq(%d) = %x, %v; want %x", v, got, err, want)
			}
			dec, derr := DecodeVLQChecked(got)
			if derr != nil || dec.Value != v || int(dec.Consumed) != len(got) {
				t.Fatalf("roundtrip(%d) failed: dec=%+v err=%v", v, dec, derr)
			}
		} else {
			assertResultEq(t, "encode_vlq_overflow", len(got), err, 0, wk, false)
		}
	}

	// Claims: mpe_pitch_bend_matches_model, rejects invalid bend & range
	for bend := 0; bend <= 16500; bend += 73 {
		for br := 0; br <= 105; br += 7 {
			got, err := MpePitchBendMillicents(uint16(bend), uint8(br))
			if bend <= 16383 && br <= 96 {
				want := Millicents{CentsX1000: ((int64(bend) - 8192) * int64(br) * 100000) / 8192}
				assertResultEq(t, "mpe_bend", got, err, want, 0, true)
			} else {
				assertResultEq(t, "mpe_bend_err", got, err, Millicents{}, ErrKindInvalidParameter, false)
			}
		}
	}

	// Claims: ticks_to_samples & ticks_to_micros against exact bounded oracle
	ppqns := []uint16{0, 1, 24, 96, 480, 960, 32767, 32768, 65535}
	tempos := []uint32{0, 1, 250_000, 500_000, 1_000_000, 16_777_215, 16_777_216, math.MaxUint32}
	srs := []uint32{0, 1, 8000, 44100, 48000, 96000, 384000, 384001, math.MaxUint32}
	tickList := []uint64{0, 1, 480, 960, 100_000, 2_000_000}

	for _, ticks := range tickList {
		for _, ppqn := range ppqns {
			for _, us := range tempos {
				gotMic, errMic := TicksToMicrosCount(ticks, ppqn, us)
				if ppqn >= 1 && ppqn <= 32767 && us >= 1 && us <= 16777215 {
					want := MicrosCount{Micros: (ticks * uint64(us)) / uint64(ppqn)}
					assertResultEq(t, "ticks_to_micros", gotMic, errMic, want, 0, true)
				} else {
					assertResultEq(t, "ticks_to_micros_bad", gotMic, errMic, MicrosCount{}, ErrKindInvalidParameter, false)
				}
				for _, sr := range srs {
					gotSmp, errSmp := TicksToSampleCount(ticks, ppqn, us, sr)
					if ppqn >= 1 && ppqn <= 32767 && us >= 1 && us <= 16777215 && sr >= 1 && sr <= 384000 {
						num, _ := u128From64(ticks).checkedMul64(uint64(us))
						num, _ = num.checkedMul64(uint64(sr))
						q, _ := num.divToU64(uint64(ppqn) * 1_000_000)
						assertResultEq(t, "ticks_to_samples", gotSmp, errSmp, SampleCount{Samples: q}, 0, true)
					} else {
						assertResultEq(t, "ticks_to_samples_bad", gotSmp, errSmp, SampleCount{}, ErrKindInvalidParameter, false)
					}
				}
			}
		}
	}
}
