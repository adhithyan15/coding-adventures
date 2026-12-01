package ftlmappingrecord_test

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"hash/crc32"
	"math"
	"math/rand"
	"testing"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
)

const publishHex = "46544c4d0101000001000000000000000000000000000000000000000000000000000000000000000000000000000000ea9f4434"
const loseHex = "46544c4d0102000008090a0b0c0d0e0f08070605040302015857565554535251191a1b1c1d1e1f000706050403020100152e0bf7"

func TestPortableExampleFramesAndCRC32C(t *testing.T) {
	if got := bitwiseCRC32C([]byte("123456789")); got != 0xe3069283 {
		t.Fatalf("independent CRC-32C check=%08x; want e3069283", got)
	}
	cases := []struct {
		name   string
		record ftlmappingrecord.Record
		frame  string
	}{
		{"Publish zero record", ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1}, publishHex},
		{"Lose portable values", ftlmappingrecord.Record{
			Kind: ftlmappingrecord.Lose, Sequence: 0x0f0e0d0c0b0a0908,
			Logical: 0x0102030405060708, Physical: 0x5152535455565758,
			CompletedErases: 0x001f1e1d1c1b1a19, PriorPublication: 0x0001020304050607,
		}, loseHex},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			want, err := hex.DecodeString(test.frame)
			if err != nil || len(want) != ftlmappingrecord.FrameSize {
				t.Fatalf("bad test frame: %v", err)
			}
			got, err := ftlmappingrecord.Encode(test.record)
			if err != nil || !bytes.Equal(got[:], want) {
				t.Fatalf("portable kind %d frame=%x error=%v; want %x", test.record.Kind, got, err, want)
			}
			decoded, err := ftlmappingrecord.Decode(want)
			if err != nil || decoded != test.record {
				t.Fatalf("portable kind %d decode=%+v error=%v; want %+v", test.record.Kind, decoded, err, test.record)
			}
		})
	}
}

func TestAllFrameBitsAndTruncationOffsets(t *testing.T) {
	frame, err := ftlmappingrecord.Encode(ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1})
	if err != nil {
		t.Fatal(err)
	}
	for bit := 0; bit < ftlmappingrecord.FrameSize*8; bit++ {
		corrupt := append([]byte(nil), frame[:]...)
		corrupt[bit/8] ^= 1 << uint(bit%8)
		want := ftlmappingrecord.ErrChecksum
		switch {
		case bit/8 < 4:
			want = ftlmappingrecord.ErrMagic
		case bit/8 == 4:
			want = ftlmappingrecord.ErrVersion
		case bit/8 == 5:
			want = ftlmappingrecord.ErrKind
		case bit/8 == 6 || bit/8 == 7:
			want = ftlmappingrecord.ErrReserved
		}
		got, gotErr := ftlmappingrecord.Decode(corrupt)
		if !errors.Is(gotErr, want) || got != (ftlmappingrecord.Record{}) {
			t.Fatalf("bit flip %d: record=%+v error=%v; want zero/%v", bit, got, gotErr, want)
		}
	}
	for length := 0; length < ftlmappingrecord.FrameSize; length++ {
		got, gotErr := ftlmappingrecord.Decode(frame[:length])
		if !errors.Is(gotErr, ftlmappingrecord.ErrLength) || got != (ftlmappingrecord.Record{}) {
			t.Fatalf("truncation at %d: record=%+v error=%v", length, got, gotErr)
		}
	}
	trailing := append(append([]byte(nil), frame[:]...), 0)
	if got, gotErr := ftlmappingrecord.Decode(trailing); !errors.Is(gotErr, ftlmappingrecord.ErrLength) || got != (ftlmappingrecord.Record{}) {
		t.Fatalf("trailing byte: record=%+v error=%v", got, gotErr)
	}
}

