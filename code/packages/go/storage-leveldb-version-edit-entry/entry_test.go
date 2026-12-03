package storageleveldbversioneditentry

import (
	"bytes"
	"math"
	"testing"

	storageleveldblengthprefixed "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed"
	storageleveldbvarint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint"
)

func TestReadEveryTagAndFieldShape(t *testing.T) {
	tests := []struct {
		name  string
		input []byte
		want  Entry
	}{
		{"comparator", appendField(TagComparator, []byte("bytewise")), Entry{Tag: TagComparator, Comparator: []byte("bytewise")}},
		{"empty comparator", appendField(TagComparator, nil), Entry{Tag: TagComparator, Comparator: []byte{}}},
		{"log number", appendNumber(TagLogNumber, math.MaxUint64), Entry{Tag: TagLogNumber, Number: math.MaxUint64}},
		{"next file", appendNumber(TagNextFileNumber, 0), Entry{Tag: TagNextFileNumber}},
		{"last sequence", appendNumber(TagLastSequence, 1<<56), Entry{Tag: TagLastSequence, Number: 1 << 56}},
		{"previous log", appendNumber(TagPrevLogNumber, math.MaxUint64), Entry{Tag: TagPrevLogNumber, Number: math.MaxUint64}},
		{"compact pointer", appendKeyEntry(TagCompactPointer, 6, []byte{0, 0xff, 0x80}), Entry{Tag: TagCompactPointer, Level: 6, Key: []byte{0, 0xff, 0x80}}},
		{"deleted file", appendLevelNumber(TagDeletedFile, 0, math.MaxUint64), Entry{Tag: TagDeletedFile, Number: math.MaxUint64}},
		{"new file", appendNewFile(6, math.MaxUint64, 0, []byte("small"), []byte{0, 0xff}), Entry{Tag: TagNewFile, Level: 6, Number: math.MaxUint64, Smallest: []byte("small"), Largest: []byte{0, 0xff}}},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			input := append(bytes.Clone(test.input), 0xaa, 0xbb)
			got, consumed, err := Read(input, 1024)
			if err != nil || consumed != len(test.input) {
				t.Fatalf("Read = %#v, %d, %v; want consumed %d", got, consumed, err, len(test.input))
			}
			if !equalEntry(got, test.want) {
				t.Fatalf("Read = %#v; want %#v", got, test.want)
			}
			if input[consumed] != 0xaa || input[consumed+1] != 0xbb {
				t.Fatal("reader consumed following entry bytes")
			}
		})
	}
}

func TestReadAcceptsNonMinimalTagAndWrappedTerminalBits(t *testing.T) {
	// The five-byte tag spells 9 non-minimally. Its fifth payload byte is zero.
	input := []byte{0x89, 0x80, 0x80, 0x80, 0x00, 0x81, 0x00, 0x7f}
	entry, consumed, err := Read(input, 16)
	if err != nil || entry.Tag != TagPrevLogNumber || entry.Number != 1 || consumed != 7 {
		t.Fatalf("compatible tag = %#v, %d, %v", entry, consumed, err)
	}
}

func TestReadRejectsUnknownIncludingRetiredTag(t *testing.T) {
	for _, tag := range []uint32{0, 8, 10, math.MaxUint32} {
		input := storageleveldbvarint.Append32(nil, tag)
		entry, consumed, err := Read(input, math.MaxUint32)
		if err != ErrUnknownTag || !equalEntry(entry, Entry{}) || consumed != 0 {
			t.Fatalf("tag %d = %#v, %d, %v", tag, entry, consumed, err)
		}
	}
}

func TestReadChecksLevelBeforeFollowingFields(t *testing.T) {
	for _, tag := range []uint32{TagCompactPointer, TagDeletedFile, TagNewFile} {
		input := storageleveldbvarint.Append32(nil, tag)
		input = storageleveldbvarint.Append32(input, MaxLevel+1)
		entry, consumed, err := Read(input, math.MaxUint32)
		if err != ErrInvalidLevel || !equalEntry(entry, Entry{}) || consumed != 0 {
			t.Fatalf("tag %d invalid level = %#v, %d, %v", tag, entry, consumed, err)
		}
	}
}

