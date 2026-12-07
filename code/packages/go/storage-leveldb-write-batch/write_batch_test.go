package storageleveldbwritebatch

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math"
	"reflect"
	"testing"

	storageleveldblengthprefixed "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed"
	storageleveldbvarint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint"
)

func batchHeader(sequence uint64, count uint32) []byte {
	wire := make([]byte, headerBytes)
	binary.LittleEndian.PutUint64(wire[:8], sequence)
	binary.LittleEndian.PutUint32(wire[8:], count)
	return wire
}

func appendField(wire, field []byte) []byte {
	wire = storageleveldbvarint.Append32(wire, uint32(len(field)))
	return append(wire, field...)
}

func appendDelete(wire, key []byte) []byte {
	wire = append(wire, byte(Delete))
	return appendField(wire, key)
}

func appendPut(wire, key, value []byte) []byte {
	wire = append(wire, byte(Put))
	wire = appendField(wire, key)
	return appendField(wire, value)
}

func TestDecodePreservesFullSequenceAndOrderedDetachedOperations(t *testing.T) {
	wire := batchHeader(math.MaxUint64, 3)
	wire = appendDelete(wire, []byte("deleted"))
	wire = appendPut(wire, []byte("empty-value"), []byte{})
	wire = appendPut(wire, []byte{}, []byte("value"))
	got, err := Decode(wire, 3, 32)
	if err != nil {
		t.Fatal(err)
	}
	want := Batch{Sequence: math.MaxUint64, Operations: []Operation{
		{Kind: Delete, Key: []byte("deleted"), Value: nil},
		{Kind: Put, Key: []byte("empty-value"), Value: []byte{}},
		{Kind: Put, Key: []byte{}, Value: []byte("value")},
	}}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("Decode=%#v; want %#v", got, want)
	}
	for index := range wire {
		wire[index] ^= 0xff
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("result aliases input: %#v", got)
	}
	second, err := Decode(append(append([]byte(nil), batchHeader(7, 1)...), appendPut(nil, []byte("next"), nil)...), 1, 32)
	if err != nil || second.Sequence != 7 || !bytes.Equal(second.Operations[0].Key, []byte("next")) {
		t.Fatalf("independent Decode=(%#v,%v)", second, err)
	}
}

func TestDecodeHeaderAndCountPrecedence(t *testing.T) {
	if got, err := Decode(nil, -1, 0); err != ErrInvalidOperationLimit || !reflect.DeepEqual(got, Batch{}) {
		t.Fatalf("negative limit=(%#v,%v)", got, err)
	}
	for length := 0; length < headerBytes; length++ {
		if got, err := Decode(make([]byte, length), 0, 0); err != ErrTruncatedHeader || !reflect.DeepEqual(got, Batch{}) {
			t.Fatalf("header length %d=(%#v,%v)", length, got, err)
		}
	}
	tooMany := batchHeader(1, 1)
	tooMany = append(tooMany, 0xff)
	if got, err := Decode(tooMany, 0, 0); err != ErrTooManyOperations || !reflect.DeepEqual(got, Batch{}) {
		t.Fatalf("declared count before tag=(%#v,%v)", got, err)
	}
	tooLargeCount := batchHeader(0, math.MaxUint32)
	if got, err := Decode(tooLargeCount, math.MaxInt32, 0); err != ErrTooManyOperations || !reflect.DeepEqual(got, Batch{}) {
		t.Fatalf("uint32 count on native int=(%#v,%v)", got, err)
	}
	if got, err := Decode(batchHeader(0, 0), 0, 0); err != nil || got.Sequence != 0 || got.Operations != nil {
		t.Fatalf("empty batch=(%#v,%v)", got, err)
	}
}

