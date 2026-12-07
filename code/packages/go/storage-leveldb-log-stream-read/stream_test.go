package storageleveldblogstreamread

import (
	"bytes"
	"errors"
	"io"
	"math"
	"os"
	"sync"
	"testing"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogreadblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block"
	storageleveldblogreassembly "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly"
)

type readCall struct {
	offset int64
	length int
}

type traceReader struct {
	image         []byte
	calls         []readCall
	failCall      int
	failCount     int
	failError     error
	fillOnFailure bool
}

func (reader *traceReader) ReadAt(destination []byte, offset int64) (int, error) {
	reader.calls = append(reader.calls, readCall{offset: offset, length: len(destination)})
	if len(reader.calls) == reader.failCall {
		if reader.fillOnFailure {
			for index := range destination {
				destination[index] = 0xa5
			}
		}
		return reader.failCount, reader.failError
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

var errDevice = errors.New("stream device failure")

func TestNewValidationAndEmptyReaderAreLazy(t *testing.T) {
	if reader, err := New(nil, -1, -1); reader.Offset() != 0 || err != storageexactreadat.ErrNilReader {
		t.Fatalf("nil precedence=(%d,%v)", reader.Offset(), err)
	}
	trace := &traceReader{}
	if reader, err := New(trace, -1, -1); reader.Offset() != 0 || err != storageleveldblogreadblock.ErrNegativeFileSize {
		t.Fatalf("size precedence=(%d,%v)", reader.Offset(), err)
	}
	if reader, err := New(trace, 0, -1); reader.Offset() != 0 || err != storageleveldblogreassembly.ErrNegativeLimit {
		t.Fatalf("limit error=(%d,%v)", reader.Offset(), err)
	}
	reader, err := New(trace, 0, 0)
	if err != nil {
		t.Fatal(err)
	}
	for range 3 {
		if record, ok, err := reader.Next(); !isZeroRecord(record) || ok || err != nil || reader.Offset() != 0 {
			t.Fatalf("empty stream=(%+v,%v,%v), offset=%d", record, ok, err, reader.Offset())
		}
	}
	if len(trace.calls) != 0 {
		t.Fatalf("empty stream performed %d reads", len(trace.calls))
	}
}

func TestReturnsLogicalRecordsAtFirstPhysicalOffsets(t *testing.T) {
	var image []byte
	wants := []Record{
		{Offset: 0, Bytes: []byte("full")},
		{Offset: 11, Bytes: []byte("first-middle-last")},
		{Offset: 49, Bytes: []byte{}},
	}
	appendFrame := func(offset int64, typ storageleveldblogfragment.Type, payload []byte) {
		frame := mustFrame(t, offset%storageleveldblogfragment.BlockBytes, typ, payload)
		image = append(image, frame...)
	}
	appendFrame(0, storageleveldblogfragment.Full, []byte("full"))
	appendFrame(int64(len(image)), storageleveldblogfragment.First, []byte("first-"))
	appendFrame(int64(len(image)), storageleveldblogfragment.Middle, []byte("middle-"))
	appendFrame(int64(len(image)), storageleveldblogfragment.Last, []byte("last"))
	appendFrame(int64(len(image)), storageleveldblogfragment.Full, nil)
	reader, err := New(bytes.NewReader(image), int64(len(image)), 64)
	if err != nil {
		t.Fatal(err)
	}
	for index, want := range wants {
		record, ok, err := reader.Next()
		if err != nil || !ok || record.Offset != want.Offset || !bytes.Equal(record.Bytes, want.Bytes) {
			t.Fatalf("record %d=(%+v,%v,%v), want %+v", index, record, ok, err, want)
		}
		if index == 0 {
			record.Bytes[0] ^= 0xff
		}
		if len(want.Bytes) == 0 && record.Bytes == nil {
			t.Fatalf("empty record %d is nil", index)
		}
	}
	if record, ok, err := reader.Next(); !isZeroRecord(record) || ok || err != nil || reader.Offset() != int64(len(image)) {
		t.Fatalf("normal end=(%+v,%v,%v), offset=%d want=%d", record, ok, err, reader.Offset(), len(image))
	}
}

func TestDoesNotReadNextBlockBeforeReturningCompletedRecord(t *testing.T) {
	const block = storageleveldblogfragment.BlockBytes
	first := mustFrame(t, 0, storageleveldblogfragment.Full, bytes.Repeat([]byte{0x31}, storageleveldblogfragment.MaxPayloadBytes))
	second := mustFrame(t, 0, storageleveldblogfragment.Full, []byte("second"))
	image := append(bytes.Clone(first), second...)
	trace := &traceReader{image: image}
	reader, err := New(trace, int64(len(image)), block)
	if err != nil {
		t.Fatal(err)
	}
	record, ok, err := reader.Next()
	if err != nil || !ok || record.Offset != 0 || !bytes.Equal(record.Bytes, bytes.Repeat([]byte{0x31}, storageleveldblogfragment.MaxPayloadBytes)) {
		t.Fatalf("first record=(offset %d,len %d,%v,%v)", record.Offset, len(record.Bytes), ok, err)
	}
	if len(trace.calls) != 1 || trace.calls[0] != (readCall{offset: 0, length: block}) {
		t.Fatalf("first return prefetched: calls=%v", trace.calls)
	}
	secondRecord, ok, err := reader.Next()
	if err != nil || !ok || secondRecord.Offset != block || !bytes.Equal(secondRecord.Bytes, []byte("second")) || len(trace.calls) != 2 {
		t.Fatalf("second record=(%+v,%v,%v), reads=%v", secondRecord, ok, err, trace.calls)
	}
}

func TestEmptyFirstAtBlockEndAndCrossBlockAssembly(t *testing.T) {
	const block = storageleveldblogfragment.BlockBytes
	largeFull := mustFrame(t, 0, storageleveldblogfragment.Full, bytes.Repeat([]byte{0x21}, block-2*storageleveldblogfragment.HeaderBytes))
	emptyFirst := mustFrame(t, int64(len(largeFull)), storageleveldblogfragment.First, nil)
	if len(largeFull)+len(emptyFirst) != block {
		t.Fatalf("fixture first block length=%d", len(largeFull)+len(emptyFirst))
	}
	last := mustFrame(t, 0, storageleveldblogfragment.Last, nil)
	image := append(bytes.Clone(largeFull), emptyFirst...)
	image = append(image, last...)
	trace := &traceReader{image: image}
	reader, err := New(trace, int64(len(image)), block)
	if err != nil {
		t.Fatal(err)
	}
	first, ok, err := reader.Next()
	if err != nil || !ok || len(first.Bytes) != block-2*storageleveldblogfragment.HeaderBytes {
		t.Fatalf("large FULL=(len %d,%v,%v)", len(first.Bytes), ok, err)
	}
	if len(trace.calls) != 1 {
		t.Fatalf("completed FULL triggered %d reads", len(trace.calls))
	}
	empty, ok, err := reader.Next()
	if err != nil || !ok || empty.Offset != int64(block-storageleveldblogfragment.HeaderBytes) || empty.Bytes == nil || len(empty.Bytes) != 0 || len(trace.calls) != 2 {
		t.Fatalf("empty chain=(%+v,%v,%v), reads=%v", empty, ok, err, trace.calls)
	}

	firstFragment := mustFrame(t, 0, storageleveldblogfragment.First, bytes.Repeat([]byte{0x42}, storageleveldblogfragment.MaxPayloadBytes))
	middle := mustFrame(t, 0, storageleveldblogfragment.Middle, nil)
	last = mustFrame(t, int64(len(middle)), storageleveldblogfragment.Last, []byte("tail"))
	image = append(bytes.Clone(firstFragment), middle...)
	image = append(image, last...)
	trace = &traceReader{image: image}
	reader, err = New(trace, int64(len(image)), storageleveldblogfragment.BlockBytes*2)
	if err != nil {
		t.Fatal(err)
	}
	record, ok, err := reader.Next()
	want := append(bytes.Repeat([]byte{0x42}, storageleveldblogfragment.MaxPayloadBytes), []byte("tail")...)
	if err != nil || !ok || record.Offset != 0 || !bytes.Equal(record.Bytes, want) || len(trace.calls) != 2 {
		t.Fatalf("cross-block=(offset %d,len %d,%v,%v), reads=%v", record.Offset, len(record.Bytes), ok, err, trace.calls)
	}
}

func TestIncompleteRecordAndStickyPhysicalOrReassemblyErrors(t *testing.T) {
	frame := mustFrame(t, 0, storageleveldblogfragment.First, []byte("incomplete"))
	reader, err := New(bytes.NewReader(frame), int64(len(frame)), 100)
	if err != nil {
		t.Fatal(err)
	}
	for repeat := 0; repeat < 2; repeat++ {
		record, ok, err := reader.Next()
		if !isZeroRecord(record) || ok || err != ErrIncompleteRecord || reader.Offset() != int64(len(frame)) {
			t.Fatalf("incomplete repeat %d=(%+v,%v,%v), offset=%d", repeat, record, ok, err, reader.Offset())
		}
	}

	badCRC := mustFrame(t, 0, storageleveldblogfragment.Full, []byte("bad"))
	badCRC[0] ^= 1
	trace := &traceReader{image: badCRC}
	reader, err = New(trace, int64(len(badCRC)), 10)
	if err != nil {
		t.Fatal(err)
	}
	for repeat := 0; repeat < 2; repeat++ {
		record, ok, err := reader.Next()
		if !isZeroRecord(record) || ok || err != storageleveldblogfragment.ErrChecksumMismatch || reader.Offset() != 0 || len(trace.calls) != 1 {
			t.Fatalf("physical error repeat %d=(%+v,%v,%v), offset=%d calls=%d", repeat, record, ok, err, reader.Offset(), len(trace.calls))
		}
	}

	tooLarge := mustFrame(t, 0, storageleveldblogfragment.Full, []byte("record exceeds"))
	trace = &traceReader{image: tooLarge}
	reader, err = New(trace, int64(len(tooLarge)), 3)
	if err != nil {
		t.Fatal(err)
	}
	if record, ok, err := reader.Next(); !isZeroRecord(record) || ok || err != storageleveldblogreassembly.ErrRecordTooLarge || reader.Offset() != 0 {
		t.Fatalf("assembler error=(%+v,%v,%v), offset=%d", record, ok, err, reader.Offset())
	}
	if record, ok, err := reader.Next(); !isZeroRecord(record) || ok || err != storageleveldblogreassembly.ErrRecordTooLarge || len(trace.calls) != 1 {
		t.Fatalf("sticky assembler error=(%+v,%v,%v), reads=%d", record, ok, err, len(trace.calls))
	}

	first := mustFrame(t, 0, storageleveldblogfragment.Full, []byte("already returned"))
	bad := mustFrame(t, int64(len(first)), storageleveldblogfragment.Full, []byte("bad next frame"))
	bad[0] ^= 0x40
	trace = &traceReader{image: append(bytes.Clone(first), bad...)}
	reader, err = New(trace, int64(len(first)+len(bad)), 64)
	if err != nil {
		t.Fatal(err)
	}
	if record, ok, err := reader.Next(); err != nil || !ok || !bytes.Equal(record.Bytes, []byte("already returned")) {
		t.Fatalf("first frame before corruption=(%+v,%v,%v)", record, ok, err)
	}
	errorOffset := int64(len(first))
	if record, ok, err := reader.Next(); !isZeroRecord(record) || ok || err != storageleveldblogfragment.ErrChecksumMismatch || reader.Offset() != errorOffset {
		t.Fatalf("between-frame error=(%+v,%v,%v), offset=%d", record, ok, err, reader.Offset())
	}
}

func TestReadFailureOnNextBlockPreservesAttemptOffsetAndBytes(t *testing.T) {
	const block = storageleveldblogfragment.BlockBytes
	first := mustFrame(t, 0, storageleveldblogfragment.First, bytes.Repeat([]byte{0x73}, storageleveldblogfragment.MaxPayloadBytes))
	image := append(bytes.Clone(first), make([]byte, 12)...)
	trace := &traceReader{image: image, failCall: 2, failCount: 0, failError: errDevice, fillOnFailure: true}
	reader, err := New(trace, int64(block+12), block)
	if err != nil {
		t.Fatal(err)
	}
	for repeat := 0; repeat < 2; repeat++ {
		record, ok, err := reader.Next()
		if !isZeroRecord(record) || ok || err != errDevice || reader.Offset() != block || len(trace.calls) != 2 {
			t.Fatalf("read failure repeat %d=(%+v,%v,%v), offset=%d reads=%v", repeat, record, ok, err, reader.Offset(), trace.calls)
		}
	}
}

func TestReaderHandlesLargeSignedFileViewWithBoundedFirstRead(t *testing.T) {
	image := make([]byte, storageleveldblogfragment.BlockBytes)
	copy(image, mustFrame(t, 0, storageleveldblogfragment.Full, []byte("bounded")))
	trace := &traceReader{image: image}
	reader, err := New(trace, math.MaxInt64, 100)
	if err != nil {
		t.Fatal(err)
	}
	record, ok, err := reader.Next()
	if err != nil || !ok || !bytes.Equal(record.Bytes, []byte("bounded")) || len(trace.calls) != 1 || trace.calls[0].length != storageleveldblogfragment.BlockBytes {
		t.Fatalf("large-size read=(%+v,%v,%v), calls=%v", record, ok, err, trace.calls)
	}
}

func TestShortBackingViewUnderDeclaredSizeReturnsReadError(t *testing.T) {
	frame := mustFrame(t, 0, storageleveldblogfragment.Full, []byte("visible bytes"))
	trace := &traceReader{image: frame}
	reader, err := New(trace, int64(len(frame)+5), 64)
	if err != nil {
		t.Fatal(err)
	}
	record, ok, err := reader.Next()
	if !isZeroRecord(record) || ok || err != io.EOF || reader.Offset() != 0 || len(trace.calls) != 1 {
		t.Fatalf("short backing view=(%+v,%v,%v), offset=%d calls=%v", record, ok, err, reader.Offset(), trace.calls)
	}
}

func TestConcurrentReadersOverStableRealFile(t *testing.T) {
	const records = 32
	image := make([]byte, 0)
	wants := make([]Record, 0, records)
	for index := range records {
		payload := []byte{byte(index), byte(index >> 8), 'r'}
		frame := mustFrame(t, int64(len(image))%storageleveldblogfragment.BlockBytes, storageleveldblogfragment.Full, payload)
		wants = append(wants, Record{Offset: int64(len(image)), Bytes: payload})
		image = append(image, frame...)
	}
	path := t.TempDir() + "/log"
	if err := os.WriteFile(path, image, 0o600); err != nil {
		t.Fatal(err)
	}
	file, err := os.Open(path)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	var wait sync.WaitGroup
	errorsFound := make(chan error, records)
	for range records {
		wait.Add(1)
		go func() {
			defer wait.Done()
			reader, err := New(file, int64(len(image)), 8)
			if err != nil {
				errorsFound <- err
				return
			}
			for _, want := range wants {
				got, ok, err := reader.Next()
				if err != nil || !ok || got.Offset != want.Offset || !bytes.Equal(got.Bytes, want.Bytes) {
					errorsFound <- errors.New("concurrent stream record mismatch")
					return
				}
			}
			if got, ok, err := reader.Next(); !isZeroRecord(got) || ok || err != nil || reader.Offset() != int64(len(image)) {
				errorsFound <- errors.New("concurrent stream EOF mismatch")
			}
		}()
	}
	wait.Wait()
	close(errorsFound)
	for err := range errorsFound {
		t.Error(err)
	}
}

func FuzzStreamReader(f *testing.F) {
	f.Add([]byte(""), uint8(0))
	f.Add(mustFrameForSeed(storageleveldblogfragment.Full, []byte("seed")), uint8(8))
	f.Add(mustFrameForSeed(storageleveldblogfragment.First, []byte("pending")), uint8(32))
	f.Fuzz(func(t *testing.T, image []byte, rawLimit uint8) {
		if len(image) > 2*storageleveldblogfragment.BlockBytes {
			t.Skip()
		}
		limit := int(rawLimit)
		trace := &traceReader{image: image}
		reader, err := New(trace, int64(len(image)), limit)
		if err != nil {
			t.Fatal(err)
		}
		maxSteps := 2*storageleveldblogfragment.BlockBytes/storageleveldblogfragment.HeaderBytes + 4
		for step := 0; step < maxSteps; step++ {
			record, ok, nextErr := reader.Next()
			if nextErr != nil {
				if !isZeroRecord(record) {
					t.Fatalf("error leaked record %+v: %v", record, nextErr)
				}
				beforeReads := len(trace.calls)
				_, again, repeated := reader.Next()
				if again || repeated != nextErr || len(trace.calls) != beforeReads {
					t.Fatalf("sticky error changed: (%v,%v), calls=%d/%d", again, repeated, len(trace.calls), beforeReads)
				}
				return
			}
			if !ok {
				if !isZeroRecord(record) || reader.Offset() != int64(len(image)) {
					t.Fatalf("EOF record=%+v offset=%d size=%d", record, reader.Offset(), len(image))
				}
				return
			}
			if record.Offset < 0 || record.Offset > reader.Offset() || len(record.Bytes) > limit {
				t.Fatalf("invalid record %+v at cursor offset %d", record, reader.Offset())
			}
		}
		t.Fatal("stream reader exceeded bounded step count")
	})
}

func isZeroRecord(record Record) bool {
	return record.Offset == 0 && record.Bytes == nil
}

func mustFrame(t *testing.T, blockOffset int64, typ storageleveldblogfragment.Type, payload []byte) []byte {
	t.Helper()
	frame, err := storageleveldblogfragment.Encode(blockOffset, typ, payload)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func mustFrameForSeed(typ storageleveldblogfragment.Type, payload []byte) []byte {
	frame, err := storageleveldblogfragment.Encode(0, typ, payload)
	if err != nil {
		panic(err)
	}
	return frame
}

var _ io.ReaderAt = (*traceReader)(nil)