func TestReadRequiresNonemptyInternalKeysButAllowsEmptyComparator(t *testing.T) {
	for _, tag := range []uint32{TagCompactPointer, TagNewFile} {
		input := storageleveldbvarint.Append32(nil, tag)
		input = storageleveldbvarint.Append32(input, 0)
		if tag == TagNewFile {
			input = storageleveldbvarint.Append64(input, 1)
			input = storageleveldbvarint.Append64(input, 1)
		}
		input = appendFieldBytes(input, nil)
		entry, consumed, err := Read(input, 16)
		if err != ErrEmptyKey || !equalEntry(entry, Entry{}) || consumed != 0 {
			t.Fatalf("tag %d empty key = %#v, %d, %v", tag, entry, consumed, err)
		}
	}
	entry, consumed, err := Read(appendField(TagComparator, nil), 0)
	if err != nil || entry.Comparator == nil || len(entry.Comparator) != 0 || consumed != 2 {
		t.Fatalf("empty comparator = %#v, %d, %v", entry, consumed, err)
	}
}

func TestReadPreservesLowerErrorsAndFieldCapOrder(t *testing.T) {
	for _, test := range []struct {
		name  string
		input []byte
		limit uint32
		want  error
	}{
		{"truncated tag", []byte{0x80}, 8, storageleveldbvarint.ErrTruncated},
		{"wide tag", bytes.Repeat([]byte{0x80}, 5), 8, storageleveldbvarint.ErrTooLong},
		{"truncated number", []byte{2, 0x80}, 8, storageleveldbvarint.ErrTruncated},
		{"wide number", append([]byte{2}, bytes.Repeat([]byte{0x80}, 10)...), 8, storageleveldbvarint.ErrTooLong},
		{"field exceeds cap before absence", []byte{1, 10}, 9, storageleveldblengthprefixed.ErrFieldTooLarge},
		{"field within cap but short", []byte{1, 10}, 10, storageleveldblengthprefixed.ErrShortPayload},
	} {
		t.Run(test.name, func(t *testing.T) {
			entry, consumed, err := Read(test.input, test.limit)
			if err != test.want || !equalEntry(entry, Entry{}) || consumed != 0 {
				t.Fatalf("Read = %#v, %d, %v; want exact %v", entry, consumed, err, test.want)
			}
		})
	}
}

func TestEveryTruncatedPrefixReturnsZero(t *testing.T) {
	fixtures := [][]byte{
		appendNumber(TagLogNumber, 12345),
		appendKeyEntry(TagCompactPointer, 2, []byte("opaque")),
		appendLevelNumber(TagDeletedFile, 3, 99),
		appendNewFile(4, 10, 11, []byte("small"), []byte("large")),
	}
	for _, complete := range fixtures {
		for cut := 0; cut < len(complete); cut++ {
			entry, consumed, err := Read(complete[:cut], 1024)
			if err == nil || !equalEntry(entry, Entry{}) || consumed != 0 {
				t.Fatalf("prefix %x cut %d = %#v, %d, %v", complete, cut, entry, consumed, err)
			}
		}
	}
}

func TestReadReturnsExactCapacityBorrowsAndDoesNotAllocate(t *testing.T) {
	input := appendNewFile(2, 7, 8, []byte{0, 0xff, 0x80}, []byte("largest"))
	original := bytes.Clone(input)
	entry, consumed, err := Read(input, 1024)
	if err != nil || consumed != len(input) {
		t.Fatalf("Read = %#v, %d, %v", entry, consumed, err)
	}
	for name, field := range map[string][]byte{"smallest": entry.Smallest, "largest": entry.Largest} {
		if cap(field) != len(field) {
			t.Fatalf("%s capacity %d != length %d", name, cap(field), len(field))
		}
	}
	if !bytes.Equal(input, original) {
		t.Fatal("Read changed the input")
	}
	if len(entry.Smallest) == 0 {
		t.Fatal("missing smallest key")
	}
	keyOffset := bytes.Index(input, []byte{0, 0xff, 0x80})
	if keyOffset < 0 {
		t.Fatal("encoded smallest key not found")
	}
	entry.Smallest[0] ^= 1
	if input[keyOffset] != entry.Smallest[0] {
		t.Fatal("returned key does not borrow the input")
	}
	if input[len(input)-1] != original[len(original)-1] {
		t.Fatal("borrow changed a distinct following byte")
	}

	fixture := appendNewFile(2, 7, 8, []byte("small"), []byte("large"))
	if allocs := testing.AllocsPerRun(1000, func() {
		decoded, n, err := Read(fixture, 1024)
		if err != nil || n != len(fixture) || len(decoded.Smallest) == 0 {
			panic("unexpected decode")
		}
	}); allocs != 0 {
		t.Fatalf("Read allocated %v times per call", allocs)
	}
}

