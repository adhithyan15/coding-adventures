package storagewalfrontierrecord

import (
	"bytes"
	"encoding/binary"
	"testing"

	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
)

func independentCRC32C(data []byte) uint32 {
	crc := uint32(0xffffffff)
	for _, value := range data {
		crc ^= uint32(value)
		for bit := 0; bit < 8; bit++ {
			mask := uint32(0) - (crc & 1)
			crc = (crc >> 1) ^ (0x82f63b78 & mask)
		}
	}
	return ^crc
}

func independentFrame(payload []byte) []byte {
	frame := make([]byte, 12+len(payload)+4)
	copy(frame[:4], "DBRF")
	frame[4] = 1
	binary.LittleEndian.PutUint32(frame[8:12], uint32(len(payload)))
	copy(frame[12:], payload)
	binary.LittleEndian.PutUint32(frame[12+len(payload):], independentCRC32C(frame[:12+len(payload)]))
	return frame
}

func payload(record Record) []byte {
	p := make([]byte, 32)
	copy(p, "DBWF")
	p[4] = 1
	binary.LittleEndian.PutUint64(p[8:16], record.Epoch)
	binary.LittleEndian.PutUint64(p[16:24], record.Generation)
	binary.LittleEndian.PutUint64(p[24:32], record.LastCommitLSN)
	return p
}

func TestIndependentGoldenAndDetachedEncoding(t *testing.T) {
	want := independentFrame(payload(Record{Epoch: 1, Generation: 1, LastCommitLSN: 0}))
	got, err := Encode(Record{Epoch: 1, Generation: 1})
	if err != nil || len(got) != FrameBytes || !bytes.Equal(got, want) {
		t.Fatalf("frame=%x err=%v want=%x", got, err, want)
	}
	decoded, err := Decode(want)
	if err != nil || decoded != (Record{Epoch: 1, Generation: 1}) {
		t.Fatalf("decoded=(%+v,%v)", decoded, err)
	}
	second, err := Encode(Record{Epoch: 1, Generation: 1})
	if err != nil || &got[0] == &second[0] {
		t.Fatal("Encode did not return detached frames")
	}
	got[0] ^= 0xff
	if !bytes.Equal(second, want) {
		t.Fatal("encoding results alias")
	}
	want[12] ^= 0xff
	if decoded, err = Decode(second); err != nil || decoded != (Record{Epoch: 1, Generation: 1}) {
		t.Fatal("Decode aliased input frame")
	}
}

func TestEncodeNumericOrderAndBaselineRankRules(t *testing.T) {
	cases := []struct {
		name   string
		record Record
		want   error
	}{
		{"epoch-first", Record{Epoch: 0, Generation: 0, LastCommitLSN: 1}, ErrEpoch},
		{"epoch-ceiling", Record{Epoch: maxPortable + 1, Generation: 0, LastCommitLSN: 1}, ErrEpoch},
		{"generation-zero", Record{Epoch: 1, Generation: 0, LastCommitLSN: 1}, ErrGeneration},
		{"generation-ceiling", Record{Epoch: 1, Generation: maxPortable + 1, LastCommitLSN: 1}, ErrGeneration},
		{"baseline-rank-zero", Record{Epoch: 1, Generation: 1}, nil},
		{"baseline-rank-one-invalid", Record{Epoch: 1, Generation: 1, LastCommitLSN: 1}, ErrCommitLSN},
		{"later-generation-rank-zero-invalid", Record{Epoch: 1, Generation: 2}, ErrCommitLSN},
		{"later-generation-rank-one-invalid", Record{Epoch: 1, Generation: 2, LastCommitLSN: 1}, ErrCommitLSN},
		{"later-generation-rank-two", Record{Epoch: maxPortable, Generation: maxPortable, LastCommitLSN: 2}, nil},
		{"all-ceilings", Record{Epoch: maxPortable, Generation: maxPortable, LastCommitLSN: maxPortable}, nil},
		{"rank-overflow", Record{Epoch: 1, Generation: 2, LastCommitLSN: maxPortable + 1}, ErrCommitLSN},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			frame, err := Encode(tc.record)
			if err != tc.want {
				t.Fatalf("Encode error=%v want=%v", err, tc.want)
			}
			if err != nil && frame != nil {
				t.Fatalf("refusal returned bytes %x", frame)
			}
			if err == nil {
				got, decodeErr := Decode(frame)
				if decodeErr != nil || got != tc.record {
					t.Fatalf("roundtrip=(%+v,%v)", got, decodeErr)
				}
			}
		})
	}
}

func TestDecodeEveryNoncanonicalWidthRefusesZero(t *testing.T) {
	for width := 0; width <= 64; width++ {
		if width == FrameBytes {
			continue
		}
		t.Run("width", func(t *testing.T) {
			got, err := Decode(make([]byte, width))
			if err != ErrWidth || got != (Record{}) {
				t.Fatalf("width %d=(%+v,%v)", width, got, err)
			}
		})
	}
}

