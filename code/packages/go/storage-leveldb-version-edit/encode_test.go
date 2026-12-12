package storageleveldbversionedit

import (
	"bytes"
	"math"
	"reflect"
	"testing"

	storageleveldblengthprefixed "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed"
	storageleveldbvarint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint"
	storageleveldbversioneditentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit-entry"
)

func TestEncodeMatchesCanonicalLevelDBWholeRecordOrder(t *testing.T) {
	deleted := []DeletedFile{{Level: 4, Number: 19}, {Level: 1, Number: 8}, {Level: 4, Number: 2}, {Level: 4, Number: 19}}
	originalDeleted := append([]DeletedFile(nil), deleted...)
	edit := Edit{
		Comparator:      OptionalBytes{Present: true, Value: []byte("cmp")},
		LogNumber:       OptionalNumber{Present: true, Value: math.MaxUint64},
		PrevLogNumber:   OptionalNumber{Present: true, Value: 2},
		NextFileNumber:  OptionalNumber{Present: true, Value: 128},
		LastSequence:    OptionalNumber{Present: true, Value: 0},
		CompactPointers: []CompactPointer{{Level: 3, Key: []byte("cp-first")}, {Level: 0, Key: []byte{0, 0xff}}},
		DeletedFiles:    deleted,
		NewFiles: []NewFile{
			{Level: 5, Number: 10, FileSize: 11, Smallest: []byte("s1"), Largest: []byte("l1")},
			{Level: 0, Number: 12, FileSize: math.MaxUint64, Smallest: []byte("s2"), Largest: []byte("l2")},
		},
	}
	want := []byte{}
	want = appendField(want, storageleveldbversioneditentry.TagComparator, []byte("cmp"))
	want = appendRecordNumber(want, storageleveldbversioneditentry.TagLogNumber, math.MaxUint64)
	want = appendRecordNumber(want, storageleveldbversioneditentry.TagPrevLogNumber, 2)
	want = appendRecordNumber(want, storageleveldbversioneditentry.TagNextFileNumber, 128)
	want = appendRecordNumber(want, storageleveldbversioneditentry.TagLastSequence, 0)
	want = appendCompact(want, 3, []byte("cp-first"))
	want = appendCompact(want, 0, []byte{0, 0xff})
	want = appendDeleted(want, 1, 8)
	want = appendDeleted(want, 4, 2)
	want = appendDeleted(want, 4, 19)
	want = appendFile(want, 5, 10, 11, []byte("s1"), []byte("l1"))
	want = appendFile(want, 0, 12, math.MaxUint64, []byte("s2"), []byte("l2"))

	got, err := Encode(edit, len(want), 64)
	if err != nil || !bytes.Equal(got, want) || cap(got) != len(got) {
		t.Fatalf("Encode = %x (cap %d), %v; want %x", got, cap(got), err, want)
	}
	if !reflect.DeepEqual(deleted, originalDeleted) {
		t.Fatalf("Encode changed caller deletion order: %#v", deleted)
	}
	decoded, err := Decode(got, 32, 64)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(decoded, wantEditForCanonicalRecord(edit)) {
		t.Fatalf("Decode(Encode(edit)) = %#v", decoded)
	}
}

func TestEncodePreservesPresenceAndIgnoresAbsentValues(t *testing.T) {
	edit := Edit{
		Comparator:     OptionalBytes{Present: true, Value: []byte{}},
		LogNumber:      OptionalNumber{Present: true, Value: 0},
		PrevLogNumber:  OptionalNumber{Present: false, Value: math.MaxUint64},
		NextFileNumber: OptionalNumber{Present: true, Value: 0},
		LastSequence:   OptionalNumber{Present: false, Value: math.MaxUint64},
	}
	got, err := Encode(edit, 16, 0)
	if err != nil {
		t.Fatal(err)
	}
	want := appendField(nil, storageleveldbversioneditentry.TagComparator, nil)
	want = appendRecordNumber(want, storageleveldbversioneditentry.TagLogNumber, 0)
	want = appendRecordNumber(want, storageleveldbversioneditentry.TagNextFileNumber, 0)
	if !bytes.Equal(got, want) {
		t.Fatalf("optional zero wire = %x; want %x", got, want)
	}
	decoded, err := Decode(got, 4, 0)
	if err != nil || !decoded.Comparator.Present || decoded.Comparator.Value == nil ||
		!decoded.LogNumber.Present || decoded.LogNumber.Value != 0 || !decoded.NextFileNumber.Present || decoded.NextFileNumber.Value != 0 ||
		decoded.PrevLogNumber.Present || decoded.LastSequence.Present {
		t.Fatalf("optional presence roundtrip = %#v, %v", decoded, err)
	}
	empty, err := Encode(Edit{}, 0, 0)
	if err != nil || empty == nil || len(empty) != 0 {
		t.Fatalf("empty zero-cap record = %#v, %v", empty, err)
	}
}

