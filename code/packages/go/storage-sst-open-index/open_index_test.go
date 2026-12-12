package storagesstopenindex

import (
	"bytes"
	"errors"
	"io"
	"os"
	"testing"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storagesstblockextent "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
	storagesstdataextents "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-data-extents"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
	storagessttabledirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-directory"
	storagessttablefooter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer"
	storagessttableindex "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index"
)

type readRecord struct {
	offset int64
	length int
}

type traceReader struct {
	data   []byte
	reads  []readRecord
	counts []int
	errors []error
}

func isZeroIndex(index Index) bool {
	return index.Directory == (storagessttabledirectory.Directory{}) && index.Entries == nil
}

func (reader *traceReader) ReadAt(destination []byte, offset int64) (int, error) {
	call := len(reader.reads)
	reader.reads = append(reader.reads, readRecord{offset: offset, length: len(destination)})
	if offset < 0 || offset > int64(len(reader.data)) {
		return 0, io.EOF
	}
	count := copy(destination, reader.data[offset:])
	var readErr error
	if call < len(reader.errors) {
		readErr = reader.errors[call]
	}
	if call < len(reader.counts) {
		count = reader.counts[call]
	}
	return count, readErr
}

func validEntries() []storagessttableindex.Entry {
	return []storagessttableindex.Entry{
		{Key: []byte("z"), Handle: storagesstblockhandle.Handle{Offset: 0, Size: 2}},
		{Key: []byte{0x00, 0xff}, Handle: storagesstblockhandle.Handle{Offset: 9, Size: 3}},
	}
}

func buildTable(t *testing.T, indexPayload []byte, metaOffset uint64) ([]byte, int64, int64) {
	t.Helper()
	indexFrame, err := storagesstblocktrailer.Encode(indexPayload)
	if err != nil {
		t.Fatal(err)
	}
	indexOffset := metaOffset + 5 // empty uncompressed metaindex block
	footer := storagessttablefooter.Footer{
		Metaindex: storagesstblockhandle.Handle{Offset: metaOffset, Size: 0},
		Index:     storagesstblockhandle.Handle{Offset: indexOffset, Size: uint64(len(indexPayload))},
	}
	encodedFooter, err := storagessttablefooter.Encode(footer)
	if err != nil {
		t.Fatal(err)
	}
	footerOffset := indexOffset + uint64(len(indexFrame))
	table := make([]byte, int(footerOffset)+storagessttablefooter.FooterSize)
	copy(table[indexOffset:], indexFrame)
	copy(table[footerOffset:], encodedFooter)
	return table, int64(indexOffset), int64(footerOffset)
}

func makeValidTable(t *testing.T, entries []storagessttableindex.Entry) ([]byte, int64, int64) {
	t.Helper()
	payload, err := storagessttableindex.Encode(entries)
	if err != nil {
		t.Fatal(err)
	}
	maxDataEnd := uint64(0)
	for _, entry := range entries {
		extent, err := storagesstblockextent.Resolve(entry.Handle, int64(^uint64(0)>>1))
		if err != nil {
			t.Fatal(err)
		}
		if uint64(extent.End) > maxDataEnd {
			maxDataEnd = uint64(extent.End)
		}
	}
	return buildTable(t, payload, maxDataEnd+1)
}

