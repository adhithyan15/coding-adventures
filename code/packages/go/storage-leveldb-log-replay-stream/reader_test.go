package storageleveldblogreplaystream

import (
	"bytes"
	"encoding/binary"
	"errors"
	"io"
	"testing"

	storagecrc32c "github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c"
	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogreadblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block"
	storageleveldblogreassembly "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly"
	storageleveldblogreplayrecords "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-records"
)

type readCall struct {
	offset int64
	length int
}

type traceReader struct {
	image      []byte
	calls      []readCall
	failOffset int64
	failCount  int
	failError  error
	fill       bool
}

func (reader *traceReader) ReadAt(destination []byte, offset int64) (int, error) {
	reader.calls = append(reader.calls, readCall{offset, len(destination)})
	if reader.failError != nil && offset == reader.failOffset {
		if reader.fill {
			for i := range destination {
				destination[i] = 0xee
			}
		}
		return reader.failCount, reader.failError
	}
	if offset < 0 || offset >= int64(len(reader.image)) {
		return 0, io.EOF
	}
	count := copy(destination, reader.image[int(offset):])
	if count < len(destination) {
		return count, io.EOF
	}
	return count, nil
}

var errDevice = errors.New("injected source failure")

func TestNewValidationAndZeroReader(t *testing.T) {
	if reader, err := New(nil, -1, -1, nil); reader.Offset() != 0 || err != storageexactreadat.ErrNilReader {
		t.Fatalf("nil reader precedence=(%d,%v)", reader.Offset(), err)
	}
	input := &traceReader{}
	if reader, err := New(input, -1, -1, nil); reader.Offset() != 0 || err != storageleveldblogreadblock.ErrNegativeFileSize || len(input.calls) != 0 {
		t.Fatalf("negative file size=(%d,%v), calls=%v", reader.Offset(), err, input.calls)
	}
	if reader, err := New(input, 0, -1, nil); reader.Offset() != 0 || err != storageleveldblogreassembly.ErrNegativeLimit || len(input.calls) != 0 {
		t.Fatalf("negative record limit=(%d,%v), calls=%v", reader.Offset(), err, input.calls)
	}
	var zero Reader
	if record, ok, err := zero.Next(); record.Offset != 0 || len(record.Bytes) != 0 || ok || err != nil || zero.Offset() != 0 {
		t.Fatalf("zero reader=(%+v,%v,%v), offset=%d", record, ok, err, zero.Offset())
	}
	reader, err := New(input, 0, 8, nil)
	if err != nil {
		t.Fatal(err)
	}
	if record, ok, err := reader.Next(); record.Offset != 0 || ok || err != nil || reader.Offset() != 0 || len(input.calls) != 0 {
		t.Fatalf("empty reader=(%+v,%v,%v), offset=%d calls=%v", record, ok, err, reader.Offset(), input.calls)
	}
}

func TestReplayRecordAndDropOrderingWithoutNextBlockRead(t *testing.T) {
	first := frame(storageleveldblogfragment.First, []byte("old"))
	full := frame(storageleveldblogfragment.Full, []byte("new record"))
	image := make([]byte, storageleveldblogfragment.BlockBytes*2)
	copy(image, append(append([]byte(nil), first...), full...))
	var reports []Report
	input := &traceReader{image: image}
	reader, err := New(input, int64(len(image)), 100, func(report Report) { reports = append(reports, report) })
	if err != nil {
		t.Fatal(err)
	}
	record, ok, err := reader.Next()
	if err != nil || !ok || record.Offset != int64(len(first)) || !bytes.Equal(record.Bytes, []byte("new record")) {
		t.Fatalf("Next=(%+v,%v,%v)", record, ok, err)
	}
	if len(reports) != 1 || reports[0] != (Report{Kind: LogicalDrop, Offset: int64(len(first)), Bytes: 3, Reason: storageleveldblogreplayrecords.PartialBeforeFull}) {
		t.Fatalf("reports=%+v", reports)
	}
	if len(input.calls) != 1 || input.calls[0] != (readCall{0, storageleveldblogfragment.BlockBytes}) || reader.Offset() != int64(len(first)+len(full)) {
		t.Fatalf("calls=%v offset=%d", input.calls, reader.Offset())
	}
}

