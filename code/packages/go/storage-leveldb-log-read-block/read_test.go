package storageleveldblogreadblock

import (
	"bytes"
	"errors"
	"io"
	"math"
	"os"
	"sync"
	"testing"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldblogblockcursor "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-block-cursor"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
)

type readCall struct {
	offset int64
	length int
}

type scriptedReader struct {
	image      []byte
	calls      []readCall
	count      int
	readError  error
	fillBefore bool
}

func (reader *scriptedReader) ReadAt(destination []byte, offset int64) (int, error) {
	reader.calls = append(reader.calls, readCall{offset: offset, length: len(destination)})
	if reader.fillBefore {
		for i := range destination {
			destination[i] = 0xee
		}
	}
	if reader.count != -2 {
		count := reader.count
		if count >= 0 && count <= len(destination) && offset >= 0 && offset+int64(count) <= int64(len(reader.image)) {
			copy(destination[:count], reader.image[int(offset):int(offset)+count])
		}
		return count, reader.readError
	}
	if offset >= int64(len(reader.image)) {
		return 0, io.EOF
	}
	count := copy(destination, reader.image[int(offset):])
	if count < len(destination) {
		return count, io.EOF
	}
	return count, nil
}

var errDevice = errors.New("device read failure")
var errTypedNil = errors.New("typed nil ReaderAt method")

type typedNilReader struct{}

func (*typedNilReader) ReadAt([]byte, int64) (int, error) { return 0, errTypedNil }

func TestOpenPreflightOrderAndExactEOF(t *testing.T) {
	if cursor, err := Open(nil, -1, -1); cursor.Offset() != 0 || err != storageexactreadat.ErrNilReader {
		t.Fatalf("nil precedence=(offset %d, err %v)", cursor.Offset(), err)
	}
	reader := &scriptedReader{count: -2}
	if cursor, err := Open(reader, -1, -1); cursor.Offset() != 0 || err != ErrNegativeFileSize || len(reader.calls) != 0 {
		t.Fatalf("negative size precedence=(%d,%v), calls=%d", cursor.Offset(), err, len(reader.calls))
	}
	if cursor, err := Open(reader, 0, -1); cursor.Offset() != 0 || err != storageleveldblogblockcursor.ErrInvalidBlockStart || len(reader.calls) != 0 {
		t.Fatalf("invalid start=(%d,%v), calls=%d", cursor.Offset(), err, len(reader.calls))
	}
	const block = int64(storageleveldblogfragment.BlockBytes)
	if cursor, err := Open(reader, block-1, block); cursor.Offset() != 0 || err != ErrBlockPastEOF || len(reader.calls) != 0 {
		t.Fatalf("past EOF=(%d,%v), calls=%d", cursor.Offset(), err, len(reader.calls))
	}
	for _, fileSize := range []int64{0, block} {
		cursor, err := Open(reader, fileSize, fileSize)
		if err != nil || cursor.Offset() != fileSize || len(reader.calls) != 0 {
			t.Fatalf("at EOF %d=(%d,%v), calls=%d", fileSize, cursor.Offset(), err, len(reader.calls))
		}
		if item, ok, err := cursor.Next(); item.Offset != 0 || ok || err != nil {
			t.Fatalf("empty cursor=%+v,%v,%v", item, ok, err)
		}
	}
	var typedNil *typedNilReader
	if cursor, err := Open(typedNil, -1, -1); cursor.Offset() != 0 || err != ErrNegativeFileSize {
		t.Fatalf("typed-nil negative-size precedence=(%d,%v)", cursor.Offset(), err)
	}
	if cursor, err := Open(typedNil, 1, 0); cursor.Offset() != 0 || err != errTypedNil {
		t.Fatalf("typed nil method result=(%d,%v)", cursor.Offset(), err)
	}
}

