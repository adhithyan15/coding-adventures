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

type successorGoldenFile struct {
	Vectors []struct {
		Name                     string `json:"name"`
		Bank                     uint8  `json:"bank"`
		GenerationHex            string `json:"generation_hex"`
		MixedSequenceHex         string `json:"mixed_sequence_hex"`
		CheckpointLengthHex      string `json:"checkpoint_length_hex"`
		CheckpointChecksumHex    string `json:"checkpoint_checksum_hex"`
		PredecessorGenerationHex string `json:"predecessor_generation_hex"`
		PredecessorLeadErasesHex string `json:"predecessor_lead_erases_hex"`
		FrameHex                 string `json:"frame_hex"`
	} `json:"vectors"`
}

func TestSuccessorPortableGoldenFrames(t *testing.T) {
	data, err := os.ReadFile("testdata/successor_golden.json")
	if err != nil {
		t.Fatal(err)
	}
	var file successorGoldenFile
	if err := json.Unmarshal(data, &file); err != nil {
		t.Fatal(err)
	}
	if len(file.Vectors) != 4 {
		t.Fatalf("successor golden vector count = %d", len(file.Vectors))
	}
	for _, vector := range file.Vectors {
		t.Run(vector.Name, func(t *testing.T) {
			want := Successor{
				Authority: Record{
					Bank: vector.Bank, Generation: parseHexUint(t, vector.GenerationHex, 16),
					MixedSequence:      parseHexUint(t, vector.MixedSequenceHex, 16),
					CheckpointLength:   uint32(parseHexUint(t, vector.CheckpointLengthHex, 8)),
					CheckpointChecksum: uint32(parseHexUint(t, vector.CheckpointChecksumHex, 8)),
				},
				PredecessorGeneration: parseHexUint(t, vector.PredecessorGenerationHex, 16),
				PredecessorLeadErases: parseHexUint(t, vector.PredecessorLeadErasesHex, 16),
			}
			golden, err := hex.DecodeString(vector.FrameHex)
			if err != nil {
				t.Fatal(err)
			}
			if len(golden) != FrameSize || !equalBytes(golden[:48], independentSuccessorPrefix(want)) {
				t.Fatal("successor golden fields do not match independent byte placement")
			}
			if binary.LittleEndian.Uint32(golden[48:]) != independentCRC32C(golden[:48]) {
				t.Fatal("successor golden CRC does not match independent bitwise CRC32C")
			}
			encoded, err := EncodeSuccessor(want)
			if err != nil || !equalBytes(encoded, golden) {
				t.Fatalf("EncodeSuccessor = %x, %v; want %x", encoded, err, golden)
			}
			decoded, err := DecodeSuccessor(golden)
			if err != nil || decoded != want {
				t.Fatalf("DecodeSuccessor = %#v, %v; want %#v", decoded, err, want)
			}
			golden[0] ^= 0xff
			if decoded != want {
				t.Fatal("DecodeSuccessor retained caller frame storage")
			}
		})
	}
}

func TestSuccessorEncodeRefusalPrecedenceAndNilOutput(t *testing.T) {
	cases := []struct {
		name  string
		value Successor
		want  error
	}{
		{"base bank before predecessor", Successor{Authority: Record{Bank: 2, Generation: 0}, PredecessorGeneration: 0}, ErrBank},
		{"base generation before predecessor", Successor{Authority: Record{Bank: 0, Generation: 0}, PredecessorGeneration: 0}, ErrGeneration},
		{"base width before predecessor", Successor{Authority: Record{Bank: 0, Generation: 2, CheckpointLength: 15}, PredecessorGeneration: 0}, ErrCheckpointLength},
		{"predecessor nonzero before adjacency", Successor{Authority: Record{Bank: 0, Generation: 2, CheckpointLength: 16}, PredecessorGeneration: 0, PredecessorLeadErases: math.MaxUint64}, ErrPredecessorGeneration},
		{"adjacency before wear", Successor{Authority: Record{Bank: 0, Generation: 2, CheckpointLength: 16}, PredecessorGeneration: 2, PredecessorLeadErases: math.MaxUint64}, ErrGenerationAdjacency},
		{"wear ceiling", Successor{Authority: Record{Bank: 0, Generation: 2, CheckpointLength: 16}, PredecessorGeneration: 1, PredecessorLeadErases: maxSafeEraseCount + 1}, ErrPredecessorEraseCount},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			got, err := EncodeSuccessor(test.value)
			if !errors.Is(err, test.want) || got != nil {
				t.Fatalf("EncodeSuccessor = %x, %v; want nil, %v", got, err, test.want)
			}
		})
	}
}

