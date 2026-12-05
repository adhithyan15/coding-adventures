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

func TestEncodeMatchesCanonicalHeaderAndOrderedOperations(t *testing.T) {
	batch := Batch{Sequence: math.MaxUint64, Operations: []Operation{
		{Kind: Delete, Key: []byte{0, 'x'}},
		{Kind: Put, Key: []byte("same"), Value: nil},
		{Kind: Put, Key: []byte("same"), Value: []byte{0, 0xff, 'v'}},
		{Kind: Delete, Key: []byte("same"), Value: []byte{}},
	}}
	want := batchHeader(math.MaxUint64, 4)
	want = appendDelete(want, []byte{0, 'x'})
	want = appendPut(want, []byte("same"), nil)
	want = appendPut(want, []byte("same"), []byte{0, 0xff, 'v'})
	want = appendDelete(want, []byte("same"))

	wire, err := Encode(batch, 4, 64)
	if err != nil || !bytes.Equal(wire, want) {
		t.Fatalf("Encode=(%x,%v), want %x", wire, err, want)
	}
	if binary.LittleEndian.Uint64(wire[:8]) != math.MaxUint64 || binary.LittleEndian.Uint32(wire[8:12]) != 4 {
		t.Fatalf("header did not retain raw sequence/count: %x", wire[:headerBytes])
	}
	decoded, err := Decode(wire, 4, 64)
	if err != nil || decoded.Sequence != batch.Sequence || len(decoded.Operations) != 4 {
		t.Fatalf("Decode(Encode(batch))=(%#v,%v)", decoded, err)
	}
	if decoded.Operations[0].Kind != Delete || !bytes.Equal(decoded.Operations[0].Key, []byte{0, 'x'}) ||
		decoded.Operations[1].Kind != Put || !bytes.Equal(decoded.Operations[1].Key, []byte("same")) ||
		decoded.Operations[1].Value == nil || len(decoded.Operations[1].Value) != 0 ||
		decoded.Operations[2].Kind != Put || !bytes.Equal(decoded.Operations[2].Value, []byte{0, 0xff, 'v'}) ||
		decoded.Operations[3].Kind != Delete {
		t.Fatalf("operation order or empty-value semantics changed: %#v", decoded.Operations)
	}

	batch.Operations[0].Key[0] = 'z'
	batch.Operations[2].Value[0] = 'z'
	if !bytes.Equal(wire, want) {
		t.Fatal("encoded output aliases caller fields")
	}
}

func TestEncodeEmptyBatchAndTombstoneEmptyValues(t *testing.T) {
	for _, operations := range [][]Operation{nil, {}} {
		wire, err := Encode(Batch{Sequence: 7, Operations: operations}, 0, 0)
		if err != nil || !bytes.Equal(wire, batchHeader(7, 0)) {
			t.Fatalf("empty Encode=(%x,%v)", wire, err)
		}
	}

	nilValue, err := Encode(Batch{Operations: []Operation{{Kind: Delete, Key: []byte("k")}}}, 1, 1)
	if err != nil {
		t.Fatal(err)
	}
	emptyValue, err := Encode(Batch{Operations: []Operation{{Kind: Delete, Key: []byte("k"), Value: []byte{}}}}, 1, 1)
	if err != nil || !bytes.Equal(nilValue, emptyValue) {
		t.Fatalf("nil/empty Delete values differ: %x / %x, %v", nilValue, emptyValue, err)
	}
}