func TestOpenReadsOneByteFullBlockAndLateShortBlock(t *testing.T) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	lateFrame := referenceFrame(storageleveldblogfragment.Full, []byte("tail"))
	lateImage := append(make([]byte, block), lateFrame...)
	lateImage = append(lateImage, make([]byte, 4)...)
	for _, test := range []struct {
		name       string
		fileSize   int64
		blockStart int64
		image      []byte
		readCount  int
		readError  error
		wantCalls  int
		wantLen    int
	}{
		{"one-byte-full-eof", 1, 0, []byte{0xff}, 1, io.EOF, 1, 1},
		{"full-block", block, 0, make([]byte, block), -2, nil, 1, int(block)},
		{"caps-multi-block-file", 2 * block, 0, make([]byte, 2*block), -2, nil, 1, int(block)},
		{"late-short-block", block + 15, block, lateImage, -2, nil, 1, 15},
	} {
		t.Run(test.name, func(t *testing.T) {
			reader := &scriptedReader{image: test.image, count: test.readCount, readError: test.readError}
			cursor, err := Open(reader, test.fileSize, test.blockStart)
			if err != nil || cursor.Offset() != test.blockStart || len(reader.calls) != test.wantCalls {
				t.Fatalf("Open=(offset %d, err %v), calls=%v", cursor.Offset(), err, reader.calls)
			}
			if reader.calls[0].offset != test.blockStart || reader.calls[0].length != test.wantLen {
				t.Fatalf("read=%+v want offset=%d length=%d", reader.calls[0], test.blockStart, test.wantLen)
			}
			if test.name == "one-byte-full-eof" {
				if item, ok, err := cursor.Next(); item.Offset != 0 || ok || err != storageleveldblogblockcursor.ErrTruncatedHeader {
					t.Fatalf("partial cursor=(%+v,%v,%v)", item, ok, err)
				}
			}
			if test.name == "late-short-block" {
				item, ok, err := cursor.Next()
				if err != nil || !ok || item.Offset != block || item.Fragment.Type != storageleveldblogfragment.Full || !bytes.Equal(item.Fragment.Payload, []byte("tail")) {
					t.Fatalf("late frame=(%+v,%v,%v)", item, ok, err)
				}
				if item, ok, err := cursor.Next(); item.Offset != 0 || ok || err != storageleveldblogblockcursor.ErrTruncatedHeader {
					t.Fatalf("late short tail=(%+v,%v,%v)", item, ok, err)
				}
			}
		})
	}
}

func TestOpenForwardsEveryExactReaderOutcomeAndHidesFailedBytes(t *testing.T) {
	const requested = storageleveldblogfragment.BlockBytes
	joined := errors.Join(io.EOF, errDevice)
	for _, outcome := range []struct {
		name  string
		count int
		err   error
		want  error
	}{
		{"short-nil", requested - 1, nil, storageexactreadat.ErrShortRead},
		{"short-device", requested / 2, errDevice, errDevice},
		{"full-device", requested, errDevice, errDevice},
		{"negative-count", -1, nil, storageexactreadat.ErrInvalidReadSize},
		{"oversized-count", requested + 1, nil, storageexactreadat.ErrInvalidReadSize},
		{"exact-eof", requested, io.EOF, nil},
		{"joined-eof-device", requested, joined, joined},
	} {
		t.Run(outcome.name, func(t *testing.T) {
			reader := &scriptedReader{count: outcome.count, readError: outcome.err, fillBefore: true}
			cursor, err := Open(reader, requested, 0)
			if len(reader.calls) != 1 || reader.calls[0].offset != 0 || reader.calls[0].length != requested {
				t.Fatalf("calls=%v", reader.calls)
			}
			if outcome.want == nil {
				if err != nil || cursor.Offset() != 0 {
					t.Fatalf("accepted EOF=(%d,%v)", cursor.Offset(), err)
				}
				return
			}
			if cursor.Offset() != 0 || err != outcome.want {
				t.Fatalf("failure=(%d,%v), want exact %v", cursor.Offset(), err, outcome.want)
			}
			if item, ok, nextErr := cursor.Next(); item.Offset != 0 || ok || nextErr != nil {
				t.Fatalf("failed bytes leaked into cursor=(%+v,%v,%v)", item, ok, nextErr)
			}
		})
	}
}

