package storagesstopendatablock

import (
	"bytes"
	"errors"
	"io"
	"os"
	"testing"

	storagesstblockextent "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
)

type countingReader struct {
	data  []byte
	calls int
	off   int64
	size  int
	err   error
}

func (reader *countingReader) ReadAt(destination []byte, offset int64) (int, error) {
	reader.calls++
	reader.off = offset
	reader.size = len(destination)
	if reader.err != nil {
		return 0, reader.err
	}
	if offset < 0 || offset+int64(len(destination)) > int64(len(reader.data)) {
		return 0, io.EOF
	}
	return copy(destination, reader.data[offset:offset+int64(len(destination))]), nil
}

var errDevice = errors.New("injected read fault")

func makeFrame(t *testing.T, entries []storagesstrestartblock.Entry, interval int) []byte {
	t.Helper()
	payload, err := storagesstrestartblock.Encode(entries, interval)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := storagesstblocktrailer.Encode(payload)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func TestOpenRealFileAndIndependentCursors(t *testing.T) {
	entries := []storagesstrestartblock.Entry{
		{Key: []byte("alpha"), Value: []byte{0, 1}},
		{Key: []byte("alphabet"), Value: []byte("two")},
		{Key: []byte("z"), Value: []byte("last")},
	}
	payload, err := storagesstrestartblock.Encode(entries, 2)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := storagesstblocktrailer.Encode(payload)
	if err != nil {
		t.Fatal(err)
	}
	file, err := os.CreateTemp(t.TempDir(), "data-block-*.sst")
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	if n, err := file.WriteAt(frame, 23); err != nil || n != len(frame) {
		t.Fatalf("WriteAt = (%d,%v)", n, err)
	}
	opened, err := Open(file, storagesstblockhandle.Handle{Offset: 23, Size: uint64(len(payload))}, int64(23+len(frame)))
	if err != nil {
		t.Fatal(err)
	}
	for cursorIndex := 0; cursorIndex < 2; cursorIndex++ {
		cursor := opened.Cursor()
		for i, want := range entries {
			got, ok := cursor.Next()
			if !ok || !bytes.Equal(got.Key, want.Key) || !bytes.Equal(got.Value, want.Value) {
				t.Fatalf("cursor %d entry %d = %+v, %v", cursorIndex, i, got, ok)
			}
		}
		if _, ok := cursor.Next(); ok {
			t.Fatalf("cursor %d has an unexpected extra entry", cursorIndex)
		}
	}
}

func TestOpenCanonicalEmptyAndPopulatedIntervals(t *testing.T) {
	for _, tc := range []struct {
		name     string
		entries  []storagesstrestartblock.Entry
		interval int
	}{
		{"empty", nil, 1},
		{"single restart", []storagesstrestartblock.Entry{{Key: []byte("k"), Value: []byte("v")}}, 1},
		{"multiple intervals", []storagesstrestartblock.Entry{{Key: []byte("a")}, {Key: []byte("b")}, {Key: []byte("c")}}, 2},
	} {
		t.Run(tc.name, func(t *testing.T) {
			frame := makeFrame(t, tc.entries, tc.interval)
			reader := &countingReader{data: frame}
			opened, err := Open(reader, storagesstblockhandle.Handle{Offset: 0, Size: uint64(len(frame) - 5)}, int64(len(frame)))
			if err != nil {
				t.Fatal(err)
			}
			if reader.calls != 1 || reader.off != 0 || reader.size != len(frame) {
				t.Fatalf("read trace = calls %d, offset %d, size %d", reader.calls, reader.off, reader.size)
			}
			if opened.EntryCount() != len(tc.entries) {
				t.Fatalf("entry count = %d, want %d", opened.EntryCount(), len(tc.entries))
			}
		})
	}
}

func TestOpenRefusesRangeBeforeRead(t *testing.T) {
	reader := &countingReader{data: makeFrame(t, nil, 1)}
	for _, tc := range []struct {
		name   string
		handle storagesstblockhandle.Handle
		end    int64
		want   error
	}{
		{"negative region", storagesstblockhandle.Handle{Offset: 0, Size: 0}, -1, storagesstblockextent.ErrInvalidRegionEnd},
		{"outside region", storagesstblockhandle.Handle{Offset: 1, Size: 0}, 1, storagesstblockextent.ErrOutsideRegion},
		{"unset size", storagesstblockhandle.Handle{Offset: 0, Size: storagesstblockhandle.Unset}, 100, storagesstblockhandle.ErrUnsetField},
	} {
		t.Run(tc.name, func(t *testing.T) {
			before := reader.calls
			got, err := Open(reader, tc.handle, tc.end)
			if !errors.Is(err, tc.want) || got.EntryCount() != 0 {
				t.Fatalf("Open() = (%+v,%v), want zero and %v", got, err, tc.want)
			}
			if reader.calls != before {
				t.Fatalf("invalid extent reached device: calls %d -> %d", before, reader.calls)
			}
		})
	}
}

func TestOpenPreservesReadAndTrailerErrors(t *testing.T) {
	good := makeFrame(t, nil, 1)
	t.Run("typed read fault", func(t *testing.T) {
		reader := &countingReader{data: good, err: errDevice}
		got, err := Open(reader, storagesstblockhandle.Handle{Size: uint64(len(good) - 5)}, int64(len(good)))
		if err != errDevice || got.EntryCount() != 0 || reader.calls != 1 {
			t.Fatalf("Open() = (%+v,%v), calls %d", got, err, reader.calls)
		}
	})
	t.Run("bad checksum", func(t *testing.T) {
		bad := bytes.Clone(good)
		bad[len(bad)-1] ^= 1
		reader := &countingReader{data: bad}
		got, err := Open(reader, storagesstblockhandle.Handle{Size: uint64(len(bad) - 5)}, int64(len(bad)))
		if err != storagesstblocktrailer.ErrChecksumMismatch || got.EntryCount() != 0 || reader.calls != 1 {
			t.Fatalf("Open() = (%+v,%v), calls %d", got, err, reader.calls)
		}
	})
}

func TestOpenRejectsMalformedRestartPayloadAfterValidFrame(t *testing.T) {
	frame, err := storagesstblocktrailer.Encode([]byte{1, 2, 3})
	if err != nil {
		t.Fatal(err)
	}
	reader := &countingReader{data: frame}
	got, err := Open(reader, storagesstblockhandle.Handle{Offset: 0, Size: 3}, int64(len(frame)))
	if err == nil || got.EntryCount() != 0 || reader.calls != 1 {
		t.Fatalf("Open() = (%+v,%v), calls %d", got, err, reader.calls)
	}
}

func TestOpenDetachesFromReaderStorage(t *testing.T) {
	frame := makeFrame(t, []storagesstrestartblock.Entry{{Key: []byte("key"), Value: []byte("value")}}, 1)
	reader := &countingReader{data: bytes.Clone(frame)}
	opened, err := Open(reader, storagesstblockhandle.Handle{Offset: 0, Size: uint64(len(frame) - 5)}, int64(len(frame)))
	if err != nil {
		t.Fatal(err)
	}
	for i := range reader.data {
		reader.data[i] = 0xff
	}
	entry, ok := opened.Cursor().Next()
	if !ok || !bytes.Equal(entry.Key, []byte("key")) || !bytes.Equal(entry.Value, []byte("value")) {
		t.Fatalf("reader mutation changed opened block: %+v, %v", entry, ok)
	}
}

func FuzzOpen(F *testing.F) {
	F.Add([]byte("key"), []byte("value"), uint8(1))
	F.Add([]byte{}, []byte{}, uint8(2))
	F.Fuzz(func(t *testing.T, key, value []byte, rawInterval uint8) {
		if len(key) > 256 || len(value) > 256 {
			t.Skip()
		}
		interval := int(rawInterval%8) + 1
		entries := []storagesstrestartblock.Entry{{Key: key, Value: value}}
		frame := makeFrame(t, entries, interval)
		reader := &countingReader{data: frame}
		opened, err := Open(reader, storagesstblockhandle.Handle{Offset: 0, Size: uint64(len(frame) - 5)}, int64(len(frame)))
		if err != nil || opened.EntryCount() != 1 || reader.calls != 1 {
			t.Fatalf("Open() = count %d, %v, calls %d", opened.EntryCount(), err, reader.calls)
		}
	})
}