func TestEncodeValidationOrderAndZeroFrame(t *testing.T) {
	cases := []struct {
		name   string
		record ftlmappingrecord.Record
		want   error
	}{
		{"kind first", ftlmappingrecord.Record{Sequence: 0, Logical: -1, Physical: -1, CompletedErases: ftlmappingrecord.MaxCompletedErases + 1}, ftlmappingrecord.ErrKind},
		{"sequence", ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Logical: -1}, ftlmappingrecord.ErrSequence},
		{"logical", ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: -1, Physical: -1}, ftlmappingrecord.ErrLogical},
		{"physical", ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Physical: -1, CompletedErases: ftlmappingrecord.MaxCompletedErases + 1}, ftlmappingrecord.ErrPhysical},
		{"erase count", ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, CompletedErases: ftlmappingrecord.MaxCompletedErases + 1, PriorPublication: 1}, ftlmappingrecord.ErrEraseCount},
		{"prior publication", ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, PriorPublication: 1}, ftlmappingrecord.ErrPriorPublication},
		{"Lose requires prior", ftlmappingrecord.Record{Kind: ftlmappingrecord.Lose, Sequence: 1}, ftlmappingrecord.ErrPriorPublication},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			frame, err := ftlmappingrecord.Encode(test.record)
			if !errors.Is(err, test.want) || frame != ([ftlmappingrecord.FrameSize]byte{}) {
				t.Fatalf("Encode(%+v)=%x/%v; want zero/%v", test.record, frame, err, test.want)
			}
		})
	}
}

func TestPortableFieldBoundaries(t *testing.T) {
	for _, record := range []ftlmappingrecord.Record{
		{Kind: ftlmappingrecord.Publish, Sequence: math.MaxUint64, Logical: math.MaxInt64, Physical: math.MaxInt64, CompletedErases: ftlmappingrecord.MaxCompletedErases, PriorPublication: math.MaxUint64 - 1},
		{Kind: ftlmappingrecord.Lose, Sequence: math.MaxUint64, Logical: math.MaxInt64, Physical: math.MaxInt64, CompletedErases: ftlmappingrecord.MaxCompletedErases, PriorPublication: math.MaxUint64 - 1},
	} {
		frame, err := ftlmappingrecord.Encode(record)
		if err != nil {
			t.Fatalf("maximum valid record rejected: %+v: %v", record, err)
		}
		got, err := ftlmappingrecord.Decode(frame[:])
		if err != nil || got != record {
			t.Fatalf("maximum record roundtrip=%+v/%v; want %+v", got, err, record)
		}
	}
	if _, err := ftlmappingrecord.Encode(ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, CompletedErases: ftlmappingrecord.MaxCompletedErases + 1}); !errors.Is(err, ftlmappingrecord.ErrEraseCount) {
		t.Fatalf("max+1 erase count accepted: %v", err)
	}
}

func TestEqualPriorPublicationIsRejected(t *testing.T) {
	if _, err := ftlmappingrecord.Encode(ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 7, PriorPublication: 7}); !errors.Is(err, ftlmappingrecord.ErrPriorPublication) {
		t.Fatalf("equal prior sequence accepted: %v", err)
	}
}

func TestDecodeFramingOrderAndChecksumBeforeFields(t *testing.T) {
	frame, err := ftlmappingrecord.Encode(ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1})
	if err != nil {
		t.Fatal(err)
	}
	tests := []struct {
		name   string
		mutate func([]byte)
		want   error
	}{
		{"magic before version", func(b []byte) { b[0], b[4] = 'X', 2 }, ftlmappingrecord.ErrMagic},
		{"version before reserved", func(b []byte) { b[4], b[6] = 2, 1 }, ftlmappingrecord.ErrVersion},
		{"reserved before kind", func(b []byte) { b[6], b[5] = 1, 0 }, ftlmappingrecord.ErrReserved},
		{"kind before checksum", func(b []byte) { b[5] = 3 }, ftlmappingrecord.ErrKind},
		{"checksum before fields", func(b []byte) { binary.LittleEndian.PutUint64(b[8:16], 0) }, ftlmappingrecord.ErrChecksum},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			bad := append([]byte(nil), frame[:]...)
			test.mutate(bad)
			got, gotErr := ftlmappingrecord.Decode(bad)
			if !errors.Is(gotErr, test.want) || got != (ftlmappingrecord.Record{}) {
				t.Fatalf("Decode record=%+v error=%v; want zero/%v", got, gotErr, test.want)
			}
		})
	}
}