func TestEncodeChecksRecordLimitAtExactBoundary(t *testing.T) {
	edit := Edit{LogNumber: OptionalNumber{Present: true, Value: 128}}
	wire, err := Encode(edit, math.MaxInt, 0)
	if err != nil {
		t.Fatal(err)
	}
	if exact, err := Encode(edit, len(wire), 0); err != nil || !bytes.Equal(exact, wire) {
		t.Fatalf("exact record cap = %x, %v", exact, err)
	}
	if over, err := Encode(edit, len(wire)-1, 0); err != ErrRecordTooLarge || over != nil {
		t.Fatalf("one-short record cap = %x, %v", over, err)
	}
	if empty, err := Encode(Edit{}, -1, math.MaxUint32); err != ErrInvalidRecordLimit || empty != nil {
		t.Fatalf("negative cap = %x, %v", empty, err)
	}
}

func TestEncodePropagatesEntryErrorsInWireOrderAndReturnsNoPartialBytes(t *testing.T) {
	for _, test := range []struct {
		name     string
		edit     Edit
		cap      int
		fieldCap uint32
		want     error
	}{
		{"first entry exceeds record cap", Edit{LogNumber: OptionalNumber{Present: true, Value: 1}}, 1, 8, ErrRecordTooLarge},
		{"late invalid compact pointer", Edit{LogNumber: OptionalNumber{Present: true, Value: 1}, CompactPointers: []CompactPointer{{Level: 7, Key: []byte("k")}}}, 32, 8, storageleveldbversioneditentry.ErrInvalidLevel},
		{"late oversized new-file key", Edit{LogNumber: OptionalNumber{Present: true, Value: 1}, NewFiles: []NewFile{{Level: 0, Number: 1, FileSize: 1, Smallest: []byte("too-wide"), Largest: []byte("z")}}}, 128, 3, storageleveldblengthprefixed.ErrFieldTooLarge},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Encode(test.edit, test.cap, test.fieldCap)
			if err != test.want || got != nil {
				t.Fatalf("Encode = %x, %v; want nil, exact %v", got, err, test.want)
			}
		})
	}
}

func TestEncodeReturnsDetachedBytesAndKeepsInputs(t *testing.T) {
	key := []byte("opaque-key")
	deleted := []DeletedFile{{Level: 3, Number: 8}, {Level: 1, Number: 9}}
	deletedBefore := append([]DeletedFile(nil), deleted...)
	edit := Edit{CompactPointers: []CompactPointer{{Level: 2, Key: key}}, DeletedFiles: deleted}
	encoded, err := Encode(edit, 128, 64)
	if err != nil {
		t.Fatal(err)
	}
	before := bytes.Clone(encoded)
	key[0] ^= 1
	if !bytes.Equal(encoded, before) {
		t.Fatal("encoded output aliases the input key")
	}
	encoded[0] ^= 1
	if !reflect.DeepEqual(deleted, deletedBefore) {
		t.Fatal("Encode reordered caller deletions")
	}
	if bytes.Equal(encoded, before) {
		t.Fatal("returned encoding was not mutable")
	}
}

func TestEncodeUsesWireOrderForRecordTooLargeBeforeLaterEntryError(t *testing.T) {
	edit := Edit{
		LogNumber:       OptionalNumber{Present: true, Value: math.MaxUint64},
		CompactPointers: []CompactPointer{{Level: 7, Key: []byte("k")}},
	}
	if encoded, err := Encode(edit, 1, 64); err != ErrRecordTooLarge || encoded != nil {
		t.Fatalf("record cap precedence = %x, %v", encoded, err)
	}
	if encoded, err := Encode(edit, 64, 64); err != storageleveldbversioneditentry.ErrInvalidLevel || encoded != nil {
		t.Fatalf("entry error precedence = %x, %v", encoded, err)
	}
}

