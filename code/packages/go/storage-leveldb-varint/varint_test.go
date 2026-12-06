package storageleveldbvarint

import (
	"bytes"
	"errors"
	"math"
	"testing"
)

func TestAppend32CanonicalAndPreservesPrefix(t *testing.T) {
	values := []uint32{0, 1, 127, 128, 255, 16383, 16384, 1 << 21, 1 << 28, math.MaxUint32}
	for _, value := range values {
		prefix := []byte{0x31, 0x72, 0xa5}
		encoded := Append32(prefix, value)
		if !bytes.Equal(encoded[:len(prefix)], prefix) {
			t.Fatalf("Append32(%d) changed prefix: %x", value, encoded)
		}
		got, consumed, err := Decode32(encoded[len(prefix):])
		if err != nil || got != value || consumed != len(encoded)-len(prefix) {
			t.Fatalf("roundtrip %d = %d, %d, %v", value, got, consumed, err)
		}
	}
}

func TestAppend64CanonicalAndPreservesPrefix(t *testing.T) {
	values := []uint64{0, 1, 127, 128, 16384, 1 << 28, 1 << 35, 1 << 42, 1 << 49, 1 << 56, math.MaxUint64}
	for _, value := range values {
		prefix := []byte{0x31, 0x72, 0xa5}
		encoded := Append64(prefix, value)
		if !bytes.Equal(encoded[:len(prefix)], prefix) {
			t.Fatalf("Append64(%d) changed prefix: %x", value, encoded)
		}
		got, consumed, err := Decode64(encoded[len(prefix):])
		if err != nil || got != value || consumed != len(encoded)-len(prefix) {
			t.Fatalf("roundtrip %d = %d, %d, %v", value, got, consumed, err)
		}
	}
}

func TestDecodeAcceptsNonMinimalAndLeavesTrailingBytes(t *testing.T) {
	got32, n32, err32 := Decode32([]byte{0x81, 0x00, 0x45})
	if err32 != nil || got32 != 1 || n32 != 2 {
		t.Fatalf("Decode32 non-minimal = %d, %d, %v", got32, n32, err32)
	}
	got64, n64, err64 := Decode64([]byte{0x81, 0x00, 0x45})
	if err64 != nil || got64 != 1 || n64 != 2 {
		t.Fatalf("Decode64 non-minimal = %d, %d, %v", got64, n64, err64)
	}
}

func TestDecodeDiscardsExcessTerminalPayloadBits(t *testing.T) {
	for _, test := range []struct {
		name  string
		input []byte
		want  uint32
	}{
		{"high bits", []byte{0xff, 0xff, 0xff, 0xff, 0x7f}, math.MaxUint32},
		{"terminal excess", []byte{0x80, 0x80, 0x80, 0x80, 0x70}, 0},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, consumed, err := Decode32(test.input)
			if err != nil || got != test.want || consumed != 5 {
				t.Fatalf("Decode32(%x) = %d, %d, %v", test.input, got, consumed, err)
			}
		})
	}

	input := bytes.Repeat([]byte{0xff}, 9)
	input = append(input, 0x7f)
	got, consumed, err := Decode64(input)
	if err != nil || got != math.MaxUint64 || consumed != 10 {
		t.Fatalf("Decode64 excess terminal bits = %d, %d, %v", got, consumed, err)
	}
}

func TestDecodeEveryTerminalByteAtEachWidth(t *testing.T) {
	for terminal := 0; terminal < 256; terminal++ {
		prefix32 := bytes.Repeat([]byte{0x80}, 4)
		input32 := append(prefix32, byte(terminal))
		got32, consumed32, err32 := Decode32(input32)
		if terminal < 0x80 {
			want := uint32(uint64(terminal) << 28)
			if err32 != nil || got32 != want || consumed32 != 5 {
				t.Fatalf("Decode32 terminal %02x = %08x, %d, %v; want %08x, 5, nil", terminal, got32, consumed32, err32, want)
			}
		} else if !errors.Is(err32, ErrTooLong) || got32 != 0 || consumed32 != 0 {
			t.Fatalf("Decode32 continued terminal %02x = %08x, %d, %v", terminal, got32, consumed32, err32)
		}

		prefix64 := bytes.Repeat([]byte{0x80}, 9)
		input64 := append(prefix64, byte(terminal))
		got64, consumed64, err64 := Decode64(input64)
		if terminal < 0x80 {
			want := uint64(terminal&1) << 63
			if err64 != nil || got64 != want || consumed64 != 10 {
				t.Fatalf("Decode64 terminal %02x = %016x, %d, %v; want %016x, 10, nil", terminal, got64, consumed64, err64, want)
			}
		} else if !errors.Is(err64, ErrTooLong) || got64 != 0 || consumed64 != 0 {
			t.Fatalf("Decode64 continued terminal %02x = %016x, %d, %v", terminal, got64, consumed64, err64)
		}
	}
}

