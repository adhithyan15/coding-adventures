package storagesstblockhandle

import (
	"bytes"
	_ "embed"
	"encoding/hex"
	"encoding/json"
	"errors"
	"math"
	"math/rand"
	"strconv"
	"testing"
)

//go:embed testdata/block_handle_vectors.json
var portableVectors []byte

type vector struct {
	Offset string `json:"offset"`
	Size   string `json:"size"`
	Wire   string `json:"wire"`
}

func TestPortableGoldenVectorsAndTrailingStream(t *testing.T) {
	var vectors []vector
	if err := json.Unmarshal(portableVectors, &vectors); err != nil {
		t.Fatal(err)
	}
	for _, item := range vectors {
		offset, err := strconv.ParseUint(item.Offset, 10, 64)
		if err != nil {
			t.Fatal(err)
		}
		size, err := strconv.ParseUint(item.Size, 10, 64)
		if err != nil {
			t.Fatal(err)
		}
		wire, err := hex.DecodeString(item.Wire)
		if err != nil {
			t.Fatal(err)
		}
		handle := Handle{Offset: offset, Size: size}
		encoded, err := Encode(handle)
		if err != nil || !bytes.Equal(encoded, wire) {
			t.Fatalf("Encode(%s,%s) = %x, %v, want %x", item.Offset, item.Size, encoded, err, wire)
		}
		stream := append(bytes.Clone(wire), 0xaa, 0xbb)
		decoded, consumed, err := Decode(stream)
		if err != nil || decoded != handle || consumed != len(wire) {
			t.Fatalf("Decode(%x) = %+v, %d, %v", stream, decoded, consumed, err)
		}
		if !bytes.Equal(stream[consumed:], []byte{0xaa, 0xbb}) {
			t.Fatal("Decode changed trailing stream bytes")
		}
	}
}

func TestIndependentBase128ArithmeticAcrossWidths(t *testing.T) {
	values := []uint64{0, 1, 127, 128, 16_383, 16_384, 2_097_151, 2_097_152, 1<<28 - 1, 1 << 28, 1<<35 - 1, 1 << 35, 1<<56 - 1, 1 << 56, math.MaxUint64 - 1}
	for index, value := range values {
		handle := Handle{Offset: value, Size: values[len(values)-1-index]}
		encoded, err := Encode(handle)
		if err != nil {
			t.Fatalf("Encode(%d,%d): %v", handle.Offset, handle.Size, err)
		}
		want := append(referenceUvarint(handle.Offset), referenceUvarint(handle.Size)...)
		if !bytes.Equal(encoded, want) {
			t.Fatalf("wire for %+v = %x, independent arithmetic %x", handle, encoded, want)
		}
		decoded, consumed, err := Decode(encoded)
		if err != nil || decoded != handle || consumed != len(encoded) {
			t.Fatalf("Decode(%x) = %+v, %d, %v", encoded, decoded, consumed, err)
		}
	}
}

func TestEveryTruncationAndMalformedVarintClass(t *testing.T) {
	valid, err := Encode(Handle{Offset: math.MaxUint64 - 1, Size: 128})
	if err != nil {
		t.Fatal(err)
	}
	for length := 0; length < len(valid); length++ {
		handle, consumed, err := Decode(valid[:length])
		if !errors.Is(err, ErrTruncated) || handle != (Handle{}) || consumed != 0 {
			t.Errorf("truncation at %d = %+v,%d,%v", length, handle, consumed, err)
		}
	}
	malformed := []struct {
		name  string
		input []byte
		want  error
	}{
		{"overlong offset", []byte{0x80, 0x00, 0x00}, ErrNoncanonical},
		{"overlong size", []byte{0x00, 0x80, 0x00}, ErrNoncanonical},
		{"ten-byte zero terminator", append(bytes.Repeat([]byte{0x80}, 9), 0x00), ErrNoncanonical},
		{"overflow tenth payload", append(bytes.Repeat([]byte{0xff}, 9), 0x02), ErrOverflow},
		{"ten continuation octets", bytes.Repeat([]byte{0x80}, 10), ErrOverflow},
		{"truncated tenth field", bytes.Repeat([]byte{0x80}, 9), ErrTruncated},
	}
	for _, test := range malformed {
		t.Run(test.name, func(t *testing.T) {
			handle, consumed, err := Decode(test.input)
			if !errors.Is(err, test.want) || handle != (Handle{}) || consumed != 0 {
				t.Fatalf("Decode(%x) = %+v,%d,%v, want zero and %v", test.input, handle, consumed, err, test.want)
			}
		})
	}
}

