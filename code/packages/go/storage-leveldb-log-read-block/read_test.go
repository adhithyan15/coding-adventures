package storageleveldblogreadblock

import (
	"bytes"
	"encoding/binary"
	"errors"
	"io"
	"math"
	"os"
	"sync"
	"testing"

	storagecrc32c "github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c"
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

func TestOpenForReplayKeepsRawTypeAndContinuesThroughOneCheckedRead(t *testing.T) {
	raw := referenceRawFrame(255, []byte("unknown"))
	known := referenceFrame(storageleveldblogfragment.Full, []byte("known"))
	image := append(append([]byte(nil), raw...), known...)
	reader := &scriptedReader{image: image, count: -2}
	cursor, err := OpenForReplay(reader, int64(len(image)), 0)
	if err != nil || len(reader.calls) != 1 || reader.calls[0] != (readCall{offset: 0, length: len(image)}) {
		t.Fatalf("replay open=(%+v,%v), calls=%v", cursor, err, reader.calls)
	}
	first, ok, err := cursor.Next()
	if err != nil || !ok || first.Offset != 0 || first.Fragment.Type != 255 || !bytes.Equal(first.Fragment.Payload, []byte("unknown")) {
		t.Fatalf("raw frame=(%+v,%v,%v)", first, ok, err)
	}
	second, ok, err := cursor.Next()
	if err != nil || !ok || second.Offset != int64(len(raw)) || second.Fragment.Type != storageleveldblogfragment.Full || !bytes.Equal(second.Fragment.Payload, []byte("known")) {
		t.Fatalf("following frame=(%+v,%v,%v)", second, ok, err)
	}
	if item, ok, err := cursor.Next(); item.Offset != 0 || ok || err != nil {
		t.Fatalf("replay exhausted=(%+v,%v,%v)", item, ok, err)
	}

	strictReader := &scriptedReader{image: image, count: -2}
	strict, err := Open(strictReader, int64(len(image)), 0)
	if err != nil || len(strictReader.calls) != 1 {
		t.Fatalf("strict open=(%+v,%v), calls=%v", strict, err, strictReader.calls)
	}
	if item, ok, err := strict.Next(); item.Offset != 0 || ok || err != storageleveldblogfragment.ErrInvalidType {
		t.Fatalf("strict raw frame=(%+v,%v,%v)", item, ok, err)
	}
}

func TestOpenForReplayUsesReplayCursorForNonzeroFullBlockTrailer(t *testing.T) {
	const trailer = 3
	payload := bytes.Repeat([]byte{0x5a}, storageleveldblogfragment.BlockBytes-storageleveldblogfragment.HeaderBytes-trailer)
	frame := referenceRawFrame(255, payload)
	image := append(frame, 1, 2, 3)
	reader := &scriptedReader{image: image, count: -2}
	cursor, err := OpenForReplay(reader, int64(len(image)), 0)
	if err != nil || len(reader.calls) != 1 || reader.calls[0] != (readCall{offset: 0, length: storageleveldblogfragment.BlockBytes}) {
		t.Fatalf("replay open=(%+v,%v), calls=%v", cursor, err, reader.calls)
	}
	item, ok, err := cursor.Next()
	if err != nil || !ok || item.Fragment.Type != 255 || !bytes.Equal(item.Fragment.Payload, payload) {
		t.Fatalf("replay frame=(%+v,%v,%v)", item, ok, err)
	}
	if item, ok, err := cursor.Next(); item.Offset != 0 || ok || err != nil || cursor.Offset() != storageleveldblogfragment.BlockBytes {
		t.Fatalf("replay trailer=(%+v,%v,%v), offset=%d", item, ok, err, cursor.Offset())
	}

	strictReader := &scriptedReader{image: image, count: -2}
	strict, err := Open(strictReader, int64(len(image)), 0)
	if err != nil {
		t.Fatal(err)
	}
	if item, ok, err := strict.Next(); item.Offset != 0 || ok || err != storageleveldblogfragment.ErrInvalidType {
		t.Fatalf("strict raw type=(%+v,%v,%v)", item, ok, err)
	}
}

func TestOpenForReplayPreservesPreflightReadOwnershipAndEmptyEOF(t *testing.T) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	reader := &scriptedReader{count: -2}
	for _, tc := range []struct {
		name  string
		read  io.ReaderAt
		size  int64
		start int64
		want  error
	}{
		{"nil", nil, -1, -1, storageexactreadat.ErrNilReader},
		{"negative-size", reader, -1, -1, ErrNegativeFileSize},
		{"invalid-start", reader, 1, -1, storageleveldblogblockcursor.ErrInvalidBlockStart},
		{"past-eof", reader, block - 1, block, ErrBlockPastEOF},
	} {
		t.Run(tc.name, func(t *testing.T) {
			cursor, err := OpenForReplay(tc.read, tc.size, tc.start)
			if cursor.Offset() != 0 || err != tc.want || len(reader.calls) != 0 {
				t.Fatalf("OpenForReplay=(%d,%v), calls=%v, want %v", cursor.Offset(), err, reader.calls, tc.want)
			}
		})
	}
	cursor, err := OpenForReplay(reader, block, block)
	if err != nil || cursor.Offset() != block || len(reader.calls) != 0 {
		t.Fatalf("empty replay EOF=(%d,%v), calls=%v", cursor.Offset(), err, reader.calls)
	}

	frame := referenceRawFrame(250, []byte("detached"))
	ownedReader := &scriptedReader{image: frame, count: -2}
	owned, err := OpenForReplay(ownedReader, int64(len(frame)), 0)
	if err != nil {
		t.Fatal(err)
	}
	clear(frame)
	item, ok, err := owned.Next()
	if err != nil || !ok || item.Fragment.Type != 250 || !bytes.Equal(item.Fragment.Payload, []byte("detached")) {
		t.Fatalf("detached replay=(%+v,%v,%v)", item, ok, err)
	}
}