func TestOpenRealFileAndConcurrentIndependentCursors(t *testing.T) {
	const blockBytes = storageleveldblogfragment.BlockBytes
	path := t.TempDir() + "/leveldb-log"
	file, err := os.Create(path)
	if err != nil {
		t.Fatal(err)
	}
	frame := referenceFrame(storageleveldblogfragment.Full, []byte("real block data"))
	image := make([]byte, blockBytes+len(frame)+5)
	copy(image[blockBytes:], frame)
	if _, err := file.WriteAt(image, 0); err != nil {
		file.Close()
		t.Fatal(err)
	}
	const readers = 32
	var wait sync.WaitGroup
	errorsSeen := make(chan error, readers)
	for range readers {
		wait.Add(1)
		go func() {
			defer wait.Done()
			cursor, err := Open(file, int64(len(image)), blockBytes)
			if err != nil {
				errorsSeen <- err
				return
			}
			item, ok, err := cursor.Next()
			if err != nil || !ok || item.Offset != blockBytes || !bytes.Equal(item.Fragment.Payload, []byte("real block data")) {
				errorsSeen <- errors.New("real file cursor mismatch")
			}
			if item, ok, err := cursor.Next(); item.Offset != 0 || ok || err != storageleveldblogblockcursor.ErrTruncatedHeader {
				errorsSeen <- errors.New("real file late-block tail mismatch")
			}
		}()
	}
	wait.Wait()
	close(errorsSeen)
	for err := range errorsSeen {
		t.Error(err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
}

func FuzzOpenBlock(f *testing.F) {
	f.Add(uint16(0), uint16(1), []byte{1})
	f.Add(uint16(1), uint16(0), []byte{})
	f.Add(uint16(2), uint16(storageleveldblogfragment.BlockBytes), make([]byte, storageleveldblogfragment.BlockBytes))
	f.Fuzz(func(t *testing.T, rawStart, rawSize uint16, image []byte) {
		if len(image) > storageleveldblogfragment.BlockBytes*2 {
			t.Skip()
		}
		start := int64(rawStart) * storageleveldblogfragment.BlockBytes
		fileSize := int64(rawSize) * storageleveldblogfragment.BlockBytes
		reader := &scriptedReader{image: image, count: -2}
		cursor, err := Open(reader, fileSize, start)
		if err != nil {
			if cursor.Offset() != 0 {
				t.Fatalf("refusal leaked cursor offset %d: %v", cursor.Offset(), err)
			}
			return
		}
		if cursor.Offset() != start {
			t.Fatalf("cursor start=%d want=%d", cursor.Offset(), start)
		}
	})
}

func TestOpenAtSignedFileCeilingUsesBoundedRequest(t *testing.T) {
	lastAligned := int64(math.MaxInt64) - int64(math.MaxInt64)%storageleveldblogfragment.BlockBytes
	remaining := math.MaxInt64 - lastAligned
	reader := &scriptedReader{count: int(remaining), readError: io.EOF}
	cursor, err := Open(reader, math.MaxInt64, lastAligned)
	if err != nil || cursor.Offset() != lastAligned || len(reader.calls) != 1 || reader.calls[0].length != int(remaining) {
		t.Fatalf("signed-ceiling Open=(offset %d, err %v), calls=%v", cursor.Offset(), err, reader.calls)
	}
}

func referenceFrame(typ storageleveldblogfragment.Type, payload []byte) []byte {
	frame, err := storageleveldblogfragment.Encode(0, typ, payload)
	if err != nil {
		panic(err)
	}
	return frame
}

var _ io.ReaderAt = (*scriptedReader)(nil)