func TestDecodeRechecksFieldsAfterValidChecksum(t *testing.T) {
	base, err := ftlmappingrecord.Encode(ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 2, PriorPublication: 1})
	if err != nil {
		t.Fatal(err)
	}
	cases := []struct {
		name   string
		mutate func([]byte)
		want   error
	}{
		{"zero sequence", func(b []byte) { binary.LittleEndian.PutUint64(b[8:16], 0) }, ftlmappingrecord.ErrSequence},
		{"negative logical", func(b []byte) { binary.LittleEndian.PutUint64(b[16:24], math.MaxUint64) }, ftlmappingrecord.ErrLogical},
		{"negative physical", func(b []byte) { binary.LittleEndian.PutUint64(b[24:32], math.MaxUint64) }, ftlmappingrecord.ErrPhysical},
		{"erase above portable bound", func(b []byte) { binary.LittleEndian.PutUint64(b[32:40], ftlmappingrecord.MaxCompletedErases+1) }, ftlmappingrecord.ErrEraseCount},
		{"prior equals sequence", func(b []byte) { binary.LittleEndian.PutUint64(b[40:48], 2) }, ftlmappingrecord.ErrPriorPublication},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			bad := append([]byte(nil), base[:]...)
			test.mutate(bad)
			putChecksum(bad)
			got, gotErr := ftlmappingrecord.Decode(bad)
			if !errors.Is(gotErr, test.want) || got != (ftlmappingrecord.Record{}) {
				t.Fatalf("shape-valid field corruption record=%+v error=%v; want zero/%v", got, gotErr, test.want)
			}
		})
	}
	// PriorPublication is validated after all preceding fields.
	bad := append([]byte(nil), base[:]...)
	binary.LittleEndian.PutUint64(bad[8:16], 0)
	binary.LittleEndian.PutUint64(bad[16:24], math.MaxUint64)
	binary.LittleEndian.PutUint64(bad[24:32], math.MaxUint64)
	binary.LittleEndian.PutUint64(bad[32:40], ftlmappingrecord.MaxCompletedErases+1)
	putChecksum(bad)
	got, gotErr := ftlmappingrecord.Decode(bad)
	if !errors.Is(gotErr, ftlmappingrecord.ErrSequence) || got != (ftlmappingrecord.Record{}) {
		t.Fatalf("field precedence record=%+v error=%v; want zero/sequence", got, gotErr)
	}
}

func TestSeededRecordRoundTrips(t *testing.T) {
	const seed int64 = 0xDB05E1
	random := rand.New(rand.NewSource(seed))
	for index := 0; index < 12_000; index++ {
		sequence := random.Uint64()
		if sequence < 2 {
			sequence = 2
		}
		kind := ftlmappingrecord.Publish
		prior := random.Uint64() % sequence
		if index%2 == 1 {
			kind = ftlmappingrecord.Lose
			prior = 1 + random.Uint64()%(sequence-1)
		}
		record := ftlmappingrecord.Record{
			Kind: kind, Sequence: sequence, Logical: random.Int63(), Physical: random.Int63(),
			CompletedErases:  random.Uint64() % (ftlmappingrecord.MaxCompletedErases + 1),
			PriorPublication: prior,
		}
		frame, err := ftlmappingrecord.Encode(record)
		if err != nil {
			t.Fatalf("seed 0x%x record %d encode: %v", seed, index, err)
		}
		got, err := ftlmappingrecord.Decode(frame[:])
		if err != nil || got != record {
			t.Fatalf("seed 0x%x record %d roundtrip=%+v/%v want %+v", seed, index, got, err, record)
		}
	}
}

func TestDecodeOwnsOnlyScalarValues(t *testing.T) {
	frame, err := ftlmappingrecord.Encode(ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1})
	if err != nil {
		t.Fatal(err)
	}
	got, err := ftlmappingrecord.Decode(frame[:])
	if err != nil {
		t.Fatal(err)
	}
	frame[8] = 99
	if got.Sequence != 1 {
		t.Fatalf("decoded scalar value changed with source bytes: %+v", got)
	}
}