func TestUnknownRawTypeContinuesWithinBlockAndOrphansReport(t *testing.T) {
	unknown := rawFrame(250, []byte("unknown"))
	middle := frame(storageleveldblogfragment.Middle, []byte("orphan"))
	full := frame(storageleveldblogfragment.Full, []byte("known"))
	image := append(append(append([]byte(nil), unknown...), middle...), full...)
	var reports []Report
	input := &traceReader{image: image}
	reader, err := New(input, int64(len(image)), 64, func(report Report) { reports = append(reports, report) })
	if err != nil {
		t.Fatal(err)
	}
	record, ok, err := reader.Next()
	if err != nil || !ok || record.Offset != int64(len(unknown)+len(middle)) || !bytes.Equal(record.Bytes, []byte("known")) {
		t.Fatalf("unknown/follower replay=(%+v,%v,%v)", record, ok, err)
	}
	want := []Report{
		{Kind: LogicalDrop, Offset: 0, Bytes: 7, Reason: storageleveldblogreplayrecords.UnknownType},
		{Kind: LogicalDrop, Offset: int64(len(unknown)), Bytes: 6, Reason: storageleveldblogreplayrecords.OrphanMiddle},
	}
	if len(reports) != len(want) {
		t.Fatalf("reports=%+v want=%+v", reports, want)
	}
	for i := range want {
		if reports[i] != want[i] {
			t.Fatalf("reports[%d]=%+v want=%+v", i, reports[i], want[i])
		}
	}
	if len(input.calls) != 1 {
		t.Fatalf("reads=%v", input.calls)
	}
}

func TestPhysicalChecksumReportsBeforePendingDropThenContinues(t *testing.T) {
	first := frame(storageleveldblogfragment.First, []byte("pending"))
	bad := frame(storageleveldblogfragment.Full, []byte("bad frame"))
	bad[0] ^= 1
	image := make([]byte, storageleveldblogfragment.BlockBytes+storageleveldblogfragment.HeaderBytes+4)
	copy(image, first)
	copy(image[len(first):], bad)
	good := frame(storageleveldblogfragment.Full, []byte("next"))
	copy(image[storageleveldblogfragment.BlockBytes:], good)
	var reports []Report
	input := &traceReader{image: image}
	reader, err := New(input, int64(len(image)), 100, func(report Report) { reports = append(reports, report) })
	if err != nil {
		t.Fatal(err)
	}
	record, ok, err := reader.Next()
	if err != nil || !ok || record.Offset != storageleveldblogfragment.BlockBytes || !bytes.Equal(record.Bytes, []byte("next")) {
		t.Fatalf("Next=(%+v,%v,%v)", record, ok, err)
	}
	faultOffset := int64(len(first))
	want := []Report{
		{Kind: PhysicalChecksum, Offset: faultOffset, Bytes: uint64(storageleveldblogfragment.BlockBytes) - uint64(len(first))},
		{Kind: LogicalDrop, Offset: faultOffset, Bytes: uint64(len("pending")), Reason: storageleveldblogreplayrecords.BadPhysicalRecord},
	}
	if len(reports) != len(want) {
		t.Fatalf("reports=%+v want=%+v", reports, want)
	}
	for i := range want {
		if reports[i] != want[i] {
			t.Fatalf("reports[%d]=%+v want=%+v", i, reports[i], want[i])
		}
	}
	if len(input.calls) != 2 || reader.Offset() != storageleveldblogfragment.BlockBytes+int64(len(good)) {
		t.Fatalf("calls=%v offset=%d", input.calls, reader.Offset())
	}
}

func TestZeroTypeSlotSkipsWithoutPhysicalReportButDropsPending(t *testing.T) {
	first := frame(storageleveldblogfragment.First, []byte("pending"))
	image := make([]byte, storageleveldblogfragment.BlockBytes*2)
	copy(image, first)
	good := frame(storageleveldblogfragment.Full, []byte("after"))
	copy(image[storageleveldblogfragment.BlockBytes:], good)
	var reports []Report
	input := &traceReader{image: image}
	reader, err := New(input, int64(len(image)), 100, func(report Report) { reports = append(reports, report) })
	if err != nil {
		t.Fatal(err)
	}
	record, ok, err := reader.Next()
	if err != nil || !ok || record.Offset != storageleveldblogfragment.BlockBytes || !bytes.Equal(record.Bytes, []byte("after")) {
		t.Fatalf("Next=(%+v,%v,%v)", record, ok, err)
	}
	want := Report{Kind: LogicalDrop, Offset: int64(len(first)), Bytes: uint64(len("pending")), Reason: storageleveldblogreplayrecords.BadPhysicalRecord}
	if len(reports) != 1 || reports[0] != want {
		t.Fatalf("reports=%+v want=%+v", reports, want)
	}
	if len(input.calls) != 2 {
		t.Fatalf("reads=%v", input.calls)
	}
}