func TestDecodeLowerFrameAndPayloadErrorOrder(t *testing.T) {
	valid := payload(Record{Epoch: 3, Generation: 2, LastCommitLSN: 8})
	lower := independentFrame(valid)
	lower[0] = 'X'
	if got, err := Decode(lower); got != (Record{}) || err != storagerecordframe.ErrMagic {
		t.Fatalf("lower DBRF order=(%+v,%v)", got, err)
	}
	badCRC := independentFrame(valid)
	badCRC[47] ^= 1
	if got, err := Decode(badCRC); got != (Record{}) || err != storagerecordframe.ErrChecksum {
		t.Fatalf("checksum precedence=(%+v,%v)", got, err)
	}
	badLength := independentFrame(valid)
	binary.LittleEndian.PutUint32(badLength[8:12], 31)
	if got, err := Decode(badLength); got != (Record{}) || err != storagerecordframe.ErrPayloadLength {
		t.Fatalf("lower payload length=(%+v,%v)", got, err)
	}
	cases := []struct {
		name   string
		mutate func([]byte)
		want   error
	}{
		{"kind", func(p []byte) { p[0] = 'X'; p[4] = 2; p[5] = 1; p[6] = 1 }, ErrKind},
		{"version", func(p []byte) { p[4] = 2; p[5] = 1; p[6] = 1 }, ErrVersion},
		{"guard", func(p []byte) { p[5] = 1; p[6] = 1 }, ErrGuard},
		{"reserved", func(p []byte) { p[6] = 1 }, ErrReserved},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			p := bytes.Clone(valid)
			tc.mutate(p)
			got, err := Decode(independentFrame(p))
			if err != tc.want || got != (Record{}) {
				t.Fatalf("payload refusal=(%+v,%v), want %v", got, err, tc.want)
			}
		})
	}
}

func TestDecodeNumericFieldOrderAndGuardZero(t *testing.T) {
	for _, tc := range []struct {
		name string
		edit func([]byte)
		want error
	}{
		{"epoch-before-generation", func(p []byte) {
			binary.LittleEndian.PutUint64(p[8:16], 0)
			binary.LittleEndian.PutUint64(p[16:24], 0)
			binary.LittleEndian.PutUint64(p[24:32], 1)
		}, ErrEpoch},
		{"generation-before-rank", func(p []byte) { binary.LittleEndian.PutUint64(p[16:24], 0); binary.LittleEndian.PutUint64(p[24:32], 1) }, ErrGeneration},
		{"rank-rules", func(p []byte) { binary.LittleEndian.PutUint64(p[16:24], 2); binary.LittleEndian.PutUint64(p[24:32], 1) }, ErrCommitLSN},
	} {
		t.Run(tc.name, func(t *testing.T) {
			p := payload(Record{Epoch: 1, Generation: 2, LastCommitLSN: 2})
			tc.edit(p)
			got, err := Decode(independentFrame(p))
			if err != tc.want || got != (Record{}) {
				t.Fatalf("field error=(%+v,%v), want %v", got, err, tc.want)
			}
		})
	}
}

func TestAllSingleBitMutationsOfSelectedFramesRefuse(t *testing.T) {
	frames := [][]byte{}
	for _, record := range []Record{{Epoch: 1, Generation: 1}, {Epoch: 9, Generation: 2, LastCommitLSN: 2}, {Epoch: maxPortable, Generation: maxPortable, LastCommitLSN: maxPortable}} {
		frame, err := Encode(record)
		if err != nil {
			t.Fatal(err)
		}
		frames = append(frames, frame)
	}
	checks := 0
	for _, frame := range frames {
		for bit := 0; bit < len(frame)*8; bit++ {
			mutated := bytes.Clone(frame)
			mutated[bit/8] ^= 1 << uint(bit%8)
			got, err := Decode(mutated)
			if err == nil || got != (Record{}) {
				t.Fatalf("single-bit mutation %d accepted: %+v", bit, got)
			}
			checks++
		}
	}
	if checks != 3*FrameBytes*8 {
		t.Fatalf("checked %d bit flips", checks)
	}
}

func FuzzFrontierFrames(f *testing.F) {
	for _, seed := range [][]byte{independentFrame(payload(Record{Epoch: 1, Generation: 1})), independentFrame(payload(Record{Epoch: 7, Generation: 3, LastCommitLSN: 19})), {}, make([]byte, FrameBytes)} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, frame []byte) {
		if len(frame) > 256 {
			t.Skip()
		}
		got, err := Decode(frame)
		if len(frame) != FrameBytes {
			if err != ErrWidth || got != (Record{}) {
				t.Fatalf("width result=(%+v,%v)", got, err)
			}
			return
		}
		if err != nil {
			if got != (Record{}) {
				t.Fatalf("failure leaked record %+v: %v", got, err)
			}
			return
		}
		encoded, encodeErr := Encode(got)
		if encodeErr != nil || !bytes.Equal(encoded, frame) {
			t.Fatalf("accepted frame did not canonical-round-trip: %+v %v", got, encodeErr)
		}
	})
}

func TestDecodeRejectsStagedGuard(t *testing.T) {
	p := payload(Record{Epoch: 1, Generation: 1})
	p[5] = 1
	got, err := Decode(independentFrame(p))
	if err != ErrGuard || got != (Record{}) {
		t.Fatalf("staged guard=(%+v,%v), want zero record and ErrGuard", got, err)
	}
}

func TestDecodeRejectsBaselineRankOne(t *testing.T) {
	p := payload(Record{Epoch: 1, Generation: 1, LastCommitLSN: 1})
	got, err := Decode(independentFrame(p))
	if err != ErrCommitLSN || got != (Record{}) {
		t.Fatalf("baseline rank one=(%+v,%v), want zero record and ErrCommitLSN", got, err)
	}
}