func FuzzRawFrame(f *testing.F) {
	for _, source := range []string{publishHex, loseHex, "", "00", "46544c4d"} {
		seed, _ := hex.DecodeString(source)
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 256 {
			t.Skip()
		}
		got, err := ftlmappingrecord.Decode(raw)
		if err != nil {
			if got != (ftlmappingrecord.Record{}) {
				t.Fatalf("refusal returned nonzero record: %+v / %v", got, err)
			}
			return
		}
		reencoded, err := ftlmappingrecord.Encode(got)
		if err != nil || !bytes.Equal(raw, reencoded[:]) {
			t.Fatalf("accepted frame does not round trip: record=%+v reencode=%x error=%v", got, reencoded, err)
		}
	})
}

func FuzzRecordFields(f *testing.F) {
	f.Add(uint8(1), uint64(1), int64(0), int64(0), uint64(0), uint64(0))
	f.Add(uint8(2), uint64(2), int64(1), int64(1), uint64(1), uint64(1))
	f.Fuzz(func(t *testing.T, kind uint8, sequence uint64, logical, physical int64, erases, prior uint64) {
		record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Kind(kind), Sequence: sequence, Logical: logical, Physical: physical, CompletedErases: erases, PriorPublication: prior}
		wantErr := independentFieldError(record)
		frame, err := ftlmappingrecord.Encode(record)
		if wantErr != nil {
			if !errors.Is(err, wantErr) {
				t.Fatalf("Encode(%+v) error=%v; independent field oracle wants %v", record, err, wantErr)
			}
			if frame != ([ftlmappingrecord.FrameSize]byte{}) {
				t.Fatalf("refusal returned nonzero frame: %x / %v", frame, err)
			}
			return
		}
		if err != nil {
			t.Fatalf("independent field oracle accepted %+v, Encode refused: %v", record, err)
		}
		wantFrame := independentFrame(record)
		if frame != wantFrame {
			t.Fatalf("Encode(%+v) frame=%x; independent layout wants %x", record, frame, wantFrame)
		}
		got, err := ftlmappingrecord.Decode(frame[:])
		if err != nil || got != record {
			t.Fatalf("valid fields failed roundtrip: %+v -> %+v / %v", record, got, err)
		}
	})
}

func independentFieldError(record ftlmappingrecord.Record) error {
	if record.Kind != ftlmappingrecord.Publish && record.Kind != ftlmappingrecord.Lose {
		return ftlmappingrecord.ErrKind
	}
	if record.Sequence == 0 {
		return ftlmappingrecord.ErrSequence
	}
	if record.Logical < 0 {
		return ftlmappingrecord.ErrLogical
	}
	if record.Physical < 0 {
		return ftlmappingrecord.ErrPhysical
	}
	if record.CompletedErases > ftlmappingrecord.MaxCompletedErases {
		return ftlmappingrecord.ErrEraseCount
	}
	if record.PriorPublication >= record.Sequence || (record.Kind == ftlmappingrecord.Lose && record.PriorPublication == 0) {
		return ftlmappingrecord.ErrPriorPublication
	}
	return nil
}

func independentFrame(record ftlmappingrecord.Record) [ftlmappingrecord.FrameSize]byte {
	var expected [ftlmappingrecord.FrameSize]byte
	copy(expected[:4], []byte{'F', 'T', 'L', 'M'})
	expected[4], expected[5] = 1, byte(record.Kind)
	binary.LittleEndian.PutUint64(expected[8:16], record.Sequence)
	binary.LittleEndian.PutUint64(expected[16:24], uint64(record.Logical))
	binary.LittleEndian.PutUint64(expected[24:32], uint64(record.Physical))
	binary.LittleEndian.PutUint64(expected[32:40], record.CompletedErases)
	binary.LittleEndian.PutUint64(expected[40:48], record.PriorPublication)
	binary.LittleEndian.PutUint32(expected[48:52], bitwiseCRC32C(expected[:48]))
	return expected
}

func putChecksum(frame []byte) {
	binary.LittleEndian.PutUint32(frame[48:52], crc32.Checksum(frame[:48], crc32.MakeTable(crc32.Castagnoli)))
}

func bitwiseCRC32C(data []byte) uint32 {
	crc := ^uint32(0)
	for _, value := range data {
		crc ^= uint32(value)
		for bit := 0; bit < 8; bit++ {
			if crc&1 != 0 {
				crc = (crc >> 1) ^ 0x82f63b78
			} else {
				crc >>= 1
			}
		}
	}
	return ^crc
}