func TestOpenRealFileAndExactlyTwoReads(t *testing.T) {
	entries := validEntries()
	table, indexOffset, footerOffset := makeValidTable(t, entries)
	file, err := os.CreateTemp(t.TempDir(), "sst-index-*.sst")
	if err != nil {
		t.Fatal(err)
	}
	if _, err := file.Write(table); err != nil {
		t.Fatal(err)
	}
	got, err := Open(file, int64(len(table)))
	if err != nil {
		t.Fatal(err)
	}
	if len(got.Entries) != len(entries) || got.Directory.FooterOffset != footerOffset {
		t.Fatalf("Open() = %+v", got)
	}
	if got.Entries[0].Extent != (storagesstblockextent.Extent{Offset: 0, Length: 7, End: 7}) || got.Entries[1].Extent != (storagesstblockextent.Extent{Offset: 9, Length: 8, End: 17}) {
		t.Fatalf("entry extents = %+v, %+v", got.Entries[0].Extent, got.Entries[1].Extent)
	}
	if !bytes.Equal(got.Entries[0].Key, entries[0].Key) || !bytes.Equal(got.Entries[1].Key, entries[1].Key) {
		t.Fatalf("entry keys = %x, %x", got.Entries[0].Key, got.Entries[1].Key)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	if indexOffset >= footerOffset {
		t.Fatal("fixture index is not before footer")
	}
}

func TestOpenReadsFooterThenIndexWithoutReadingOtherBlocks(t *testing.T) {
	table, indexOffset, footerOffset := makeValidTable(t, validEntries())
	withHidden := append(append([]byte(nil), table...), bytes.Repeat([]byte{0xa7}, 128)...)
	reader := &traceReader{data: withHidden}
	got, err := Open(reader, int64(len(table)))
	if err != nil {
		t.Fatal(err)
	}
	if len(got.Entries) != 2 || len(reader.reads) != 2 {
		t.Fatalf("entries=%d reads=%+v", len(got.Entries), reader.reads)
	}
	want := []readRecord{{offset: footerOffset, length: storagessttablefooter.FooterSize}, {offset: indexOffset, length: int(footerOffset - indexOffset)}}
	if reader.reads[0] != want[0] || reader.reads[1] != want[1] {
		t.Fatalf("read trace = %+v; want %+v", reader.reads, want)
	}
}

func TestOpenEmptyIndexAndDetachedKeys(t *testing.T) {
	emptyPayload, err := storagessttableindex.Encode(nil)
	if err != nil {
		t.Fatal(err)
	}
	emptyTable, _, _ := buildTable(t, emptyPayload, 0)
	empty, err := Open(bytes.NewReader(emptyTable), int64(len(emptyTable)))
	if err != nil || len(empty.Entries) != 0 {
		t.Fatalf("empty index = %+v, %v", empty, err)
	}

	entries := validEntries()
	payload, err := storagessttableindex.Encode(entries)
	if err != nil {
		t.Fatal(err)
	}
	table, indexOffset, _ := buildTable(t, payload, 18)
	first, err := Open(bytes.NewReader(table), int64(len(table)))
	if err != nil {
		t.Fatal(err)
	}
	second, err := Open(bytes.NewReader(table), int64(len(table)))
	if err != nil {
		t.Fatal(err)
	}
	keyOffset := bytes.Index(payload, entries[0].Key)
	if keyOffset < 0 {
		t.Fatal("could not locate encoded separator key")
	}
	table[int(indexOffset)+keyOffset] = 'q'
	first.Entries[0].Key[0] = 'x'
	entries[0].Key[0] = 'y'
	if string(first.Entries[0].Key) != "x" || string(second.Entries[0].Key) != "z" {
		t.Fatal("independent Open results share key storage")
	}
}

func TestOpenPreflightAndSecondaryErrors(t *testing.T) {
	t.Run("nil reader", func(t *testing.T) {
		got, err := Open(nil, 100)
		if err != storageexactreadat.ErrNilReader || !isZeroIndex(got) {
			t.Fatalf("nil reader = %+v, %v", got, err)
		}
	})
	t.Run("short file", func(t *testing.T) {
		reader := &traceReader{data: make([]byte, 100)}
		got, err := Open(reader, 47)
		if err != storagessttabledirectory.ErrTableTooShort || !isZeroIndex(got) || len(reader.reads) != 0 {
			t.Fatalf("short file = %+v, %v, trace %+v", got, err, reader.reads)
		}
	})
	joined := errors.Join(io.EOF, errors.New("index device fault"))
	t.Run("short index with no error", func(t *testing.T) {
		table, _, _ := makeValidTable(t, validEntries())
		reader := &traceReader{data: table, counts: []int{48, 1}}
		got, err := Open(reader, int64(len(table)))
		if err != storageexactreadat.ErrShortRead || !isZeroIndex(got) || len(reader.reads) != 2 {
			t.Fatalf("short index = %+v, %v, trace %+v", got, err, reader.reads)
		}
	})
	t.Run("joined error on full index read", func(t *testing.T) {
		table, _, _ := makeValidTable(t, validEntries())
		reader := &traceReader{data: table, errors: []error{nil, joined}}
		got, err := Open(reader, int64(len(table)))
		if err != joined || !isZeroIndex(got) {
			t.Fatalf("joined error = %+v, %v", got, err)
		}
	})
}

func TestOpenPreservesFormatAndExtentErrors(t *testing.T) {
	cases := []struct {
		name    string
		payload []byte
		entries []storagessttableindex.Entry
		meta    uint64
		want    error
	}{
		{"malformed restart block", []byte{1, 2, 3}, nil, 0, storagesstrestartblock.ErrInvalidRestartTable},
		{"truncated block handle", []byte{0, 1, 1, 'k', 0x80, 0, 0, 0, 0, 1, 0, 0, 0}, nil, 0, storagesstblockhandle.ErrTruncated},
		{"data overlap", nil, []storagessttableindex.Entry{{Key: []byte("a"), Handle: storagesstblockhandle.Handle{Offset: 0, Size: 4}}, {Key: []byte("b"), Handle: storagesstblockhandle.Handle{Offset: 8, Size: 0}}}, 20, storagesstdataextents.ErrExtentOrder},
		{"data reversed", nil, []storagessttableindex.Entry{{Key: []byte("a"), Handle: storagesstblockhandle.Handle{Offset: 9, Size: 0}}, {Key: []byte("b"), Handle: storagesstblockhandle.Handle{Offset: 0, Size: 0}}}, 20, storagesstdataextents.ErrExtentOrder},
		{"data crosses metadata", nil, []storagessttableindex.Entry{{Key: []byte("a"), Handle: storagesstblockhandle.Handle{Offset: 0, Size: 0}}}, 4, storagesstblockextent.ErrOutsideRegion},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			payload := tc.payload
			meta := tc.meta
			if tc.entries != nil {
				var err error
				payload, err = storagessttableindex.Encode(tc.entries)
				if err != nil {
					t.Fatal(err)
				}
			}
			table, _, _ := buildTable(t, payload, meta)
			reader := &traceReader{data: table}
			got, err := Open(reader, int64(len(table)))
			if !errors.Is(err, tc.want) || !isZeroIndex(got) {
				t.Fatalf("Open() = %+v, %v; want errors.Is(_, %v) and zero", got, err, tc.want)
			}
			if len(reader.reads) != 2 {
				t.Fatalf("failure reads = %+v", reader.reads)
			}
		})
	}
	for _, mode := range []byte{0, 1} {
		t.Run([]string{"bad type", "bad checksum"}[mode], func(t *testing.T) {
			payload, _ := storagessttableindex.Encode(validEntries())
			table, indexOffset, footerOffset := buildTable(t, payload, 20)
			if mode == 0 {
				table[indexOffset+int64(len(payload))] = 1
			} else {
				table[footerOffset-1] ^= 1
			}
			reader := &traceReader{data: table}
			got, err := Open(reader, int64(len(table)))
			want := storagesstblocktrailer.ErrUnsupportedType
			if mode == 1 {
				want = storagesstblocktrailer.ErrChecksumMismatch
			}
			if !errors.Is(err, want) || !isZeroIndex(got) {
				t.Fatalf("Open() = %+v, %v; want %v", got, err, want)
			}
		})
	}
}

func TestOpenMaximumEntryCount(t *testing.T) {
	entries := make([]storagessttableindex.Entry, storagesstdataextents.MaxEntries)
	for i := range entries {
		entries[i] = storagessttableindex.Entry{Key: []byte{}, Handle: storagesstblockhandle.Handle{Offset: uint64(i * 5), Size: 0}}
	}
	table, _, _ := makeValidTable(t, entries)
	got, err := Open(bytes.NewReader(table), int64(len(table)))
	if err != nil || len(got.Entries) != storagesstdataextents.MaxEntries {
		t.Fatalf("maximum index returned %d entries, %v", len(got.Entries), err)
	}
}

func FuzzOpenNeverReturnsPartialIndex(f *testing.F) {
	f.Add([]byte{0, 0, 0, 0, 1, 0, 0, 0}, int64(64))
	f.Add([]byte{}, int64(-1))
	f.Fuzz(func(t *testing.T, data []byte, fileSize int64) {
		if len(data) > 4096 {
			data = data[:4096]
		}
		got, err := Open(bytes.NewReader(data), fileSize)
		if err != nil && !isZeroIndex(got) {
			t.Fatalf("error returned partial index %+v", got)
		}
	})
}