func TestDecodeFailureClassificationAndZeroResults(t *testing.T) {
	for width, decode := range map[int]func([]byte) (uint64, int, error){
		5: func(src []byte) (uint64, int, error) {
			value, consumed, err := Decode32(src)
			return uint64(value), consumed, err
		},
		10: Decode64,
	} {
		for length := 0; length < width; length++ {
			input := bytes.Repeat([]byte{0x80}, length)
			value, consumed, err := decode(input)
			if !errors.Is(err, ErrTruncated) || value != 0 || consumed != 0 {
				t.Fatalf("width %d length %d = %d, %d, %v", width, length, value, consumed, err)
			}
		}
		input := bytes.Repeat([]byte{0x80}, width)
		value, consumed, err := decode(input)
		if !errors.Is(err, ErrTooLong) || value != 0 || consumed != 0 {
			t.Fatalf("width %d continued limit = %d, %d, %v", width, value, consumed, err)
		}
	}
}

func TestDecodeStopsAtWidthLimit(t *testing.T) {
	input := append(bytes.Repeat([]byte{0x80}, 5), 0x00, 0x77)
	value, consumed, err := Decode32(input)
	if !errors.Is(err, ErrTooLong) || value != 0 || consumed != 0 {
		t.Fatalf("Decode32 beyond width = %d, %d, %v", value, consumed, err)
	}
	value64, consumed64, err64 := Decode64(append(bytes.Repeat([]byte{0x80}, 10), 0x00))
	if !errors.Is(err64, ErrTooLong) || value64 != 0 || consumed64 != 0 {
		t.Fatalf("Decode64 beyond width = %d, %d, %v", value64, consumed64, err64)
	}
}

func TestDecodeHasNoAllocations(t *testing.T) {
	encoded32 := Append32(nil, math.MaxUint32)
	encoded64 := Append64(nil, math.MaxUint64)
	if got := testing.AllocsPerRun(1000, func() {
		if _, _, err := Decode32(encoded32); err != nil {
			panic(err)
		}
		if _, _, err := Decode64(encoded64); err != nil {
			panic(err)
		}
	}); got != 0 {
		t.Fatalf("Decode allocated %v times per run", got)
	}
}

func FuzzDecode32(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {0x80}, {0x80, 0x00}, {0xff, 0xff, 0xff, 0xff, 0x7f}, bytes.Repeat([]byte{0x80}, 6)} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, src []byte) {
		got, consumed, err := Decode32(src)
		if err != nil {
			if got != 0 || consumed != 0 || (!errors.Is(err, ErrTruncated) && !errors.Is(err, ErrTooLong)) {
				t.Fatalf("failure returned partial result: %d, %d, %v", got, consumed, err)
			}
			return
		}
		if consumed < 1 || consumed > 5 || consumed > len(src) {
			t.Fatalf("invalid consumed count %d for %d bytes", consumed, len(src))
		}
	})
}

func FuzzDecode64(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {0x80}, {0x80, 0x00}, {0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f}, bytes.Repeat([]byte{0x80}, 11)} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, src []byte) {
		got, consumed, err := Decode64(src)
		if err != nil {
			if got != 0 || consumed != 0 || (!errors.Is(err, ErrTruncated) && !errors.Is(err, ErrTooLong)) {
				t.Fatalf("failure returned partial result: %d, %d, %v", got, consumed, err)
			}
			return
		}
		if consumed < 1 || consumed > 10 || consumed > len(src) {
			t.Fatalf("invalid consumed count %d for %d bytes", consumed, len(src))
		}
	})
}
