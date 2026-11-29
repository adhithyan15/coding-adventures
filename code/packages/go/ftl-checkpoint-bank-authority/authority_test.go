package ftlcheckpointbankauthority

import (
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"math"
	"os"
	"testing"
)

type goldenFile struct {
	Vectors []struct {
		Name                  string `json:"name"`
		Bank                  uint8  `json:"bank"`
		GenerationHex         string `json:"generation_hex"`
		MixedSequenceHex      string `json:"mixed_sequence_hex"`
		CheckpointLengthHex   string `json:"checkpoint_length_hex"`
		CheckpointChecksumHex string `json:"checkpoint_checksum_hex"`
		FrameHex              string `json:"frame_hex"`
	} `json:"vectors"`
}

func TestPortableGoldenFrames(t *testing.T) {
	data, err := os.ReadFile("testdata/golden.json")
	if err != nil {
		t.Fatal(err)
	}
	var file goldenFile
	if err := json.Unmarshal(data, &file); err != nil {
		t.Fatal(err)
	}
	if len(file.Vectors) != 4 {
		t.Fatalf("golden vector count = %d", len(file.Vectors))
	}
	for _, vector := range file.Vectors {
		t.Run(vector.Name, func(t *testing.T) {
			generation := parseHexUint(t, vector.GenerationHex, 16)
			sequence := parseHexUint(t, vector.MixedSequenceHex, 16)
			length := parseHexUint(t, vector.CheckpointLengthHex, 8)
			checksum := parseHexUint(t, vector.CheckpointChecksumHex, 8)
			want := Record{Bank: vector.Bank, Generation: generation, MixedSequence: sequence, CheckpointLength: uint32(length), CheckpointChecksum: uint32(checksum)}
			frame, err := hex.DecodeString(vector.FrameHex)
			if err != nil {
				t.Fatal(err)
			}
			if len(frame) != FrameSize || !equalBytes(frame[:48], independentFramePrefix(want)) {
				t.Fatal("golden fields do not match independent byte placement")
			}
			if binary.LittleEndian.Uint32(frame[48:]) != independentCRC32C(frame[:48]) {
				t.Fatal("golden CRC does not match independent bitwise CRC32C")
			}
			got, err := Encode(want)
			if err != nil || !equalBytes(got, frame) {
				t.Fatalf("Encode = %x, %v; want %x", got, err, frame)
			}
			decoded, err := Decode(frame)
			if err != nil || decoded != want {
				t.Fatalf("Decode = %#v, %v; want %#v", decoded, err, want)
			}
			frame[0] ^= 0xff
			if decoded != want {
				t.Fatal("Decode retained caller frame storage")
			}
		})
	}
}

func TestEncodeRefusalPrecedenceAndZeroOutput(t *testing.T) {
	cases := []struct {
		name string
		in   Record
		want error
	}{
		{"bank before generation and width", Record{Bank: 2, Generation: 0, CheckpointLength: 0}, ErrBank},
		{"generation before width", Record{Bank: 0, Generation: 0, CheckpointLength: 15}, ErrGeneration},
		{"minimum width", Record{Bank: 0, Generation: 1, CheckpointLength: 15}, ErrCheckpointLength},
		{"maximum width", Record{Bank: 0, Generation: 1, CheckpointLength: 1221}, ErrCheckpointLength},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Encode(tc.in)
			if !errors.Is(err, tc.want) || got != nil {
				t.Fatalf("Encode = %x, %v; want nil, %v", got, err, tc.want)
			}
		})
	}
}