func FuzzEncode(f *testing.F) {
	f.Add([]byte("cmp"), uint64(3), uint64(5), []byte("key"), []byte("small"), []byte("large"), 64, uint32(64))
	f.Add([]byte{}, uint64(0), uint64(0), []byte{}, []byte("a"), []byte("z"), 1, uint32(1))
	f.Fuzz(func(t *testing.T, comparator []byte, number, fileSize uint64, key, smallest, largest []byte, maxRecordBytes int, maxFieldBytes uint32) {
		deleted := []DeletedFile{{Level: 4, Number: 3}, {Level: 1, Number: 8}, {Level: 4, Number: 3}}
		edit := Edit{
			Comparator:      OptionalBytes{Present: true, Value: comparator},
			LogNumber:       OptionalNumber{Present: true, Value: number},
			CompactPointers: []CompactPointer{{Level: 2, Key: key}},
			DeletedFiles:    deleted,
			NewFiles:        []NewFile{{Level: 3, Number: number, FileSize: fileSize, Smallest: smallest, Largest: largest}},
		}
		deletedBefore := append([]DeletedFile(nil), deleted...)
		inputBefore := cloneEditBytes(edit)
		encoded, err := Encode(edit, maxRecordBytes, maxFieldBytes)
		if !reflect.DeepEqual(edit.DeletedFiles, deletedBefore) || !equalEditBytes(edit, inputBefore) {
			t.Fatal("Encode changed caller-owned inputs")
		}
		if err != nil {
			if encoded != nil {
				t.Fatalf("refusal returned bytes: %x, %v", encoded, err)
			}
			return
		}
		if len(encoded) > maxRecordBytes {
			t.Fatalf("record size %d exceeds cap %d", len(encoded), maxRecordBytes)
		}
		decoded, err := Decode(encoded, len(encoded)+1, maxFieldBytes)
		if err != nil {
			t.Fatalf("encoded record failed Decode: %v", err)
		}
		reencoded, err := Encode(decoded, len(encoded), maxFieldBytes)
		if err != nil || !bytes.Equal(reencoded, encoded) {
			t.Fatalf("canonical roundtrip = %x, %v", reencoded, err)
		}
	})
}

func appendCompact(input []byte, level uint32, key []byte) []byte {
	input = storageleveldbvarint.Append32(input, storageleveldbversioneditentry.TagCompactPointer)
	input = storageleveldbvarint.Append32(input, level)
	input = storageleveldbvarint.Append32(input, uint32(len(key)))
	return append(input, key...)
}

func appendDeleted(input []byte, level uint32, number uint64) []byte {
	input = storageleveldbvarint.Append32(input, storageleveldbversioneditentry.TagDeletedFile)
	input = storageleveldbvarint.Append32(input, level)
	return storageleveldbvarint.Append64(input, number)
}

func appendFile(input []byte, level uint32, number, size uint64, smallest, largest []byte) []byte {
	input = storageleveldbvarint.Append32(input, storageleveldbversioneditentry.TagNewFile)
	input = storageleveldbvarint.Append32(input, level)
	input = storageleveldbvarint.Append64(input, number)
	input = storageleveldbvarint.Append64(input, size)
	input = appendTestFieldBytes(input, smallest)
	return appendTestFieldBytes(input, largest)
}

func appendTestField(input []byte, tag uint32, value []byte) []byte {
	input = storageleveldbvarint.Append32(input, tag)
	return appendTestFieldBytes(input, value)
}

func appendTestFieldBytes(input, value []byte) []byte {
	input = storageleveldbvarint.Append32(input, uint32(len(value)))
	return append(input, value...)
}

func appendRecordNumber(input []byte, tag uint32, value uint64) []byte {
	input = storageleveldbvarint.Append32(input, tag)
	return storageleveldbvarint.Append64(input, value)
}

func wantEditForCanonicalRecord(edit Edit) Edit {
	deleted := canonicalDeleted(edit.DeletedFiles)
	return Edit{
		Comparator: edit.Comparator, LogNumber: edit.LogNumber, PrevLogNumber: edit.PrevLogNumber,
		NextFileNumber: edit.NextFileNumber, LastSequence: edit.LastSequence,
		CompactPointers: edit.CompactPointers, DeletedFiles: deleted, NewFiles: edit.NewFiles,
	}
}

type editBytes struct {
	comparator []byte
	compact    [][]byte
	smallest   [][]byte
	largest    [][]byte
}

func cloneEditBytes(edit Edit) editBytes {
	result := editBytes{comparator: bytes.Clone(edit.Comparator.Value)}
	for _, pointer := range edit.CompactPointers {
		result.compact = append(result.compact, bytes.Clone(pointer.Key))
	}
	for _, file := range edit.NewFiles {
		result.smallest = append(result.smallest, bytes.Clone(file.Smallest))
		result.largest = append(result.largest, bytes.Clone(file.Largest))
	}
	return result
}

func equalEditBytes(edit Edit, original editBytes) bool {
	if !bytes.Equal(edit.Comparator.Value, original.comparator) || len(edit.CompactPointers) != len(original.compact) || len(edit.NewFiles) != len(original.smallest) || len(edit.NewFiles) != len(original.largest) {
		return false
	}
	for index, pointer := range edit.CompactPointers {
		if !bytes.Equal(pointer.Key, original.compact[index]) {
			return false
		}
	}
	for index, file := range edit.NewFiles {
		if !bytes.Equal(file.Smallest, original.smallest[index]) || !bytes.Equal(file.Largest, original.largest[index]) {
			return false
		}
	}
	return true
}
