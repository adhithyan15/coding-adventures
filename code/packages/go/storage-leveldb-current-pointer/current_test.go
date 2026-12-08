package storageleveldbcurrentpointer

import (
	"bytes"
	"math"
	"strings"
	"testing"
)

func TestEncodeCanonicalPointers(t *testing.T) {
	for _, test := range []struct {
		number uint64
		want   string
	}{
		{1, "MANIFEST-000001\n"},
		{42, "MANIFEST-000042\n"},
		{1234567, "MANIFEST-1234567\n"},
		{math.MaxUint64, "MANIFEST-18446744073709551615\n"},
	} {
		got, err := Encode(test.number)
		if err != nil || string(got) != test.want {
			t.Fatalf("Encode(%d) = %q, %v; want %q", test.number, got, err, test.want)
		}
		pointer, err := Decode(got)
		if err != nil || pointer.Name != strings.TrimSuffix(test.want, "\n") || pointer.Number != test.number {
			t.Fatalf("Decode(Encode(%d)) = %#v, %v", test.number, pointer, err)
		}
		got[0] ^= 0xff
		if test.want[0] != 'M' {
			t.Fatal("test fixture unexpectedly changed")
		}
	}
}

func TestEncodeRejectsZero(t *testing.T) {
	got, err := Encode(0)
	if err != ErrInvalidDescriptorNumber || got != nil {
		t.Fatalf("Encode(0) = %q, %v; want nil and ErrInvalidDescriptorNumber", got, err)
	}
}

func TestDecodePreservesValidDescriptorSpelling(t *testing.T) {
	for _, test := range []struct {
		name   string
		number uint64
	}{
		{"MANIFEST-1", 1},
		{"MANIFEST-000001", 1},
		{"MANIFEST-18446744073709551615", math.MaxUint64},
		{"MANIFEST-" + strings.Repeat("0", 34) + "18446744073709551615", math.MaxUint64},
	} {
		input := []byte(test.name + "\n")
		if len(input) > MaxPointerBytes {
			t.Fatalf("fixture exceeds pointer bound: %d", len(input))
		}
		pointer, err := Decode(input)
		if err != nil || pointer.Name != test.name || pointer.Number != test.number {
			t.Fatalf("Decode(%q) = %#v, %v", input, pointer, err)
		}
		input[0] = 'X'
		if pointer.Name != test.name {
			t.Fatal("Decode retained caller-owned bytes")
		}
	}
}

func TestDecodeChecksSizeBeforeSyntaxAndNewline(t *testing.T) {
	for _, input := range [][]byte{
		bytes.Repeat([]byte{'x'}, MaxPointerBytes+1),
		append(bytes.Repeat([]byte{'x'}, MaxPointerBytes), 'x'),
	} {
		pointer, err := Decode(input)
		if err != ErrTooLarge || pointer != (Pointer{}) {
			t.Fatalf("Decode oversized input = %#v, %v; want zero and ErrTooLarge", pointer, err)
		}
	}
	for _, input := range [][]byte{nil, {}, []byte("MANIFEST-1"), []byte("MANIFEST-1\n\n")} {
		pointer, err := Decode(input)
		if err != ErrMalformed || pointer != (Pointer{}) {
			t.Fatalf("Decode(%q) = %#v, %v; want zero and ErrMalformed", input, pointer, err)
		}
	}
}

func TestDecodeRefusesZeroAndNonDescriptorContent(t *testing.T) {
	for _, input := range [][]byte{
		[]byte("MANIFEST-0\n"),
		[]byte("CURRENT\n"), []byte("LOCK\n"), []byte("LOG\n"),
		[]byte("000001.sst\n"), []byte("1.log\n"),
		[]byte("MANIFEST-+1\n"), []byte("MANIFEST- 1\n"),
		[]byte("MANIFEST-18446744073709551616\n"),
		[]byte("MANIFEST-1\r\n"), []byte("MANIFEST-1/other\n"),
		[]byte("MANIFEST-1\x00\n"), []byte("MANIFEST-１\n"),
	} {
		want := ErrMalformed
		if bytes.Equal(input, []byte("MANIFEST-0\n")) {
			want = ErrInvalidDescriptorNumber
		}
		pointer, err := Decode(input)
		if err != want || pointer != (Pointer{}) {
			t.Fatalf("Decode(%q) = %#v, %v; want zero and %v", input, pointer, err, want)
		}
	}
}

func FuzzDecode(f *testing.F) {
	for _, seed := range [][]byte{
		[]byte("MANIFEST-000001\n"),
		[]byte("MANIFEST-0\n"),
		[]byte("CURRENT\n"),
		[]byte("MANIFEST-18446744073709551615\n"),
		[]byte("MANIFEST-18446744073709551616\n"),
		bytes.Repeat([]byte{'x'}, MaxPointerBytes),
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		pointer, err := Decode(input)
		if err != nil {
			if pointer != (Pointer{}) || (err != ErrTooLarge && err != ErrMalformed && err != ErrInvalidDescriptorNumber) {
				t.Fatalf("Decode refusal = %#v, %v", pointer, err)
			}
			return
		}
		if pointer.Number == 0 || len(input) > MaxPointerBytes {
			t.Fatalf("invalid admitted pointer: %#v, len=%d", pointer, len(input))
		}
		encoded, err := Encode(pointer.Number)
		if err != nil {
			t.Fatal(err)
		}
		canonical, err := Decode(encoded)
		if err != nil || canonical.Number != pointer.Number {
			t.Fatalf("canonical roundtrip = %#v, %v", canonical, err)
		}
	})
}

func FuzzEncode(f *testing.F) {
	f.Add(uint64(1))
	f.Add(uint64(math.MaxUint64))
	f.Add(uint64(0))
	f.Fuzz(func(t *testing.T, number uint64) {
		encoded, err := Encode(number)
		if number == 0 {
			if err != ErrInvalidDescriptorNumber || encoded != nil {
				t.Fatalf("Encode(0) = %q, %v", encoded, err)
			}
			return
		}
		if err != nil || len(encoded) > MaxPointerBytes || len(encoded) == 0 || encoded[len(encoded)-1] != '\n' {
			t.Fatalf("Encode(%d) = %q, %v", number, encoded, err)
		}
		pointer, err := Decode(encoded)
		if err != nil || pointer.Number != number {
			t.Fatalf("Decode(Encode(%d)) = %#v, %v", number, pointer, err)
		}
	})
}
