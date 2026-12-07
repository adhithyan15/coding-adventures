package storageleveldbversionedit

import (
	"bytes"
	"math"
	"reflect"
	"testing"

	storageleveldbvarint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint"
	storageleveldbversioneditentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit-entry"
)

func TestDecodeEmptyAndEntryLimitBoundaries(t *testing.T) {
	edit, err := Decode(nil, 0, 0)
	if err != nil || !reflect.DeepEqual(edit, Edit{}) {
		t.Fatalf("empty zero-cap record = %#v, %v", edit, err)
	}
	if edit, err = Decode(nil, math.MinInt, 0); err != ErrInvalidEntryLimit || !reflect.DeepEqual(edit, Edit{}) {
		t.Fatalf("negative cap = %#v, %v", edit, err)
	}

	one := appendNumber(nil, storageleveldbversioneditentry.TagLogNumber, 7)
	if edit, err = Decode(one, 0, math.MaxUint32); err != ErrTooManyEntries || !reflect.DeepEqual(edit, Edit{}) {
		t.Fatalf("zero cap nonempty = %#v, %v", edit, err)
	}
	if edit, err = Decode(one, math.MaxInt, math.MaxUint32); err != nil || !edit.LogNumber.Present || edit.LogNumber.Value != 7 {
		t.Fatalf("max-int cap = %#v, %v", edit, err)
	}
}

func TestDecodeSingletonPresenceAndLastAppearanceWins(t *testing.T) {
	input := []byte{}
	input = appendField(input, storageleveldbversioneditentry.TagComparator, []byte("old"))
	input = appendNumber(input, storageleveldbversioneditentry.TagLogNumber, math.MaxUint64)
	input = appendNumber(input, storageleveldbversioneditentry.TagPrevLogNumber, 5)
	input = appendNumber(input, storageleveldbversioneditentry.TagNextFileNumber, 6)
	input = appendNumber(input, storageleveldbversioneditentry.TagLastSequence, 7)
	input = appendField(input, storageleveldbversioneditentry.TagComparator, nil)
	input = appendNumber(input, storageleveldbversioneditentry.TagLogNumber, 0)
	input = appendNumber(input, storageleveldbversioneditentry.TagPrevLogNumber, 0)
	input = appendNumber(input, storageleveldbversioneditentry.TagNextFileNumber, 0)
	input = appendNumber(input, storageleveldbversioneditentry.TagLastSequence, 0)
	if limited, err := Decode(input, 9, 32); err != ErrTooManyEntries || !reflect.DeepEqual(limited, Edit{}) {
		t.Fatalf("duplicate declarations escaped cap: %#v, %v", limited, err)
	}

	edit, err := Decode(input, 10, 32)
	if err != nil {
		t.Fatal(err)
	}
	if !edit.Comparator.Present || edit.Comparator.Value == nil || len(edit.Comparator.Value) != 0 {
		t.Fatalf("empty comparator presence lost: %#v", edit.Comparator)
	}
	for name, value := range map[string]OptionalNumber{
		"log": edit.LogNumber, "previous log": edit.PrevLogNumber,
		"next file": edit.NextFileNumber, "last sequence": edit.LastSequence,
	} {
		if !value.Present || value.Value != 0 {
			t.Fatalf("%s presence/last-wins = %#v", name, value)
		}
	}
}

func TestDecodePreservesRepeatedWireOrderAndDeduplicatesDeletedPairs(t *testing.T) {
	input := []byte{}
	input = appendCompactPointer(input, 3, []byte("cp-a"))
	input = appendDeletedFile(input, 4, 91)
	input = appendNewFile(input, 5, 10, 11, []byte("s-a"), []byte("l-a"))
	input = appendCompactPointer(input, 1, []byte("cp-b"))
	input = appendDeletedFile(input, 2, 18)
	input = appendDeletedFile(input, 4, 91)
	input = appendNewFile(input, 0, 12, 13, []byte("s-b"), []byte("l-b"))
	input = appendDeletedFile(input, 2, 3)
	input = appendDeletedFile(input, 2, 18)

	edit, err := Decode(input, 9, 64)
	if err != nil {
		t.Fatal(err)
	}
	wantCompacts := []CompactPointer{{Level: 3, Key: []byte("cp-a")}, {Level: 1, Key: []byte("cp-b")}}
	wantDeleted := []DeletedFile{{Level: 2, Number: 3}, {Level: 2, Number: 18}, {Level: 4, Number: 91}}
	wantNew := []NewFile{
		{Level: 5, Number: 10, FileSize: 11, Smallest: []byte("s-a"), Largest: []byte("l-a")},
		{Level: 0, Number: 12, FileSize: 13, Smallest: []byte("s-b"), Largest: []byte("l-b")},
	}
	if !reflect.DeepEqual(edit.CompactPointers, wantCompacts) || !reflect.DeepEqual(edit.DeletedFiles, wantDeleted) || !reflect.DeepEqual(edit.NewFiles, wantNew) {
		t.Fatalf("repeated fields = %#v", edit)
	}
}