func TestUnsetSentinelRefusedOnEncodeAndDecode(t *testing.T) {
	for _, test := range []struct {
		name   string
		handle Handle
	}{
		{"offset", Handle{Offset: Unset, Size: 0}},
		{"size", Handle{Offset: 0, Size: Unset}},
	} {
		t.Run(test.name, func(t *testing.T) {
			if encoded, err := Encode(test.handle); !errors.Is(err, ErrUnsetField) || encoded != nil {
				t.Fatalf("Encode(%+v) = %x, %v", test.handle, encoded, err)
			}
		})
	}
	offsetSentinel := append(referenceUvarint(Unset), 0)
	sizeSentinel := append(referenceUvarint(0), referenceUvarint(Unset)...)
	for name, input := range map[string][]byte{"offset": offsetSentinel, "size": sizeSentinel} {
		t.Run("decode-"+name, func(t *testing.T) {
			handle, consumed, err := Decode(input)
			if !errors.Is(err, ErrUnsetField) || handle != (Handle{}) || consumed != 0 {
				t.Fatalf("Decode(%x) = %+v,%d,%v", input, handle, consumed, err)
			}
		})
	}
}

func TestEncodeOwnsOutputAndZeroFieldsAreValid(t *testing.T) {
	encoded, err := Encode(Handle{})
	if err != nil || !bytes.Equal(encoded, []byte{0, 0}) {
		t.Fatalf("zero handle = %x, %v", encoded, err)
	}
	second, err := Encode(Handle{})
	if err != nil {
		t.Fatal(err)
	}
	encoded[0] = 0xff
	if !bytes.Equal(second, []byte{0, 0}) {
		t.Fatal("mutating one Encode result changed a later result")
	}
	decoded, consumed, err := Decode(second)
	if err != nil || decoded != (Handle{}) || consumed != 2 {
		t.Fatalf("Decode(zero) = %+v,%d,%v", decoded, consumed, err)
	}
}

func FuzzHandleRoundTrip(f *testing.F) {
	f.Add(uint64(0), uint64(0))
	f.Add(uint64(127), uint64(128))
	f.Add(uint64(math.MaxUint64-1), uint64(math.MaxUint64-1))
	f.Fuzz(func(t *testing.T, offset, size uint64) {
		if offset == Unset || size == Unset {
			t.Skip()
		}
		handle := Handle{Offset: offset, Size: size}
		encoded, err := Encode(handle)
		if err != nil {
			t.Fatal(err)
		}
		decoded, consumed, err := Decode(append(bytes.Clone(encoded), 0xde, 0xad))
		if err != nil || decoded != handle || consumed != len(encoded) {
			t.Fatalf("round trip = %+v,%d,%v", decoded, consumed, err)
		}
	})
}

func TestBoundedGeneratedValuesMatchReference(t *testing.T) {
	rng := rand.New(rand.NewSource(0x21f))
	for range 4096 {
		offset := rng.Uint64()
		size := rng.Uint64()
		if offset == Unset {
			offset--
		}
		if size == Unset {
			size--
		}
		handle := Handle{Offset: offset, Size: size}
		encoded, err := Encode(handle)
		if err != nil {
			t.Fatal(err)
		}
		want := append(referenceUvarint(offset), referenceUvarint(size)...)
		if !bytes.Equal(encoded, want) {
			t.Fatalf("generated %+v mismatch", handle)
		}
	}
}

func referenceUvarint(value uint64) []byte {
	var encoded []byte
	for value >= 0x80 {
		encoded = append(encoded, byte(value&0x7f)|0x80)
		value >>= 7
	}
	return append(encoded, byte(value))
}
