package storagesstindexcoverage

import (
	"bytes"
	"errors"
	"io"
	"testing"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
	storagesstindexsearch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-index-search"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
	storagessttablefooter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer"
	storagessttableindex "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index"
)

type blockFixture struct {
	entries   []storagesstrestartblock.Entry
	separator []byte
}

type readEvent struct {
	offset int64
	size   int
}

type traceReader struct {
	data   []byte
	reads  []readEvent
	errAt  int
	fault  error
	counts map[int]int
}

func (reader *traceReader) ReadAt(destination []byte, offset int64) (int, error) {
	call := len(reader.reads)
	reader.reads = append(reader.reads, readEvent{offset: offset, size: len(destination)})
	if reader.errAt == call && reader.fault != nil {
		return 0, reader.fault
	}
	if offset < 0 || offset > int64(len(reader.data)) {
		return 0, io.EOF
	}
	count := copy(destination, reader.data[offset:])
	if requested, exists := reader.counts[call]; exists {
		count = requested
	}
	if count != len(destination) {
		return count, nil
	}
	return count, nil
}

func lexical(left, right []byte) (int, error) { return bytes.Compare(left, right), nil }

func makeTable(t *testing.T, fixtures []blockFixture) ([]byte, []readEvent) {
	t.Helper()
	var table []byte
	indexEntries := make([]storagessttableindex.Entry, len(fixtures))
	dataReads := make([]readEvent, 0, len(fixtures))
	for position, fixture := range fixtures {
		payload, err := storagesstrestartblock.Encode(fixture.entries, 2)
		if err != nil {
			t.Fatal(err)
		}
		frame, err := storagesstblocktrailer.Encode(payload)
		if err != nil {
			t.Fatal(err)
		}
		offset := uint64(len(table))
		table = append(table, frame...)
		dataReads = append(dataReads, readEvent{offset: int64(offset), size: len(frame)})
		indexEntries[position] = storagessttableindex.Entry{
			Key:    bytes.Clone(fixture.separator),
			Handle: storagesstblockhandle.Handle{Offset: offset, Size: uint64(len(payload))},
		}
	}
	metaOffset := uint64(len(table))
	emptyPayload, err := storagesstrestartblock.Encode(nil, 1)
	if err != nil {
		t.Fatal(err)
	}
	metaFrame, err := storagesstblocktrailer.Encode(emptyPayload)
	if err != nil {
		t.Fatal(err)
	}
	table = append(table, metaFrame...)
	indexPayload, err := storagessttableindex.Encode(indexEntries)
	if err != nil {
		t.Fatal(err)
	}
	indexFrame, err := storagesstblocktrailer.Encode(indexPayload)
	if err != nil {
		t.Fatal(err)
	}
	indexOffset := uint64(len(table))
	table = append(table, indexFrame...)
	footer, err := storagessttablefooter.Encode(storagessttablefooter.Footer{
		Metaindex: storagesstblockhandle.Handle{Offset: metaOffset, Size: uint64(len(emptyPayload))},
		Index:     storagesstblockhandle.Handle{Offset: indexOffset, Size: uint64(len(indexPayload))},
	})
	if err != nil {
		t.Fatal(err)
	}
	table = append(table, footer...)
	return table, dataReads
}

func checkedBlockEntries(keys ...string) []storagesstrestartblock.Entry {
	entries := make([]storagesstrestartblock.Entry, len(keys))
	for index, key := range keys {
		entries[index] = storagesstrestartblock.Entry{Key: []byte(key), Value: []byte{byte(index)}}
	}
	return entries
}

func runVerify(t *testing.T, fixtures []blockFixture, compare storagesstindexsearch.Comparator) (*traceReader, error) {
	t.Helper()
	data, _ := makeTable(t, fixtures)
	reader := &traceReader{data: data, errAt: -1}
	return reader, Verify(reader, int64(len(data)), compare)
}

func TestVerifyValidEndpointsAndOneReadPerDataBlock(t *testing.T) {
	fixtures := []blockFixture{
		{entries: checkedBlockEntries("a", "b"), separator: []byte("b")},
		{entries: checkedBlockEntries("d", "e"), separator: []byte("e")},
	}
	data, wantDataReads := makeTable(t, fixtures)
	reader := &traceReader{data: data, errAt: -1}
	if err := Verify(reader, int64(len(data)), lexical); err != nil {
		t.Fatal(err)
	}
	if len(reader.reads) != 2+len(fixtures) {
		t.Fatalf("reads=%+v, want two metadata reads and one per block", reader.reads)
	}
	for position, want := range wantDataReads {
		if got := reader.reads[position+2]; got != want {
			t.Fatalf("data read %d=%+v, want %+v", position, got, want)
		}
	}
}

func TestVerifyEmptyIndexAndNilComparatorDoNotReadData(t *testing.T) {
	empty, _ := makeTable(t, nil)
	reader := &traceReader{data: empty, errAt: -1}
	if err := Verify(reader, int64(len(empty)), lexical); err != nil || len(reader.reads) != 2 {
		t.Fatalf("empty Verify err=%v reads=%+v", err, reader.reads)
	}
	reader = &traceReader{data: empty, errAt: -1}
	if err := Verify(reader, int64(len(empty)), nil); err != storagesstindexsearch.ErrMissingComparator || len(reader.reads) != 0 {
		t.Fatalf("nil comparator err=%v reads=%+v", err, reader.reads)
	}
}