func TestEncodeBoundedExactFitHeaderOnlyAndOneByteShort(t *testing.T) {
	batch := Batch{Sequence: math.MaxUint64, Operations: []Operation{
		{Kind: Delete, Key: []byte("same")},
		{Kind: Put, Key: []byte("same"), Value: []byte{0, 0xff, 'v'}},
	}}
	legacy, err := Encode(batch, 2, 8)
	if err != nil {
		t.Fatal(err)
	}
	for _, limit := range []int{len(legacy), len(legacy) + 10} {
		got, err := EncodeBounded(batch, 2, 8, limit)
		if err != nil || !bytes.Equal(got, legacy) {
			t.Fatalf("limit %d: EncodeBounded=(%x,%v), legacy=%x", limit, got, err, legacy)
		}
	}
	got, err := EncodeBounded(batch, 2, 8, len(legacy)-1)
	if got != nil || err != ErrRecordTooLarge {
		t.Fatalf("one-byte-short=(%x,%v)", got, err)
	}
	for _, limit := range []int{0, 11, 12} {
		got, err := EncodeBounded(Batch{Sequence: 17}, 0, 0, limit)
		if limit < headerBytes {
			if got != nil || err != ErrRecordTooLarge {
				t.Fatalf("header limit %d=(%x,%v)", limit, got, err)
			}
		} else if err != nil || !bytes.Equal(got, batchHeader(17, 0)) {
			t.Fatalf("header exact limit %d=(%x,%v)", limit, got, err)
		}
	}
}

func TestEncodeBoundedPreservesExistingAdmissionOrder(t *testing.T) {
	for _, test := range []struct {
		name          string
		batch         Batch
		maxOperations int
		maxFieldBytes uint32
		maxRecord     int
		want          error
	}{
		{"negative operation limit before negative byte limit", Batch{Operations: []Operation{{Kind: 99}}}, -1, 0, -1, ErrInvalidOperationLimit},
		{"count before negative byte limit", Batch{Operations: []Operation{{Kind: 99}}}, 0, 0, -1, ErrTooManyOperations},
		{"negative record limit after count", Batch{}, 0, 0, -1, ErrInvalidRecordLimit},
		{"kind before too-small record limit", Batch{Operations: []Operation{{Kind: 99}}}, 1, 0, 0, ErrUnknownKind},
		{"delete shape before record limit", Batch{Operations: []Operation{{Kind: Delete, Value: []byte("x")}}}, 1, 4, 0, ErrDeleteHasValue},
		{"field width before record limit", Batch{Operations: []Operation{{Kind: Put, Key: []byte("long"), Value: []byte("also long")}}}, 1, 3, 0, storageleveldblengthprefixed.ErrFieldTooLarge},
		{"record limit after valid operation", Batch{Operations: []Operation{{Kind: Put, Key: []byte("k"), Value: []byte("v")}}}, 1, 1, 12, ErrRecordTooLarge},
	} {
		t.Run(test.name, func(t *testing.T) {
			before := cloneBatch(test.batch)
			wire, err := EncodeBounded(test.batch, test.maxOperations, test.maxFieldBytes, test.maxRecord)
			if wire != nil || err != test.want {
				t.Fatalf("EncodeBounded=(%x,%v), want nil/%v", wire, err, test.want)
			}
			if !reflect.DeepEqual(test.batch, before) {
				t.Fatal("EncodeBounded changed refused input")
			}
		})
	}
}

func TestEncodeAndBoundedEncoderShareCanonicalBytesAndInputOwnership(t *testing.T) {
	key := []byte{0, 0xff, 'k'}
	value := []byte("value")
	batch := Batch{Sequence: math.MaxUint64, Operations: []Operation{{Kind: Put, Key: key, Value: value}}}
	legacy, err := Encode(batch, 1, 8)
	if err != nil {
		t.Fatal(err)
	}
	bounded, err := EncodeBounded(batch, 1, 8, len(legacy))
	if err != nil || !bytes.Equal(legacy, bounded) {
		t.Fatalf("bounded canonical=(%x,%v), legacy=%x", bounded, err, legacy)
	}
	key[0] = 'x'
	value[0] = 'x'
	if !bytes.Equal(bounded, legacy) {
		t.Fatal("encoded result aliases input fields")
	}
}