func TestReadLeavesBorrowedFieldsIndependentOfTrailingEntry(t *testing.T) {
	first := appendField(TagComparator, []byte("cmp"))
	second := appendNewFile(1, 2, 3, []byte("a"), []byte("z"))
	input := append(bytes.Clone(first), second...)
	entry, consumed, err := Read(input, 1024)
	if err != nil || consumed != len(first) || string(entry.Comparator) != "cmp" {
		t.Fatalf("first entry = %#v, %d, %v", entry, consumed, err)
	}
	input[consumed] ^= 0xff
	if string(entry.Comparator) != "cmp" {
		t.Fatal("borrow overlaps following entry")
	}
}

func FuzzRead(f *testing.F) {
	for _, seed := range [][]byte{
		{1, 0}, {2, 0}, {5, 0, 1}, {6, 1, 9},
		{7, 1, 2, 3, 1, 'a', 1, 'b'}, {8}, {9, 0},
		bytes.Repeat([]byte{0x80}, 8),
	} {
		f.Add(seed, uint32(64))
	}
	f.Fuzz(func(t *testing.T, input []byte, maxFieldBytes uint32) {
		before := bytes.Clone(input)
		entry, consumed, err := Read(input, maxFieldBytes)
		if !bytes.Equal(before, input) {
			t.Fatal("Read changed caller bytes")
		}
		if err != nil {
			if !equalEntry(entry, Entry{}) || consumed != 0 {
				t.Fatalf("refusal returned partial entry: %#v, %d, %v", entry, consumed, err)
			}
			return
		}
		if consumed <= 0 || consumed > len(input) {
			t.Fatalf("invalid consumed count %d for %d bytes", consumed, len(input))
		}
		for _, field := range [][]byte{entry.Comparator, entry.Key, entry.Smallest, entry.Largest} {
			if field != nil && cap(field) != len(field) {
				t.Fatalf("field capacity %d != length %d", cap(field), len(field))
			}
		}
	})
}

func appendNumber(tag uint32, number uint64) []byte {
	input := storageleveldbvarint.Append32(nil, tag)
	return storageleveldbvarint.Append64(input, number)
}

func appendKeyEntry(tag, level uint32, key []byte) []byte {
	input := storageleveldbvarint.Append32(nil, tag)
	input = storageleveldbvarint.Append32(input, level)
	return appendFieldBytes(input, key)
}

func appendLevelNumber(tag, level uint32, number uint64) []byte {
	input := storageleveldbvarint.Append32(nil, tag)
	input = storageleveldbvarint.Append32(input, level)
	return storageleveldbvarint.Append64(input, number)
}

func appendNewFile(level uint32, number, fileSize uint64, smallest, largest []byte) []byte {
	input := storageleveldbvarint.Append32(nil, TagNewFile)
	input = storageleveldbvarint.Append32(input, level)
	input = storageleveldbvarint.Append64(input, number)
	input = storageleveldbvarint.Append64(input, fileSize)
	input = appendFieldBytes(input, smallest)
	return appendFieldBytes(input, largest)
}

func appendField(tag uint32, field []byte) []byte {
	input := storageleveldbvarint.Append32(nil, tag)
	return appendFieldBytes(input, field)
}

func appendFieldBytes(input, field []byte) []byte {
	input = storageleveldbvarint.Append32(input, uint32(len(field)))
	return append(input, field...)
}

func equalEntry(left, right Entry) bool {
	return left.Tag == right.Tag && left.Level == right.Level && left.Number == right.Number &&
		left.FileSize == right.FileSize && bytes.Equal(left.Comparator, right.Comparator) &&
		bytes.Equal(left.Key, right.Key) && bytes.Equal(left.Smallest, right.Smallest) &&
		bytes.Equal(left.Largest, right.Largest)
}