func TestVerifyExactFirstSeparatorRefusalsAndReadCutoff(t *testing.T) {
	cases := []struct {
		name     string
		fixtures []blockFixture
		want     error
		reads    int
	}{
		{
			name: "own separator before last key",
			fixtures: []blockFixture{
				{entries: checkedBlockEntries("a", "b"), separator: []byte("a")},
				{entries: checkedBlockEntries("d", "e"), separator: []byte("e")},
			},
			want: ErrSeparatorBeforeBlock, reads: 3,
		},
		{
			name: "previous separator reaches next first key",
			fixtures: []blockFixture{
				{entries: checkedBlockEntries("a", "b"), separator: []byte("d")},
				{entries: checkedBlockEntries("d", "e"), separator: []byte("e")},
			},
			want: ErrSeparatorCoversNextBlock, reads: 4,
		},
		{
			name: "own separator checked before previous coverage",
			fixtures: []blockFixture{
				{entries: checkedBlockEntries("a", "b"), separator: []byte("e")},
				{entries: checkedBlockEntries("d", "z"), separator: []byte("f")},
			},
			want: ErrSeparatorBeforeBlock, reads: 4,
		},
		{
			name: "empty indexed block",
			fixtures: []blockFixture{
				{entries: nil, separator: []byte("a")},
			},
			want: ErrEmptyIndexedBlock, reads: 3,
		},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			data, _ := makeTable(t, test.fixtures)
			reader := &traceReader{data: data, errAt: -1}
			err := Verify(reader, int64(len(data)), lexical)
			if err != test.want || len(reader.reads) != test.reads {
				t.Fatalf("Verify err=%v reads=%+v, want %v and %d reads", err, reader.reads, test.want, test.reads)
			}
		})
	}
}

func TestVerifyValidatesEverySeparatorBeforeDataAndPreservesErrors(t *testing.T) {
	t.Run("unordered index before data", func(t *testing.T) {
		fixtures := []blockFixture{
			{entries: checkedBlockEntries("a"), separator: []byte("z")},
			{entries: checkedBlockEntries("b"), separator: []byte("a")},
		}
		data, _ := makeTable(t, fixtures)
		reader := &traceReader{data: data, errAt: -1}
		if err := Verify(reader, int64(len(data)), lexical); err != storagesstindexsearch.ErrUnorderedKeys || len(reader.reads) != 2 {
			t.Fatalf("Verify err=%v reads=%+v", err, reader.reads)
		}
	})
	t.Run("comparator error unchanged", func(t *testing.T) {
		want := errors.New("comparator failed")
		compare := func(left, right []byte) (int, error) {
			if bytes.Equal(left, []byte("a")) && bytes.Equal(right, []byte("a")) {
				return 0, want
			}
			return bytes.Compare(left, right), nil
		}
		reader, err := runVerify(t, []blockFixture{{entries: checkedBlockEntries("a", "b"), separator: []byte("b")}}, compare)
		if err != want || len(reader.reads) != 3 {
			t.Fatalf("Verify err=%v reads=%+v", err, reader.reads)
		}
	})
	t.Run("read error unchanged", func(t *testing.T) {
		want := errors.New("data block fault")
		data, _ := makeTable(t, []blockFixture{{entries: checkedBlockEntries("a"), separator: []byte("a")}})
		reader := &traceReader{data: data, errAt: 2, fault: want}
		if err := Verify(reader, int64(len(data)), lexical); err != want || len(reader.reads) != 3 {
			t.Fatalf("Verify err=%v reads=%+v", err, reader.reads)
		}
	})
	t.Run("index read short before data", func(t *testing.T) {
		data, _ := makeTable(t, []blockFixture{{entries: checkedBlockEntries("a"), separator: []byte("a")}})
		reader := &traceReader{data: data, errAt: -1, counts: map[int]int{1: 1}}
		if err := Verify(reader, int64(len(data)), lexical); err != storageexactreadat.ErrShortRead || len(reader.reads) != 2 {
			t.Fatalf("Verify err=%v reads=%+v", err, reader.reads)
		}
	})
}

func FuzzOwnSeparator(f *testing.F) {
	for _, seed := range [][]byte{[]byte("b"), []byte("a"), []byte("z"), {}, {0, 0xff}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, separator []byte) {
		if len(separator) > 128 {
			t.Skip()
		}
		fixtures := []blockFixture{{entries: checkedBlockEntries("m"), separator: bytes.Clone(separator)}}
		_, err := runVerify(t, fixtures, lexical)
		if bytes.Compare([]byte("m"), separator) > 0 {
			if err != ErrSeparatorBeforeBlock {
				t.Fatalf("separator %x error=%v, want before-block", separator, err)
			}
		} else if err != nil {
			t.Fatalf("separator %x error=%v", separator, err)
		}
	})
}