func TestDecodeStructuralErrorsAndCountMismatch(t *testing.T) {
	for _, test := range []struct {
		name string
		wire []byte
		max  int
		want error
	}{
		{"unknown kind before count mismatch", append(batchHeader(0, 2), 9), 2, ErrUnknownKind},
		{"actual count cap before tag", append(appendDelete(batchHeader(0, 0), []byte("a")), 1), 1, ErrTooManyOperations},
		{"too few operations", batchHeader(0, 1), 1, ErrCountMismatch},
		{"too many actual operations with room", appendDelete(batchHeader(0, 0), []byte("a")), 1, ErrCountMismatch},
	} {
		t.Run(test.name, func(t *testing.T) {
			if got, err := Decode(test.wire, test.max, 16); err != test.want || !reflect.DeepEqual(got, Batch{}) {
				t.Fatalf("Decode=(%#v,%v), want zero/%v", got, err, test.want)
			}
		})
	}
}

func TestDecodeReturnsExactBoundedFieldErrorsAndZeroBatch(t *testing.T) {
	cases := []struct {
		name string
		wire []byte
		max  uint32
		want error
	}{
		{"key width", appendField(append(batchHeader(0, 1), byte(Delete)), []byte("wide")), 3, storageleveldblengthprefixed.ErrFieldTooLarge},
		{"key short payload", append(storageleveldbvarint.Append32(append(batchHeader(0, 1), byte(Delete)), 3), 'a'), 3, storageleveldblengthprefixed.ErrShortPayload},
		{"put value width", appendField(appendField(append(batchHeader(0, 1), byte(Put)), []byte("k")), []byte("wide")), 3, storageleveldblengthprefixed.ErrFieldTooLarge},
		{"put value short payload", append(storageleveldbvarint.Append32(appendField(append(batchHeader(0, 1), byte(Put)), []byte("k")), 2), 'x'), 3, storageleveldblengthprefixed.ErrShortPayload},
		{"truncated key length", append(batchHeader(0, 1), byte(Delete), 0x80), 3, storageleveldbvarint.ErrTruncated},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			if got, err := Decode(test.wire, 1, test.max); err != test.want || !reflect.DeepEqual(got, Batch{}) {
				t.Fatalf("Decode=(%#v,%v), want zero/%v", got, err, test.want)
			}
		})
	}
}

func TestDecodeRejectsUnknownKindBeforeFields(t *testing.T) {
	wire := append(batchHeader(0, 1), 0xff, 0x80)
	if got, err := Decode(wire, 1, 0); err != ErrUnknownKind || !reflect.DeepEqual(got, Batch{}) {
		t.Fatalf("unknown operation=(%#v,%v)", got, err)
	}
	if errors.Is(ErrUnknownKind, storageleveldblengthprefixed.ErrShortPayload) {
		t.Fatal("unknown kind aliases a field error")
	}
}

func TestLateRefusalDoesNotCloneEarlierFields(t *testing.T) {
	largeKey := bytes.Repeat([]byte{0x61}, 1<<20)
	largeValue := bytes.Repeat([]byte{0x76}, 1<<20)
	wire := appendPut(batchHeader(1, 2), largeKey, largeValue)
	wire = append(wire, 0xff)
	var gotErr error
	allocations := testing.AllocsPerRun(20, func() {
		_, gotErr = Decode(wire, 2, 1<<20)
	})
	if gotErr != ErrUnknownKind {
		t.Fatalf("late refusal = %v", gotErr)
	}
	if allocations > 1.1 {
		t.Fatalf("late refusal allocated %.1f objects, want only bounded operation storage", allocations)
	}
}

func FuzzDecode(f *testing.F) {
	f.Add(batchHeader(0, 0), int16(0), uint32(0))
	f.Add(appendPut(batchHeader(math.MaxUint64, 1), []byte("key"), []byte("value")), int16(4), uint32(16))
	f.Add(append(batchHeader(1, 1), 9), int16(1), uint32(8))
	f.Fuzz(func(t *testing.T, wire []byte, maxOperations int16, maxField uint32) {
		if len(wire) > 8192 || maxField > 4096 {
			t.Skip()
		}
		got, err := Decode(wire, int(maxOperations), maxField)
		if err != nil {
			if !reflect.DeepEqual(got, Batch{}) {
				t.Fatalf("refusal leaked Batch=%#v: %v", got, err)
			}
			return
		}
		if len(got.Operations) > int(maxOperations) {
			t.Fatalf("operation limit exceeded: %d > %d", len(got.Operations), maxOperations)
		}
	})
}