func TestSuccessorDecodePrecedenceAndZeroResults(t *testing.T) {
	valid, err := EncodeSuccessor(Successor{Authority: Record{Bank: 0, Generation: 2, CheckpointLength: 16}, PredecessorGeneration: 1})
	if err != nil {
		t.Fatal(err)
	}
	cases := []struct {
		name   string
		mutate func([]byte) []byte
		want   error
	}{
		{"width before bytes", func(b []byte) []byte { return b[:51] }, ErrLength},
		{"magic before version", func(b []byte) []byte { b[0] ^= 1; return b }, ErrMagic},
		{"version before bank", func(b []byte) []byte { b[4], b[5] = 3, 2; return b }, ErrVersion},
		{"bank before reserved", func(b []byte) []byte { b[5], b[6] = 2, 1; return b }, ErrBank},
		{"reserved before checksum", func(b []byte) []byte { b[6] = 1; return b }, ErrReserved},
		{"checksum before current generation", func(b []byte) []byte { binary.LittleEndian.PutUint64(b[8:16], 0); return b }, ErrChecksum},
		{"current generation before checkpoint width", func(b []byte) []byte {
			binary.LittleEndian.PutUint64(b[8:16], 0)
			binary.LittleEndian.PutUint32(b[24:28], 15)
			recommit(b)
			return b
		}, ErrGeneration},
		{"checkpoint width before predecessor", func(b []byte) []byte {
			binary.LittleEndian.PutUint32(b[24:28], 15)
			binary.LittleEndian.PutUint64(b[32:40], 0)
			recommit(b)
			return b
		}, ErrCheckpointLength},
		{"predecessor generation nonzero", func(b []byte) []byte { binary.LittleEndian.PutUint64(b[32:40], 0); recommit(b); return b }, ErrPredecessorGeneration},
		{"adjacency before erase count", func(b []byte) []byte {
			binary.LittleEndian.PutUint64(b[32:40], 2)
			binary.LittleEndian.PutUint64(b[40:48], math.MaxUint64)
			recommit(b)
			return b
		}, ErrGenerationAdjacency},
		{"portable predecessor erase ceiling", func(b []byte) []byte {
			binary.LittleEndian.PutUint64(b[40:48], maxSafeEraseCount+1)
			recommit(b)
			return b
		}, ErrPredecessorEraseCount},
		{"v1 frame refused by successor decoder", func(b []byte) []byte { b[4] = 1; recommit(b); return b }, ErrVersion},
		{"wrong width refused", func(b []byte) []byte { return append(b, 0) }, ErrLength},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			input := append([]byte(nil), valid...)
			got, err := DecodeSuccessor(test.mutate(input))
			if !errors.Is(err, test.want) || got != (Successor{}) {
				t.Fatalf("DecodeSuccessor = %#v, %v; want zero, %v", got, err, test.want)
			}
		})
	}
}

func TestSuccessorEverySingleBitCorruptionRefuses(t *testing.T) {
	for _, value := range []Successor{
		{Authority: Record{Bank: 0, Generation: 2, CheckpointLength: 16}, PredecessorGeneration: 1},
		{Authority: Record{Bank: 1, Generation: math.MaxUint64, MixedSequence: math.MaxUint64, CheckpointLength: 1220, CheckpointChecksum: math.MaxUint32}, PredecessorGeneration: math.MaxUint64 - 1, PredecessorLeadErases: maxSafeEraseCount},
	} {
		frame, err := EncodeSuccessor(value)
		if err != nil {
			t.Fatal(err)
		}
		for bit := 0; bit < len(frame)*8; bit++ {
			mutated := append([]byte(nil), frame...)
			mutated[bit/8] ^= byte(1 << (bit % 8))
			got, err := DecodeSuccessor(mutated)
			if err == nil || got != (Successor{}) {
				t.Fatalf("corruption bit %d admitted %#v, %v", bit, got, err)
			}
		}
	}
}

func TestSuccessorPredecessorChecksumBindingMarker(t *testing.T) {
	frame, err := EncodeSuccessor(Successor{
		Authority:             Record{Bank: 0, Generation: 2, CheckpointLength: 16},
		PredecessorGeneration: 1, PredecessorLeadErases: 1,
	})
	if err != nil {
		t.Fatal(err)
	}
	frame[40] ^= 1 // The edited count remains valid but must stay CRC protected.
	got, err := DecodeSuccessor(frame)
	if !errors.Is(err, ErrChecksum) || got != (Successor{}) {
		t.Fatalf("predecessor bytes must be covered by checksum: got %#v, %v", got, err)
	}
}

func FuzzDecodeSuccessor(f *testing.F) {
	seed, _ := EncodeSuccessor(Successor{
		Authority:             Record{Bank: 1, Generation: math.MaxUint64, MixedSequence: math.MaxUint64, CheckpointLength: 1220, CheckpointChecksum: math.MaxUint32},
		PredecessorGeneration: math.MaxUint64 - 1, PredecessorLeadErases: maxSafeEraseCount,
	})
	f.Add(seed)
	f.Add([]byte("FTCA"))
	f.Fuzz(func(t *testing.T, data []byte) {
		got, err := DecodeSuccessor(data)
		if err != nil {
			if got != (Successor{}) {
				t.Fatal("refusal returned nonzero successor")
			}
			return
		}
		encoded, encodeErr := EncodeSuccessor(got)
		if encodeErr != nil || !equalBytes(encoded, data) {
			t.Fatalf("valid successor does not canonically round-trip: %v", encodeErr)
		}
	})
}

func independentSuccessorPrefix(value Successor) []byte {
	frame := independentFramePrefix(value.Authority)
	frame[4] = successorVersion
	for i := 0; i < 8; i++ {
		frame[32+i] = byte(value.PredecessorGeneration >> (8 * i))
		frame[40+i] = byte(value.PredecessorLeadErases >> (8 * i))
	}
	return frame
}