func TestOpenForReplayForwardsExactReadFailures(t *testing.T) {
	joined := errors.Join(io.EOF, errDevice)
	for _, outcome := range []struct {
		name  string
		count int
		err   error
		want  error
	}{
		{"short-nil", 2, nil, storageexactreadat.ErrShortRead},
		{"partial-device", 2, errDevice, errDevice},
		{"full-device", storageleveldblogfragment.HeaderBytes, errDevice, errDevice},
		{"exact-eof", storageleveldblogfragment.HeaderBytes, io.EOF, nil},
		{"joined-eof-device", storageleveldblogfragment.HeaderBytes, joined, joined},
	} {
		t.Run(outcome.name, func(t *testing.T) {
			reader := &scriptedReader{count: outcome.count, readError: outcome.err, fillBefore: true}
			cursor, err := OpenForReplay(reader, storageleveldblogfragment.HeaderBytes, 0)
			if len(reader.calls) != 1 || reader.calls[0] != (readCall{offset: 0, length: storageleveldblogfragment.HeaderBytes}) {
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
		})
	}
}

func FuzzOpenReplayBlock(f *testing.F) {
	f.Add(uint16(0), uint16(1), []byte{0, 0, 0, 0, 0, 0, 0})
	f.Add(uint16(1), uint16(0), []byte{})
	f.Add(uint16(2), uint16(storageleveldblogfragment.BlockBytes), make([]byte, storageleveldblogfragment.BlockBytes))
	f.Fuzz(func(t *testing.T, rawStart, rawSize uint16, image []byte) {
		if len(image) > storageleveldblogfragment.BlockBytes*2 {
			t.Skip()
		}
		start := int64(rawStart) * storageleveldblogfragment.BlockBytes
		fileSize := int64(rawSize) * storageleveldblogfragment.BlockBytes
		reader := &scriptedReader{image: image, count: -2}
		cursor, err := OpenForReplay(reader, fileSize, start)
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

func referenceRawFrame(rawType byte, payload []byte) []byte {
	frame := make([]byte, storageleveldblogfragment.HeaderBytes+len(payload))
	binary.LittleEndian.PutUint16(frame[4:6], uint16(len(payload)))
	frame[6] = rawType
	copy(frame[storageleveldblogfragment.HeaderBytes:], payload)
	binary.LittleEndian.PutUint32(frame[:4], storagecrc32c.Mask(storagecrc32c.Checksum(frame[6:])))
	return frame
}

func referenceFrame(typ storageleveldblogfragment.Type, payload []byte) []byte {
	frame, err := storageleveldblogfragment.Encode(0, typ, payload)
	if err != nil {
		panic(err)
	}
	return frame
}

var _ io.ReaderAt = (*scriptedReader)(nil)