func TestEncodeBoundedRefusalPrecedesLargeOutputAllocation(t *testing.T) {
	large := bytes.Repeat([]byte{'x'}, 1<<20)
	batch := Batch{Operations: []Operation{{Kind: Put, Key: large, Value: large}}}
	var got []byte
	var gotErr error
	allocations := testing.AllocsPerRun(20, func() {
		got, gotErr = EncodeBounded(batch, 1, 1<<20, 12)
	})
	if got != nil || gotErr != ErrRecordTooLarge {
		t.Fatalf("bounded refusal=(%x,%v)", got, gotErr)
	}
	if allocations > 0.1 {
		t.Fatalf("oversized record allocated %.1f objects before refusing", allocations)
	}
}

func TestEncodeAdmissionAndFieldRefusalOrder(t *testing.T) {
	for _, test := range []struct {
		name          string
		batch         Batch
		maxOperations int
		maxFieldBytes uint32
		want          error
	}{
		{"negative operation limit first", Batch{Operations: []Operation{{Kind: 99}}}, -1, 0, ErrInvalidOperationLimit},
		{"count limit before kind", Batch{Operations: []Operation{{Kind: 99}}}, 0, 0, ErrTooManyOperations},
		{"unknown kind", Batch{Operations: []Operation{{Kind: 99}}}, 1, 0, ErrUnknownKind},
		{"delete nonempty value", Batch{Operations: []Operation{{Kind: Delete, Value: []byte("x")}}}, 1, 1, ErrDeleteHasValue},
		{"delete key too large", Batch{Operations: []Operation{{Kind: Delete, Key: []byte("long")}}}, 1, 3, storageleveldblengthprefixed.ErrFieldTooLarge},
		{"put key before value", Batch{Operations: []Operation{{Kind: Put, Key: []byte("long"), Value: []byte("also long")}}}, 1, 3, storageleveldblengthprefixed.ErrFieldTooLarge},
		{"put value too large", Batch{Operations: []Operation{{Kind: Put, Key: []byte("k"), Value: []byte("long")}}}, 1, 3, storageleveldblengthprefixed.ErrFieldTooLarge},
	} {
		t.Run(test.name, func(t *testing.T) {
			before := cloneBatch(test.batch)
			wire, err := Encode(test.batch, test.maxOperations, test.maxFieldBytes)
			if err != test.want || wire != nil {
				t.Fatalf("Encode=(%x,%v), want nil/%v", wire, err, test.want)
			}
			if !reflect.DeepEqual(test.batch, before) {
				t.Fatal("Encode changed refused input")
			}
		})
	}
}

func TestEncodeCountAndExtentArithmeticBoundaries(t *testing.T) {
	maxInt := int(^uint(0) >> 1)
	if uint64(maxInt) > uint64(math.MaxUint32) {
		if err := validateOperationCount(uint64(math.MaxUint32), maxInt); err != nil {
			t.Fatalf("uint32 max count should fit native max: %v", err)
		}
	} else if err := validateOperationCount(uint64(math.MaxUint32), maxInt); err != ErrTooManyOperations {
		t.Fatalf("uint32 max count should exceed 32-bit operation limit: %v", err)
	}
	if err := validateOperationCount(uint64(math.MaxUint32)+1, maxInt); err != ErrTooManyOperations {
		t.Fatalf("count beyond uint32 = %v", err)
	}
	if got, err := checkedExtent(1, maxInt-1); err != nil || got != maxInt {
		t.Fatalf("exact max extent=(%d,%v)", got, err)
	}
	if got, err := checkedExtent(1, maxInt); err != ErrBatchTooLarge || got != 0 {
		t.Fatalf("overflow extent=(%d,%v)", got, err)
	}
	if got, err := checkedExtent(-1, 1); err != ErrBatchTooLarge || got != 0 {
		t.Fatalf("negative extent=(%d,%v)", got, err)
	}
	if got, err := checkedFieldExtent(maxInt, nil, 0); err != ErrBatchTooLarge || got != 0 {
		t.Fatalf("prefix overflow=(%d,%v)", got, err)
	}
	if got, err := checkedFieldExtent(maxInt-1, []byte{1}, 1); err != ErrBatchTooLarge || got != 0 {
		t.Fatalf("payload overflow=(%d,%v)", got, err)
	}
	if got, err := checkedFieldExtent(0, []byte("too wide"), 1); err != storageleveldblengthprefixed.ErrFieldTooLarge || got != 0 {
		t.Fatalf("field limit=(%d,%v)", got, err)
	}
	if position, err := encodeFieldAt(make([]byte, 2), 1, []byte("wide"), 3); err != storageleveldblengthprefixed.ErrFieldTooLarge || position != 0 {
		t.Fatalf("field encode refusal=(%d,%v)", position, err)
	}
}