func TestDecodePrecedenceAndZeroResults(t *testing.T) {
	valid, err := Encode(Record{Bank: 0, Generation: 1, MixedSequence: 2, CheckpointLength: 16})
	if err != nil {
		t.Fatal(err)
	}
	cases := []struct {
		name   string
		mutate func([]byte) []byte
		want   error
	}{
		{"width before bytes", func(b []byte) []byte { return b[:51] }, ErrLength},
		{"magic before checksum", func(b []byte) []byte { b[0] ^= 1; return b }, ErrMagic},
		{"version before bank", func(b []byte) []byte { b[4] = 2; b[5] = 2; return b }, ErrVersion},
		{"bank before reserved", func(b []byte) []byte { b[5] = 2; b[6] = 1; return b }, ErrBank},
		{"reserved before crc", func(b []byte) []byte { b[6] = 1; return b }, ErrReserved},
		{"crc before generation", func(b []byte) []byte { binary.LittleEndian.PutUint64(b[8:16], 0); return b }, ErrChecksum},
		{"generation after recommit", func(b []byte) []byte { binary.LittleEndian.PutUint64(b[8:16], 0); recommit(b); return b }, ErrGeneration},
		{"length after recommit", func(b []byte) []byte { binary.LittleEndian.PutUint32(b[24:28], 15); recommit(b); return b }, ErrCheckpointLength},
		{"extra width", func(b []byte) []byte { return append(b, 0) }, ErrLength},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			input := append([]byte(nil), valid...)
			input = tc.mutate(input)
			got, err := Decode(input)
			if !errors.Is(err, tc.want) || got != (Record{}) {
				t.Fatalf("Decode = %#v, %v; want zero, %v", got, err, tc.want)
			}
		})
	}
}

func TestChecksumMismatchMarker(t *testing.T) {
	frame, _ := Encode(Record{Bank: 0, Generation: 1, CheckpointLength: 16})
	frame[20] ^= 1
	if _, err := Decode(frame); !errors.Is(err, ErrChecksum) {
		t.Fatalf("checksum_mismatch: got %v", err)
	}
}

func TestGenerationLowerBoundMarker(t *testing.T) {
	frame, _ := Encode(Record{Bank: 0, Generation: 1, CheckpointLength: 16})
	binary.LittleEndian.PutUint64(frame[8:16], 0)
	recommit(frame)
	if _, err := Decode(frame); !errors.Is(err, ErrGeneration) {
		t.Fatalf("generation_nonzero: got %v", err)
	}
}

func TestCheckpointLengthBoundsMarker(t *testing.T) {
	frame, _ := Encode(Record{Bank: 0, Generation: 1, CheckpointLength: 16})
	binary.LittleEndian.PutUint32(frame[24:28], 15)
	recommit(frame)
	if _, err := Decode(frame); !errors.Is(err, ErrCheckpointLength) {
		t.Fatalf("checkpoint_length_bounds: got %v", err)
	}
}

func TestEverySingleBitCorruptionRefuses(t *testing.T) {
	frame, err := Encode(Record{Bank: 1, Generation: 7, MixedSequence: math.MaxUint64, CheckpointLength: 1220, CheckpointChecksum: 0})
	if err != nil {
		t.Fatal(err)
	}
	for bit := 0; bit < len(frame)*8; bit++ {
		mutated := append([]byte(nil), frame...)
		mutated[bit/8] ^= byte(1 << (bit % 8))
		got, err := Decode(mutated)
		if err == nil || got != (Record{}) {
			t.Fatalf("bit %d admitted %#v, %v", bit, got, err)
		}
	}
}

func TestRecommittedSemanticEditsAreAdmitted(t *testing.T) {
	frame, err := Encode(Record{Bank: 0, Generation: 1, MixedSequence: 0, CheckpointLength: 16, CheckpointChecksum: 0})
	if err != nil {
		t.Fatal(err)
	}
	// Every edit below is semantically admissible once its outer checksum is
	// recomputed; the codec does not infer later publication policy.
	for _, edit := range []func([]byte){
		func(b []byte) { b[5] = 1 },
		func(b []byte) { binary.LittleEndian.PutUint64(b[8:16], math.MaxUint64) },
		func(b []byte) { binary.LittleEndian.PutUint64(b[16:24], math.MaxUint64) },
		func(b []byte) { binary.LittleEndian.PutUint32(b[28:32], math.MaxUint32) },
		func(b []byte) {
			b[5] = 1
			binary.LittleEndian.PutUint64(b[8:16], math.MaxUint64)
			binary.LittleEndian.PutUint64(b[16:24], math.MaxUint64)
			binary.LittleEndian.PutUint32(b[24:28], 1220)
			binary.LittleEndian.PutUint32(b[28:32], math.MaxUint32)
		},
	} {
		copyFrame := append([]byte(nil), frame...)
		edit(copyFrame)
		recommit(copyFrame)
		if _, err := Decode(copyFrame); err != nil {
			t.Fatalf("recommitted semantic edit refused: %v", err)
		}
	}
}