func TestTornFinalRecordEndsQuietlyAtFileSize(t *testing.T) {
	first := frame(storageleveldblogfragment.First, []byte("pending"))
	image := append(first, 0xaa, 0xbb)
	var reports []Report
	input := &traceReader{image: image}
	reader, err := New(input, int64(len(image)), 100, func(report Report) { reports = append(reports, report) })
	if err != nil {
		t.Fatal(err)
	}
	if record, ok, err := reader.Next(); record.Offset != 0 || ok || err != nil || len(reports) != 0 || reader.Offset() != int64(len(image)) || len(input.calls) != 1 {
		t.Fatalf("torn EOF=(%+v,%v,%v), reports=%+v offset=%d calls=%v", record, ok, err, reports, reader.Offset(), input.calls)
	}
}

func TestSourceAndRecordLimitErrorsAreStickyAtAttempt(t *testing.T) {
	input := &traceReader{image: make([]byte, 100), failOffset: 0, failCount: 3, failError: errDevice, fill: true}
	reader, err := New(input, int64(len(input.image)), 100, nil)
	if err != nil {
		t.Fatal(err)
	}
	for range 2 {
		if record, ok, got := reader.Next(); record.Offset != 0 || ok || got != errDevice || reader.Offset() != 0 {
			t.Fatalf("source failure=(%+v,%v,%v), offset=%d", record, ok, got, reader.Offset())
		}
	}
	if len(input.calls) != 1 {
		t.Fatalf("sticky source calls=%v", input.calls)
	}

	tooLarge := frame(storageleveldblogfragment.Full, []byte("too large"))
	input = &traceReader{image: tooLarge}
	reader, err = New(input, int64(len(tooLarge)), 2, nil)
	if err != nil {
		t.Fatal(err)
	}
	for range 2 {
		if record, ok, got := reader.Next(); record.Offset != 0 || ok || got != storageleveldblogreassembly.ErrRecordTooLarge || reader.Offset() != 0 {
			t.Fatalf("size failure=(%+v,%v,%v), offset=%d", record, ok, got, reader.Offset())
		}
	}
	if len(input.calls) != 1 {
		t.Fatalf("sticky cap calls=%v", input.calls)
	}
}

func FuzzReplayStream(f *testing.F) {
	f.Add([]byte{}, uint8(8))
	f.Add(frame(storageleveldblogfragment.Full, []byte("seed")), uint8(8))
	f.Add(append(frame(storageleveldblogfragment.First, []byte("x")), 0xaa), uint8(8))
	f.Fuzz(func(t *testing.T, image []byte, limit uint8) {
		if len(image) > storageleveldblogfragment.BlockBytes*2 {
			t.Skip()
		}
		var reports []Report
		reader, err := New(&traceReader{image: image}, int64(len(image)), int(limit), func(report Report) { reports = append(reports, report) })
		if err != nil {
			t.Fatal(err)
		}
		for i := 0; i < 16; i++ {
			record, ok, err := reader.Next()
			if err != nil || !ok {
				break
			}
			if record.Offset < 0 || len(record.Bytes) > int(limit) {
				t.Fatalf("invalid record=%+v", record)
			}
		}
		_ = reports
	})
}

func frame(typ storageleveldblogfragment.Type, payload []byte) []byte {
	encoded, err := storageleveldblogfragment.Encode(0, typ, payload)
	if err != nil {
		panic(err)
	}
	return encoded
}

func rawFrame(typ byte, payload []byte) []byte {
	encoded := frame(storageleveldblogfragment.Full, payload)
	encoded[6] = typ
	binary.LittleEndian.PutUint32(encoded[:4], storagecrc32c.Mask(storagecrc32c.Checksum(encoded[6:])))
	return encoded
}

var _ io.ReaderAt = (*traceReader)(nil)