func TestDecodeBoundsEachEntryAndReturnsZeroOnLateRefusal(t *testing.T) {
	first := appendNumber(nil, storageleveldbversioneditentry.TagLogNumber, 4)
	second := appendNumber(nil, storageleveldbversioneditentry.TagLastSequence, 8)
	input := append(bytes.Clone(first), second...)
	if edit, err := Decode(input, 1, 32); err != ErrTooManyEntries || !reflect.DeepEqual(edit, Edit{}) {
		t.Fatalf("entry cap not applied to second entry: %#v, %v", edit, err)
	}
	if edit, err := Decode(append(bytes.Clone(first), 0x80), 10, 32); err == nil || !reflect.DeepEqual(edit, Edit{}) {
		t.Fatalf("late malformed entry did not clear result: %#v, %v", edit, err)
	}

	bad := appendField(nil, storageleveldbversioneditentry.TagComparator, []byte("too-wide"))
	if edit, err := Decode(append(bytes.Clone(first), bad...), 10, 3); err == nil || !reflect.DeepEqual(edit, Edit{}) {
		t.Fatalf("late field refusal did not clear result: %#v, %v", edit, err)
	}
}

func TestDecodeDetachesEveryReturnedByteField(t *testing.T) {
	input := []byte{}
	input = appendField(input, storageleveldbversioneditentry.TagComparator, []byte("cmp"))
	input = appendCompactPointer(input, 1, []byte{0, 0xff})
	input = appendNewFile(input, 2, 3, 4, []byte("small"), []byte("large"))
	original := bytes.Clone(input)
	edit, err := Decode(input, 3, 32)
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(input, original) {
		t.Fatal("Decode modified input")
	}
	edit.Comparator.Value[0] ^= 1
	edit.CompactPointers[0].Key[0] ^= 1
	edit.NewFiles[0].Smallest[0] ^= 1
	edit.NewFiles[0].Largest[0] ^= 1
	if !bytes.Equal(input, original) {
		t.Fatal("returned fields alias input")
	}
}

func TestDecodeHasNoPartialOutputForUnknownAndEmptyKey(t *testing.T) {
	for _, input := range [][]byte{
		storageleveldbvarint.Append32(nil, 8),
		appendFieldBytes(storageleveldbvarint.Append32(storageleveldbvarint.Append32(nil, storageleveldbversioneditentry.TagCompactPointer), 0), nil),
	} {
		edit, err := Decode(input, 5, 32)
		if err == nil || !reflect.DeepEqual(edit, Edit{}) {
			t.Fatalf("invalid record = %#v, %v", edit, err)
		}
	}
}

func FuzzDecode(f *testing.F) {
	for _, seed := range [][]byte{
		{}, {1, 0}, {2, 1}, {5, 0, 1, 'k'}, {6, 1, 2},
		{7, 1, 2, 3, 1, 'a', 1, 'z'}, {8}, {9, 0},
		bytes.Repeat([]byte{0x80}, 7),
	} {
		f.Add(seed, 4, uint32(64))
	}
	f.Fuzz(func(t *testing.T, input []byte, maxEntries int, maxFieldBytes uint32) {
		before := bytes.Clone(input)
		edit, err := Decode(input, maxEntries, maxFieldBytes)
		if !bytes.Equal(before, input) {
			t.Fatal("Decode changed caller bytes")
		}
		if err != nil {
			if !reflect.DeepEqual(edit, Edit{}) {
				t.Fatalf("refusal returned partial edit: %#v, %v", edit, err)
			}
			return
		}
		count := len(edit.CompactPointers) + len(edit.DeletedFiles) + len(edit.NewFiles)
		if edit.Comparator.Present {
			count++
		}
		for _, optional := range []OptionalNumber{edit.LogNumber, edit.PrevLogNumber, edit.NextFileNumber, edit.LastSequence} {
			if optional.Present {
				count++
			}
		}
		if count > maxEntries {
			t.Fatalf("decoded declarations %d exceed cap %d", count, maxEntries)
		}
	})
}

func appendNumber(input []byte, tag uint32, number uint64) []byte {
	input = storageleveldbvarint.Append32(input, tag)
	return storageleveldbvarint.Append64(input, number)
}

func appendField(input []byte, tag uint32, value []byte) []byte {
	input = storageleveldbvarint.Append32(input, tag)
	return appendFieldBytes(input, value)
}

func appendFieldBytes(input, value []byte) []byte {
	input = storageleveldbvarint.Append32(input, uint32(len(value)))
	return append(input, value...)
}

func appendCompactPointer(input []byte, level uint32, key []byte) []byte {
	input = storageleveldbvarint.Append32(input, storageleveldbversioneditentry.TagCompactPointer)
	input = storageleveldbvarint.Append32(input, level)
	input = storageleveldbvarint.Append32(input, uint32(len(key)))
	return append(input, key...)
}

func appendDeletedFile(input []byte, level uint32, number uint64) []byte {
	input = storageleveldbvarint.Append32(input, storageleveldbversioneditentry.TagDeletedFile)
	input = storageleveldbvarint.Append32(input, level)
	return storageleveldbvarint.Append64(input, number)
}

func appendNewFile(input []byte, level uint32, number, fileSize uint64, smallest, largest []byte) []byte {
	input = storageleveldbvarint.Append32(input, storageleveldbversioneditentry.TagNewFile)
	input = storageleveldbvarint.Append32(input, level)
	input = storageleveldbvarint.Append64(input, number)
	input = storageleveldbvarint.Append64(input, fileSize)
	input = storageleveldbvarint.Append32(input, uint32(len(smallest)))
	input = append(input, smallest...)
	input = storageleveldbvarint.Append32(input, uint32(len(largest)))
	return append(input, largest...)
}