func TestEqualWidthFTLCFramesBindTrailingChecksumNotResidue(t *testing.T) {
	first := validEmptyFTLC(2)
	second := validEmptyFTLC(3)
	if len(first) != len(second) || len(first) != 16 || equalBytes(first, second) {
		t.Fatal("FTLC witness frames must differ at equal width")
	}
	firstChecksum := binary.LittleEndian.Uint32(first[12:16])
	secondChecksum := binary.LittleEndian.Uint32(second[12:16])
	if firstChecksum == secondChecksum {
		t.Fatal("independent FTLC payloads unexpectedly share trailing checksum")
	}
	if independentCRC32C(first) != independentCRC32C(second) {
		t.Fatal("full-frame CRC32C residue should be equal across valid frames")
	}
	for bank, frame := range [][]byte{first, second} {
		record := Record{Bank: uint8(bank), Generation: 1, CheckpointLength: uint32(len(frame)), CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-4:])}
		encoded, err := Encode(record)
		if err != nil {
			t.Fatal(err)
		}
		decoded, err := Decode(encoded)
		if err != nil || decoded.CheckpointChecksum != record.CheckpointChecksum {
			t.Fatalf("authority lost FTLC trailer: %#v %v", decoded, err)
		}
		if decoded.CheckpointChecksum == independentCRC32C(frame) {
			t.Fatal("authority stored full-frame residue instead of trailer checksum")
		}
	}
}

func FuzzDecode(f *testing.F) {
	seed, _ := Encode(Record{Bank: 1, Generation: math.MaxUint64, MixedSequence: math.MaxUint64, CheckpointLength: 1220, CheckpointChecksum: math.MaxUint32})
	f.Add(seed)
	f.Add([]byte("FTCA"))
	f.Fuzz(func(t *testing.T, data []byte) {
		got, err := Decode(data)
		if err != nil {
			if got != (Record{}) {
				t.Fatal("refusal returned nonzero record")
			}
			return
		}
		encoded, encodeErr := Encode(got)
		if encodeErr != nil || !equalBytes(encoded, data) {
			t.Fatalf("valid decode does not canonically round-trip: %v", encodeErr)
		}
	})
}

func parseHexUint(t *testing.T, text string, width int) uint64 {
	t.Helper()
	if len(text) != width {
		t.Fatalf("hex width %d, want %d", len(text), width)
	}
	var value uint64
	for _, c := range text {
		value <<= 4
		switch {
		case c >= '0' && c <= '9':
			value |= uint64(c - '0')
		case c >= 'a' && c <= 'f':
			value |= uint64(c-'a') + 10
		default:
			t.Fatalf("invalid lowercase hex digit %q", c)
		}
	}
	return value
}

func independentFramePrefix(record Record) []byte {
	frame := make([]byte, 48)
	frame[0], frame[1], frame[2], frame[3] = 'F', 'T', 'C', 'A'
	frame[4], frame[5] = 1, record.Bank
	for i := 0; i < 8; i++ {
		frame[8+i] = byte(record.Generation >> (8 * i))
		frame[16+i] = byte(record.MixedSequence >> (8 * i))
	}
	for i := 0; i < 4; i++ {
		frame[24+i] = byte(record.CheckpointLength >> (8 * i))
		frame[28+i] = byte(record.CheckpointChecksum >> (8 * i))
	}
	return frame
}

// independentCRC32C is bitwise reflected Castagnoli arithmetic, independent
// of hash/crc32's table implementation used by the codec.
func independentCRC32C(data []byte) uint32 {
	crc := uint32(math.MaxUint32)
	for _, value := range data {
		crc ^= uint32(value)
		for bit := 0; bit < 8; bit++ {
			if crc&1 != 0 {
				crc = crc>>1 ^ 0x82f63b78
			} else {
				crc >>= 1
			}
		}
	}
	return ^crc
}

func validEmptyFTLC(physical byte) []byte {
	frame := make([]byte, 16)
	copy(frame[:4], "FTLC")
	frame[4], frame[6], frame[7] = 1, 1, physical
	binary.LittleEndian.PutUint32(frame[12:], independentCRC32C(frame[:12]))
	return frame
}

func recommit(frame []byte) {
	binary.LittleEndian.PutUint32(frame[48:], independentCRC32C(frame[:48]))
}

func equalBytes(left, right []byte) bool {
	if len(left) != len(right) {
		return false
	}
	for i := range left {
		if left[i] != right[i] {
			return false
		}
	}
	return true
}