func TestEncodeLateRefusalDoesNotAllocatePartialWire(t *testing.T) {
	largeKey := bytes.Repeat([]byte{0x61}, 1<<20)
	batch := Batch{Operations: []Operation{
		{Kind: Put, Key: largeKey, Value: largeKey},
		{Kind: 9},
	}}
	var gotWire []byte
	var gotErr error
	allocations := testing.AllocsPerRun(20, func() {
		gotWire, gotErr = Encode(batch, 2, 1<<20)
	})
	if gotWire != nil || gotErr != ErrUnknownKind {
		t.Fatalf("late refusal=(%x,%v)", gotWire, gotErr)
	}
	if allocations > 0.1 {
		t.Fatalf("late preflight refusal allocated %.1f objects per call", allocations)
	}
}

func TestEncodeLengthPrefixBoundaries(t *testing.T) {
	for _, size := range []int{0, 1, 127, 128, 16383, 16384, (1 << 21) - 1, 1 << 21} {
		key := bytes.Repeat([]byte{0xa5}, size)
		batch := Batch{Sequence: 0x0102030405060708, Operations: []Operation{{Kind: Delete, Key: key}}}
		wire, err := Encode(batch, 1, uint32(size))
		if err != nil {
			t.Fatalf("size %d: %v", size, err)
		}
		field, consumed, err := storageleveldblengthprefixed.Read(wire[headerBytes+1:], uint32(size))
		if err != nil || consumed != len(wire)-headerBytes-1 || !bytes.Equal(field, key) {
			t.Fatalf("size %d field=(%d,%v)", size, consumed, err)
		}
		if binary.LittleEndian.Uint64(wire[:8]) != batch.Sequence {
			t.Fatalf("size %d sequence header changed", size)
		}
		bounded, err := EncodeBounded(batch, 1, uint32(size), len(wire))
		if err != nil || !bytes.Equal(bounded, wire) {
			t.Fatalf("size %d exact bounded output differs: %v", size, err)
		}
		if rejected, err := EncodeBounded(batch, 1, uint32(size), len(wire)-1); rejected != nil || err != ErrRecordTooLarge {
			t.Fatalf("size %d one-byte-short=(%x,%v)", size, rejected, err)
		}
	}
}

