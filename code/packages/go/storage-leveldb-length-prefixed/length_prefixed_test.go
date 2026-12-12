package storageleveldblengthprefixed

import (
	"bytes"
	"errors"
	"math"
	"testing"

	storageleveldbvarint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint"
)

func TestReadReturnsExactBorrowAndLeavesTrailingBytes(t *testing.T) {
	input := []byte{3, 'a', 'b', 'c', 'x', 'y'}
	original := bytes.Clone(input)
	field, consumed, err := Read(input, 3)
	if err != nil || consumed != 4 || string(field) != "abc" {
		t.Fatalf("Read = %q, %d, %v", field, consumed, err)
	}
	if cap(field) != len(field) {
		t.Fatalf("field capacity %d != length %d", cap(field), len(field))
	}
	if !bytes.Equal(input, original) {
		t.Fatalf("Read changed input: %x != %x", input, original)
	}
	field[0] = 'A'
	if input[1] != 'A' {
		t.Fatal("field does not borrow its input")
	}
	if input[4] != 'x' || input[5] != 'y' {
		t.Fatalf("borrow exposed trailing bytes: %x", input)
	}
}

func TestReadAcceptsZeroLengthAtZeroLimit(t *testing.T) {
	input := []byte{0, 't', 'a', 'i', 'l'}
	field, consumed, err := Read(input, 0)
	if err != nil || field == nil || len(field) != 0 || cap(field) != 0 || consumed != 1 {
		t.Fatalf("Read empty = %#v, %d, %v", field, consumed, err)
	}
	if input[1] != 't' {
		t.Fatal("empty field changed trailing input")
	}
}

func TestReadUsesExactLimitAndFieldTooLargePrecedesPayloadAvailability(t *testing.T) {
	field, consumed, err := Read([]byte{2, 'o', 'k'}, 2)
	if err != nil || string(field) != "ok" || consumed != 3 {
		t.Fatalf("exact limit = %q, %d, %v", field, consumed, err)
	}

	input := storageleveldbvarint.Append32(nil, 17)
	field, consumed, err = Read(input, 16)
	if err != ErrFieldTooLarge || field != nil || consumed != 0 {
		t.Fatalf("oversized unavailable field = %v, %d, %v", field, consumed, err)
	}
}

func TestReadReportsShortPayloadAfterLimitCheck(t *testing.T) {
	input := []byte{3, 'a', 'b'}
	field, consumed, err := Read(input, 3)
	if err != ErrShortPayload || field != nil || consumed != 0 {
		t.Fatalf("short payload = %v, %d, %v", field, consumed, err)
	}

	input = storageleveldbvarint.Append32(nil, math.MaxUint32)
	field, consumed, err = Read(input, math.MaxUint32)
	if err != ErrShortPayload || field != nil || consumed != 0 {
		t.Fatalf("max uint32 short payload = %v, %d, %v", field, consumed, err)
	}
}

func TestReadPropagatesLowerVarintErrorsExactly(t *testing.T) {
	for _, test := range []struct {
		input []byte
		want  error
	}{
		{[]byte{0x80}, storageleveldbvarint.ErrTruncated},
		{bytes.Repeat([]byte{0x80}, 5), storageleveldbvarint.ErrTooLong},
	} {
		field, consumed, err := Read(test.input, math.MaxUint32)
		if err != test.want || field != nil || consumed != 0 {
			t.Fatalf("Read(%x) = %v, %d, %v; want exact %v", test.input, field, consumed, err, test.want)
		}
	}
}

func TestReadUsesLevelDBCompatibleNonMinimalLength(t *testing.T) {
	input := []byte{0x82, 0x00, 'o', 'k', '!'}
	field, consumed, err := Read(input, 2)
	if err != nil || string(field) != "ok" || consumed != 4 {
		t.Fatalf("non-minimal prefix = %q, %d, %v", field, consumed, err)
	}
}

func TestReadDoesNotAllocate(t *testing.T) {
	input := []byte{4, 't', 'e', 's', 't', 'x'}
	if got := testing.AllocsPerRun(1000, func() {
		field, consumed, err := Read(input, 4)
		if err != nil || consumed != 5 || len(field) != 4 {
			panic("unexpected read result")
		}
	}); got != 0 {
		t.Fatalf("Read allocated %v times per call", got)
	}
}

func TestEncodeReturnsCanonicalDetachedRoundTrip(t *testing.T) {
	payload := []byte{0, 1, 0x80, 0xff, 'x'}
	before := bytes.Clone(payload)
	encoded, err := Encode(payload, uint32(len(payload)))
	if err != nil {
		t.Fatal(err)
	}
	want := append(storageleveldbvarint.Append32(nil, uint32(len(payload))), payload...)
	if !bytes.Equal(encoded, want) {
		t.Fatalf("Encode = %x, want %x", encoded, want)
	}
	if !bytes.Equal(payload, before) {
		t.Fatalf("Encode changed input: %x != %x", payload, before)
	}
	field, consumed, err := Read(encoded, uint32(len(payload)))
	if err != nil || consumed != len(encoded) || !bytes.Equal(field, payload) {
		t.Fatalf("Read(Encode(payload)) = %x, %d, %v", field, consumed, err)
	}
	encoded[len(encoded)-1] ^= 0xff
	if !bytes.Equal(payload, before) {
		t.Fatalf("encoded output aliases input: %x", payload)
	}
}

