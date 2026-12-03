package storagesstopendirectory

import (
	"bytes"
	"errors"
	"io"
	"math"
	"os"
	"testing"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storagesstblockextent "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagessttabledirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-directory"
	storagessttablefooter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer"
)

type tracedReader struct {
	data   []byte
	calls  int
	offset int64
	size   int
	count  *int
	err    error
}

func (r *tracedReader) ReadAt(destination []byte, offset int64) (int, error) {
	r.calls++
	r.offset = offset
	r.size = len(destination)
	if offset < 0 || offset > int64(len(r.data)) {
		return 0, io.EOF
	}
	count := copy(destination, r.data[offset:])
	if r.count != nil {
		count = *r.count
	}
	return count, r.err
}

func validFooter() storagessttablefooter.Footer {
	return storagessttablefooter.Footer{
		Metaindex: storagesstblockhandle.Handle{Offset: 3, Size: 2},
		Index:     storagesstblockhandle.Handle{Offset: 12, Size: 4},
	}
}

func makeTable(t *testing.T, footer storagessttablefooter.Footer, prefixBytes int) []byte {
	t.Helper()
	encoded, err := storagessttablefooter.Encode(footer)
	if err != nil {
		t.Fatal(err)
	}
	table := make([]byte, prefixBytes+storagessttablefooter.FooterSize)
	copy(table[prefixBytes:], encoded)
	return table
}

func TestOpenReadsOnlyTheExactFooterFromRealFile(t *testing.T) {
	const prefixBytes = 64
	table := makeTable(t, validFooter(), prefixBytes)
	file, err := os.CreateTemp(t.TempDir(), "sst-table-*.sst")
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
	want := storagessttabledirectory.Directory{
		FooterOffset: prefixBytes,
		Metaindex:    storagesstblockextent.Extent{Offset: 3, Length: 7, End: 10},
		Index:        storagesstblockextent.Extent{Offset: 12, Length: 9, End: 21},
	}
	if got != want {
		t.Fatalf("Open() = %+v; want %+v", got, want)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestOpenTracesOneTailReadAndAcceptsExactEOF(t *testing.T) {
	const prefixBytes = 52
	table := makeTable(t, validFooter(), prefixBytes)
	reader := &tracedReader{data: table, err: io.EOF}
	got, err := Open(reader, int64(len(table)))
	if err != nil {
		t.Fatalf("full EOF read: %v", err)
	}
	if got.FooterOffset != prefixBytes || reader.calls != 1 || reader.offset != prefixBytes || reader.size != storagessttablefooter.FooterSize {
		t.Fatalf("trace = calls:%d offset:%d size:%d result:%+v", reader.calls, reader.offset, reader.size, got)
	}
}

func TestOpenPreflightOrderAndReadFailures(t *testing.T) {
	t.Run("nil reader precedes too short", func(t *testing.T) {
		got, err := Open(nil, 1)
		if err != storageexactreadat.ErrNilReader || got != (storagessttabledirectory.Directory{}) {
			t.Fatalf("Open(nil,1) = %+v, %v", got, err)
		}
	})
	t.Run("too short performs no read", func(t *testing.T) {
		reader := &tracedReader{data: make([]byte, 100)}
		got, err := Open(reader, storagessttablefooter.FooterSize-1)
		if err != storagessttabledirectory.ErrTableTooShort || got != (storagessttabledirectory.Directory{}) || reader.calls != 0 {
			t.Fatalf("Open() = %+v, %v, calls %d", got, err, reader.calls)
		}
	})
	fault := errors.New("media fault")
	joined := errors.Join(io.EOF, fault)
	for _, tc := range []struct {
		name  string
		count int
		err   error
		want  error
	}{
		{"short without error", 47, nil, storageexactreadat.ErrShortRead},
		{"short EOF", 47, io.EOF, io.EOF},
		{"short fault", 47, fault, fault},
		{"full joined EOF and fault", 48, joined, joined},
	} {
		t.Run(tc.name, func(t *testing.T) {
			table := makeTable(t, validFooter(), 0)
			reader := &tracedReader{data: table, count: &tc.count, err: tc.err}
			got, err := Open(reader, int64(len(table)))
			if err != tc.want {
				t.Fatalf("error = %v, want exact %v", err, tc.want)
			}
			if got != (storagessttabledirectory.Directory{}) || reader.calls != 1 || reader.offset != 0 || reader.size != 48 {
				t.Fatalf("failure = %+v, %v, trace calls:%d offset:%d size:%d", got, err, reader.calls, reader.offset, reader.size)
			}
		})
	}
}

func TestOpenPreservesFooterAndDirectoryErrors(t *testing.T) {
	for _, tc := range []struct {
		name   string
		alter  func([]byte)
		footer storagessttablefooter.Footer
		want   error
	}{
		{"bad magic", func(raw []byte) { raw[47] ^= 1 }, validFooter(), storagessttablefooter.ErrInvalidMagic},
		{"nonzero padding", func(raw []byte) { raw[10] = 1 }, validFooter(), storagessttablefooter.ErrNonzeroPadding},
		{"overlapping blocks", nil, storagessttablefooter.Footer{Metaindex: storagesstblockhandle.Handle{Offset: 0, Size: 8}, Index: storagesstblockhandle.Handle{Offset: 9, Size: 0}}, storagessttabledirectory.ErrDirectoryOrder},
		{"unrepresentable handle", nil, storagessttablefooter.Footer{Metaindex: storagesstblockhandle.Handle{Offset: math.MaxUint64 - 1, Size: 0}, Index: storagesstblockhandle.Handle{Offset: 0, Size: 0}}, storagesstblockextent.ErrOutsideRegion},
	} {
		t.Run(tc.name, func(t *testing.T) {
			table := makeTable(t, tc.footer, 64)
			if tc.alter != nil {
				tc.alter(table[64:])
			}
			reader := &tracedReader{data: table}
			got, err := Open(reader, int64(len(table)))
			if !errors.Is(err, tc.want) || got != (storagessttabledirectory.Directory{}) {
				t.Fatalf("Open() = %+v, %v; want errors.Is(_, %v) and zero", got, err, tc.want)
			}
			if reader.calls != 1 || reader.offset != 64 || reader.size != 48 {
				t.Fatalf("trace = calls:%d offset:%d size:%d", reader.calls, reader.offset, reader.size)
			}
		})
	}
}

func FuzzOpenNeverReturnsPartialDirectory(f *testing.F) {
	f.Add(makeTableSeed(), int64(64+storagessttablefooter.FooterSize))
	f.Add([]byte{}, int64(0))
	f.Fuzz(func(t *testing.T, data []byte, fileSize int64) {
		if len(data) > 4096 {
			data = data[:4096]
		}
		reader := bytes.NewReader(data)
		got, err := Open(reader, fileSize)
		if err != nil && got != (storagessttabledirectory.Directory{}) {
			t.Fatalf("error returned partial directory %+v", got)
		}
	})
}

func makeTableSeed() []byte {
	encoded, _ := storagessttablefooter.Encode(validFooter())
	table := make([]byte, 64+len(encoded))
	copy(table[64:], encoded)
	return table
}