func cloneBatch(batch Batch) Batch {
	clone := Batch{Sequence: batch.Sequence}
	if batch.Operations != nil {
		clone.Operations = make([]Operation, len(batch.Operations))
		for index, operation := range batch.Operations {
			clone.Operations[index] = Operation{
				Kind:  operation.Kind,
				Key:   bytes.Clone(operation.Key),
				Value: bytes.Clone(operation.Value),
			}
		}
	}
	return clone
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

func FuzzEncode(f *testing.F) {
	f.Add(uint64(0), byte(Delete), []byte("key"), []byte(nil), uint8(16))
	f.Add(uint64(math.MaxUint64), byte(Put), []byte{0, 0xff}, []byte("value"), uint8(16))
	f.Add(uint64(17), byte(9), []byte("bad"), []byte(nil), uint8(16))
	f.Fuzz(func(t *testing.T, sequence uint64, kind byte, key, value []byte, fieldLimit uint8) {
		if len(key) > 4096 || len(value) > 4096 {
			t.Skip()
		}
		operation := Operation{Kind: Kind(kind), Key: key, Value: value}
		if operation.Kind == Delete {
			operation.Value = nil
		}
		batch := Batch{Sequence: sequence, Operations: []Operation{operation}}
		before := cloneBatch(batch)
		wire, err := Encode(batch, 1, uint32(fieldLimit))
		if !reflect.DeepEqual(batch, before) {
			t.Fatal("Encode changed input batch")
		}
		validKind := operation.Kind == Delete || operation.Kind == Put
		withinLimit := len(key) <= int(fieldLimit) && (operation.Kind != Put || len(value) <= int(fieldLimit))
		if !validKind {
			if wire != nil || err != ErrUnknownKind {
				t.Fatalf("unknown kind Encode=(%x,%v)", wire, err)
			}
			return
		}
		if !withinLimit {
			if wire != nil || err != storageleveldblengthprefixed.ErrFieldTooLarge {
				t.Fatalf("oversized field Encode=(%x,%v)", wire, err)
			}
			return
		}
		if err != nil {
			t.Fatalf("valid Encode error: %v", err)
		}
		decoded, err := Decode(wire, 1, uint32(fieldLimit))
		if err != nil || decoded.Sequence != sequence || len(decoded.Operations) != 1 ||
			decoded.Operations[0].Kind != operation.Kind || !bytes.Equal(decoded.Operations[0].Key, key) ||
			!bytes.Equal(decoded.Operations[0].Value, operation.Value) {
			t.Fatalf("Encode/Decode mismatch: %#v, %v", decoded, err)
		}
	})
}

func FuzzEncodeBounded(f *testing.F) {
	f.Add(uint64(0), byte(Delete), []byte("key"), []byte(nil), int16(0), int16(15))
	f.Add(uint64(math.MaxUint64), byte(Put), []byte{0, 0xff}, []byte("value"), int16(1), int16(24))
	f.Add(uint64(17), byte(9), []byte("bad"), []byte(nil), int16(1), int16(12))
	f.Fuzz(func(t *testing.T, sequence uint64, kind byte, key, value []byte, maxOperations, maxRecord int16) {
		if len(key) > 4096 || len(value) > 4096 {
			t.Skip()
		}
		batch := Batch{Sequence: sequence, Operations: []Operation{{Kind: Kind(kind), Key: key, Value: value}}}
		if batch.Operations[0].Kind == Delete {
			batch.Operations[0].Value = nil
		}
		before := cloneBatch(batch)
		bounded, boundedErr := EncodeBounded(batch, int(maxOperations), 4096, int(maxRecord))
		if !reflect.DeepEqual(batch, before) {
			t.Fatal("EncodeBounded changed input batch")
		}
		if err := validateOperationCount(uint64(len(batch.Operations)), int(maxOperations)); err != nil {
			if bounded != nil || boundedErr != err {
				t.Fatalf("count admission=(%x,%v), want %v", bounded, boundedErr, err)
			}
			return
		}
		if maxRecord < 0 {
			if bounded != nil || boundedErr != ErrInvalidRecordLimit {
				t.Fatalf("negative record limit=(%x,%v)", bounded, boundedErr)
			}
			return
		}
		legacy, legacyErr := Encode(batch, int(maxOperations), 4096)
		if legacyErr != nil {
			if bounded != nil || boundedErr != legacyErr {
				t.Fatalf("bounded operation result=(%x,%v), legacy=%v", bounded, boundedErr, legacyErr)
			}
			return
		}
		if len(legacy) > int(maxRecord) {
			if bounded != nil || boundedErr != ErrRecordTooLarge {
				t.Fatalf("oversize bounded result=(%x,%v), size=%d cap=%d", bounded, boundedErr, len(legacy), maxRecord)
			}
			return
		}
		if boundedErr != nil || !bytes.Equal(bounded, legacy) {
			t.Fatalf("bounded result=(%x,%v), legacy=%x", bounded, boundedErr, legacy)
		}
	})
}