func TestEncodeEmptyAndExactLimit(t *testing.T) {
	for _, field := range [][]byte{nil, {}} {
		encoded, err := Encode(field, 0)
		if err != nil || !bytes.Equal(encoded, []byte{0}) {
			t.Fatalf("Encode empty = %x, %v", encoded, err)
		}
	}

	encoded, err := Encode([]byte("ok"), 2)
	if err != nil || !bytes.Equal(encoded, []byte{2, 'o', 'k'}) {
		t.Fatalf("Encode exact limit = %x, %v", encoded, err)
	}
}

func TestEncodeRefusesOverLimitWithoutMutation(t *testing.T) {
	field := []byte{0, 0xff, 'x'}
	before := bytes.Clone(field)
	encoded, err := Encode(field, 2)
	if err != ErrFieldTooLarge || encoded != nil {
		t.Fatalf("Encode over limit = %x, %v", encoded, err)
	}
	if !bytes.Equal(field, before) {
		t.Fatalf("Encode changed refused input: %x != %x", field, before)
	}
}

func TestEncodeCanonicalVarintLengthBoundaries(t *testing.T) {
	for _, size := range []int{0, 1, 127, 128, 16383, 16384, (1 << 21) - 1, 1 << 21} {
		field := bytes.Repeat([]byte{0xa5}, size)
		encoded, err := Encode(field, uint32(size))
		if err != nil {
			t.Fatalf("Encode size %d: %v", size, err)
		}
		prefix := storageleveldbvarint.Append32(nil, uint32(size))
		if !bytes.Equal(encoded[:len(prefix)], prefix) || !bytes.Equal(encoded[len(prefix):], field) {
			t.Fatalf("Encode size %d has noncanonical prefix or wrong payload", size)
		}
		decoded, consumed, err := Read(encoded, uint32(size))
		if err != nil || consumed != len(encoded) || !bytes.Equal(decoded, field) {
			t.Fatalf("roundtrip size %d: consumed %d, err %v", size, consumed, err)
		}
	}
}

func TestCheckedExtentRejectsIntOverflow(t *testing.T) {
	maxInt := int(^uint(0) >> 1)
	if got, ok := checkedExtent(5, maxInt-5); !ok || got != maxInt {
		t.Fatalf("exact max extent = %d, %v", got, ok)
	}
	if got, ok := checkedExtent(5, maxInt-4); ok || got != 0 {
		t.Fatalf("overflow extent = %d, %v", got, ok)
	}
	for _, pair := range [][2]int{{-1, 0}, {0, -1}} {
		if got, ok := checkedExtent(pair[0], pair[1]); ok || got != 0 {
			t.Fatalf("negative extent %v = %d, %v", pair, got, ok)
		}
	}
}

func FuzzEncode(f *testing.F) {
	for _, seed := range [][]byte{nil, {}, {0}, {0, 0xff}, bytes.Repeat([]byte{0xa5}, 128)} {
		f.Add(seed, uint32(len(seed)))
	}
	f.Fuzz(func(t *testing.T, field []byte, maxBytes uint32) {
		before := bytes.Clone(field)
		encoded, err := Encode(field, maxBytes)
		if !bytes.Equal(field, before) {
			t.Fatal("Encode changed caller bytes")
		}
		if uint64(len(field)) > uint64(maxBytes) {
			if err != ErrFieldTooLarge || encoded != nil {
				t.Fatalf("oversized Encode = %x, %v", encoded, err)
			}
			return
		}
		if err != nil {
			t.Fatalf("Encode admitted field failed: %v", err)
		}
		decoded, consumed, err := Read(encoded, maxBytes)
		if err != nil || consumed != len(encoded) || !bytes.Equal(decoded, field) {
			t.Fatalf("round trip = %x, %d, %v", decoded, consumed, err)
		}
		if len(encoded) > 0 {
			encoded[len(encoded)-1] ^= 0xff
			if !bytes.Equal(field, before) {
				t.Fatal("encoded result aliases caller input")
			}
		}
	})
}

func FuzzRead(f *testing.F) {
	for _, seed := range [][]byte{
		{}, {0}, {0, 'x'}, {1, 'x', 'y'}, {0x82, 0, 'o', 'k'},
		bytes.Repeat([]byte{0x80}, 5), storageleveldbvarint.Append32(nil, math.MaxUint32),
	} {
		f.Add(seed, uint32(64))
	}
	f.Fuzz(func(t *testing.T, input []byte, maxBytes uint32) {
		before := bytes.Clone(input)
		field, consumed, err := Read(input, maxBytes)
		if !bytes.Equal(before, input) {
			t.Fatal("Read changed caller bytes")
		}
		if err != nil {
			if field != nil || consumed != 0 {
				t.Fatalf("refusal returned partial field: %x, %d, %v", field, consumed, err)
			}
			if !errors.Is(err, storageleveldbvarint.ErrTruncated) && !errors.Is(err, storageleveldbvarint.ErrTooLong) && err != ErrFieldTooLarge && err != ErrShortPayload {
				t.Fatalf("unexpected error %v", err)
			}
			return
		}
		if consumed < 1 || consumed > len(input) || cap(field) != len(field) || uint64(len(field)) > uint64(maxBytes) {
			t.Fatalf("invalid field result: %x, cap %d, consumed %d", field, cap(field), consumed)
		}
	})
}
