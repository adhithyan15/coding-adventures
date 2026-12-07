package storageleveldblogreplaystream

import (
	"bytes"
	"encoding/binary"
	"errors"
	"io"
	"math"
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
	if end, ok := zero.LastRecordEnd(); end != 0 || ok {
		t.Fatalf("zero reader last end=(%d,%t)", end, ok)
	}
	var nilReader *Reader
	if end, ok := nilReader.LastRecordEnd(); end != 0 || ok {
		t.Fatalf("nil reader last end=(%d,%t)", end, ok)
	}
	reader, err := New(input, 0, 8, nil)
	if err != nil {
		t.Fatal(err)
	}
	if record, ok, err := reader.Next(); record.Offset != 0 || ok || err != nil || reader.Offset() != 0 || len(input.calls) != 0 {
		t.Fatalf("empty reader=(%+v,%v,%v), offset=%d calls=%v", record, ok, err, reader.Offset(), input.calls)
	}
	if end, ok := reader.LastRecordEnd(); end != 0 || ok {
		t.Fatalf("empty reader last end=(%d,%t)", end, ok)
	}
}

func TestLastRecordEndTracksOnlySuccessfullyDeliveredRecords(t *testing.T) {
	first := frame(storageleveldblogfragment.Full, nil)
	second := frame(storageleveldblogfragment.Full, []byte("next"))
	image := append(append([]byte(nil), first...), second...)
	input := &traceReader{image: image}
	reader, err := New(input, int64(len(image)), 64, nil)
	if err != nil {
		t.Fatal(err)
	}
	if end, ok := reader.LastRecordEnd(); end != 0 || ok {
		t.Fatalf("initial end=(%d,%t)", end, ok)
	}
	for index, want := range []struct {
		start int64
		end   int64
		value []byte
	}{{0, int64(len(first)), nil}, {int64(len(first)), int64(len(image)), []byte("next")}} {
		record, ok, err := reader.Next()
		if err != nil || !ok || record.Offset != want.start || !bytes.Equal(record.Bytes, want.value) {
			t.Fatalf("record %d=(%+v,%t,%v)", index, record, ok, err)
		}
		if end, ok := reader.LastRecordEnd(); !ok || end != want.end || end != reader.Offset() {
			t.Fatalf("record %d end=(%d,%t), reader offset=%d want=%d", index, end, ok, reader.Offset(), want.end)
		}
	}
	if record, ok, err := reader.Next(); record.Offset != 0 || ok || err != nil {
		t.Fatalf("EOF=(%+v,%t,%v)", record, ok, err)
	}
	if end, ok := reader.LastRecordEnd(); !ok || end != int64(len(image)) {
		t.Fatalf("EOF replaced last record end: (%d,%t)", end, ok)
	}
}

func TestLastRecordEndUsesLastFragmentEndAndSurvivesDropsAndFailures(t *testing.T) {
	const block = storageleveldblogfragment.BlockBytes
	first := frame(storageleveldblogfragment.Full, []byte("before"))
	left := bytes.Repeat([]byte{'l'}, block-len(first)-storageleveldblogfragment.HeaderBytes)
	pending := frame(storageleveldblogfragment.First, left)
	last := frame(storageleveldblogfragment.Last, []byte("right"))
	unknown := rawFrame(250, []byte("drop"))
	image := make([]byte, block+len(last)+len(unknown))
	copy(image, first)
	copy(image[len(first):], pending)
	copy(image[block:], append(append([]byte(nil), last...), unknown...))
	input := &traceReader{image: image}
	reader, err := New(input, int64(len(image)), block, nil)
	if err != nil {
		t.Fatal(err)
	}
	initialRecord, ok, err := reader.Next()
	if err != nil || !ok || initialRecord.Offset != 0 || !bytes.Equal(initialRecord.Bytes, []byte("before")) {
		t.Fatalf("initial record=(%+v,%t,%v)", initialRecord, ok, err)
	}
	if end, ok := reader.LastRecordEnd(); !ok || end != int64(len(first)) {
		t.Fatalf("initial end=(%d,%t), want %d", end, ok, len(first))
	}
	record, ok, err := reader.Next()
	wantEnd := int64(block + len(last))
	if err != nil || !ok || record.Offset != int64(len(first)) || len(record.Bytes) != len(left)+len("right") || !bytes.HasPrefix(record.Bytes, left) || !bytes.HasSuffix(record.Bytes, []byte("right")) {
		t.Fatalf("fragmented record=(%+v,%t,%v)", record, ok, err)
	}
	if end, ok := reader.LastRecordEnd(); !ok || end != wantEnd {
		t.Fatalf("fragment end=(%d,%t), want %d", end, ok, wantEnd)
	}
	if record, ok, err := reader.Next(); record.Offset != 0 || ok || err != nil {
		t.Fatalf("drop/EOF=(%+v,%t,%v)", record, ok, err)
	}
	if end, ok := reader.LastRecordEnd(); !ok || end != wantEnd {
		t.Fatalf("drop/EOF changed last end=(%d,%t), want %d", end, ok, wantEnd)
	}

	// A later source refusal is sticky but cannot erase a record already
	// returned to the caller.
	faultImage := make([]byte, block+20)
	copy(faultImage, first)
	faultReader := &traceReader{image: faultImage, failOffset: block, failError: errDevice}
	failed, err := New(faultReader, int64(len(faultImage)), 64, nil)
	if err != nil {
		t.Fatal(err)
	}
	if _, ok, err := failed.Next(); err != nil || !ok {
		t.Fatalf("pre-fault record ok=%t err=%v", ok, err)
	}
	if _, ok, err := failed.Next(); ok || err != errDevice {
		t.Fatalf("later failure ok=%t err=%v", ok, err)
	}
	if end, ok := failed.LastRecordEnd(); !ok || end != int64(len(first)) {
		t.Fatalf("source failure changed last end=(%d,%t)", end, ok)
	}
}

func TestLastRecordEndStaysUnsetWhenReportPolicyRejectsBeforeDelivery(t *testing.T) {
	good := frame(storageleveldblogfragment.Full, []byte("good"))
	bad := rawFrame(250, []byte("discarded"))
	image := append(append([]byte(nil), good...), bad...)
	input := &traceReader{image: image}
	reader, err := NewWithReportPolicy(input, int64(len(image)), 64, func(Report) error { return errDevice })
	if err != nil {
		t.Fatal(err)
	}
	if _, ok, err := reader.Next(); err != nil || !ok {
		t.Fatalf("valid first record ok=%t err=%v", ok, err)
	}
	prior := int64(len(good))
	if end, ok := reader.LastRecordEnd(); !ok || end != prior {
		t.Fatalf("first end=(%d,%t), want %d", end, ok, prior)
	}
	if _, ok, err := reader.Next(); ok || err != errDevice {
		t.Fatalf("rejected report ok=%t err=%v", ok, err)
	}
	if end, ok := reader.LastRecordEnd(); !ok || end != prior {
		t.Fatalf("report refusal changed end=(%d,%t), want %d", end, ok, prior)
	}

	// Rejection before any successful record leaves the value absent.
	emptyReader, err := NewWithReportPolicy(&traceReader{image: bad}, int64(len(bad)), 64, func(Report) error { return errDevice })
	if err != nil {
		t.Fatal(err)
	}
	if _, ok, err := emptyReader.Next(); ok || err != errDevice {
		t.Fatalf("first refused report ok=%t err=%v", ok, err)
	}
	if end, ok := emptyReader.LastRecordEnd(); end != 0 || ok {
		t.Fatalf("refused initial report end=(%d,%t)", end, ok)
	}
}

func TestLastRecordEndWaitsForSameFeedDropReportBeforeCandidateDelivery(t *testing.T) {
	pending := frame(storageleveldblogfragment.First, []byte("unfinished"))
	candidate := frame(storageleveldblogfragment.Full, []byte("complete candidate"))
	image := append(append([]byte(nil), pending...), candidate...)
	input := &traceReader{image: image}
	reader, err := NewWithReportPolicy(input, int64(len(image)), 64, func(report Report) error {
		if report != (Report{Kind: LogicalDrop, Offset: int64(len(pending)), Bytes: uint64(len("unfinished")), Reason: storageleveldblogreplayrecords.PartialBeforeFull}) {
			t.Fatalf("same-feed report=%+v", report)
		}
		return errDevice
	})
	if err != nil {
		t.Fatal(err)
	}
	if record, ok, err := reader.Next(); record.Offset != 0 || ok || err != errDevice {
		t.Fatalf("refused candidate=(%+v,%t,%v)", record, ok, err)
	}
	if end, ok := reader.LastRecordEnd(); end != 0 || ok {
		t.Fatalf("candidate end recorded before report admission=(%d,%t)", end, ok)
	}
}

func TestNewAtValidationRoundingAndNoReadAtOrBeyondEOF(t *testing.T) {
	const block = int64(storageleveldblogfragment.BlockBytes)
	input := &traceReader{}
	if reader, err := NewAt(input, 10, -1, 8, nil); reader.Offset() != 0 || err != ErrNegativeInitialOffset || len(input.calls) != 0 {
		t.Fatalf("negative initial=(%d,%v), calls=%v", reader.Offset(), err, input.calls)
	}
	for _, test := range []struct {
		name    string
		file    int64
		initial int64
		want    int64
	}{
		{"zero", 4 * block, 0, 0},
		{"inside block", 4 * block, block + 17, block},
		{"six bytes remaining", 4 * block, block + block - 6, block},
		{"last five rounded", 4 * block, block + block - 5, 2 * block},
		{"at file end", 3 * block, 3 * block, 3 * block},
		{"beyond file end", 3 * block, 3*block + 1, 3 * block},
		{"rounded start at EOF", 3*block - 4, 3*block - 5, 3*block - 4},
		{"signed high rounded overflow", math.MaxInt64, math.MaxInt64 - 1, math.MaxInt64},
	} {
		t.Run(test.name, func(t *testing.T) {
			reader, err := NewAt(input, test.file, test.initial, 8, nil)
			if err != nil || reader.Offset() != test.want {
				t.Fatalf("NewAt=(%d,%v), want offset %d", reader.Offset(), err, test.want)
			}
			before := len(input.calls)
			if test.initial >= test.file || test.want == test.file {
				if record, ok, err := reader.Next(); record.Offset != 0 || ok || err != nil || reader.Offset() != test.file || len(input.calls) != before {
					t.Fatalf("no-read result=(%+v,%v,%v) offset=%d calls=%v", record, ok, err, reader.Offset(), input.calls)
				}
				if end, ok := reader.LastRecordEnd(); end != 0 || ok {
					t.Fatalf("no-read last end=(%d,%t)", end, ok)
				}
			}
		})
	}
}

func TestNewAtSkipsBeforeFloorAndKeepsExactStart(t *testing.T) {
	before := frame(storageleveldblogfragment.Full, []byte("before"))
	exact := frame(storageleveldblogfragment.Full, []byte("exact"))
	image := append(append([]byte(nil), before...), exact...)
	var reports []Report
	input := &traceReader{image: image}
	reader, err := NewAt(input, int64(len(image)), int64(len(before)), 64, func(report Report) { reports = append(reports, report) })
	if err != nil || reader.Offset() != 0 {
		t.Fatalf("NewAt=(%d,%v)", reader.Offset(), err)
	}
	record, ok, err := reader.Next()
	if err != nil || !ok || record.Offset != int64(len(before)) || !bytes.Equal(record.Bytes, []byte("exact")) || len(reports) != 0 {
		t.Fatalf("exact-boundary result=(%+v,%v,%v), reports=%+v", record, ok, err, reports)
	}
	if end, ok := reader.LastRecordEnd(); !ok || end != int64(len(image)) {
		t.Fatalf("resynchronized last end=(%d,%t), want %d", end, ok, len(image))
	}
}

func TestNewAtResynchronizesMiddleAndLastAfterRoundedBlockStart(t *testing.T) {
	const block = storageleveldblogfragment.BlockBytes
	middle := frame(storageleveldblogfragment.Middle, []byte("middle"))
	last := frame(storageleveldblogfragment.Last, []byte("last"))
	full := frame(storageleveldblogfragment.Full, []byte("record"))
	image := make([]byte, block+len(middle)+len(last)+len(full))
	copy(image[block:], append(append(append([]byte(nil), middle...), last...), full...))
	var reports []Report
	input := &traceReader{image: image}
	initial := int64(block - 1)
	reader, err := NewAt(input, int64(len(image)), initial, 64, func(report Report) { reports = append(reports, report) })
	if err != nil || reader.Offset() != block {
		t.Fatalf("rounded NewAt=(%d,%v)", reader.Offset(), err)
	}
	record, ok, err := reader.Next()
	wantOffset := int64(block + len(middle) + len(last))
	if err != nil || !ok || record.Offset != wantOffset || !bytes.Equal(record.Bytes, []byte("record")) || len(reports) != 0 {
		t.Fatalf("resync=(%+v,%v,%v), reports=%+v", record, ok, err, reports)
	}
	if len(input.calls) != 1 || input.calls[0].offset != block {
		t.Fatalf("reads=%v", input.calls)
	}
}

func TestNewAtRetainsResynchronizationAcrossNormalFullBlockEnd(t *testing.T) {
	const block = storageleveldblogfragment.BlockBytes
	middle, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Middle, bytes.Repeat([]byte{'m'}, block-storageleveldblogfragment.HeaderBytes))
	if err != nil || len(middle) != block {
		t.Fatalf("full-block middle length=%d err=%v", len(middle), err)
	}
	last := frame(storageleveldblogfragment.Last, []byte("discard"))
	full := frame(storageleveldblogfragment.Full, []byte("keep"))
	image := make([]byte, 2*block+len(last)+len(full))
	copy(image[block:], middle)
	copy(image[2*block:], append(append([]byte(nil), last...), full...))
	var reports []Report
	input := &traceReader{image: image}
	initial := int64(block - 1)
	reader, err := NewAt(input, int64(len(image)), initial, block, func(report Report) { reports = append(reports, report) })
	if err != nil || reader.Offset() != block {
		t.Fatalf("rounded NewAt=(%d,%v)", reader.Offset(), err)
	}
	record, ok, err := reader.Next()
	if err != nil || !ok || record.Offset != int64(2*block+len(last)) || !bytes.Equal(record.Bytes, []byte("keep")) || len(reports) != 0 {
		t.Fatalf("retained resync=(%+v,%v,%v), reports=%+v", record, ok, err, reports)
	}
	if len(input.calls) != 2 || input.calls[0].offset != block || input.calls[1].offset != 2*block {
		t.Fatalf("reads=%v", input.calls)
	}
}

func TestNewAtClassifiedFaultEndsResynchronization(t *testing.T) {
	const block = storageleveldblogfragment.BlockBytes
	bad := frame(storageleveldblogfragment.Full, []byte("bad"))
	bad[0] ^= 1
	middle := frame(storageleveldblogfragment.Middle, []byte("orphan"))
	full := frame(storageleveldblogfragment.Full, []byte("after"))
	image := make([]byte, 2*block+len(middle)+len(full))
	copy(image[block:], bad)
	copy(image[2*block:], append(append([]byte(nil), middle...), full...))
	var reports []Report
	input := &traceReader{image: image}
	initial := int64(block - 1)
	reader, err := NewAt(input, int64(len(image)), initial, 64, func(report Report) { reports = append(reports, report) })
	if err != nil {
		t.Fatal(err)
	}
	record, ok, err := reader.Next()
	wantRecordOffset := int64(2*block + len(middle))
	if err != nil || !ok || record.Offset != wantRecordOffset || !bytes.Equal(record.Bytes, []byte("after")) {
		t.Fatalf("post-fault resync=(%+v,%v,%v)", record, ok, err)
	}
	wantReports := []Report{
		{Kind: PhysicalChecksum, Offset: block, Bytes: block},
		{Kind: LogicalDrop, Offset: 2 * block, Bytes: uint64(len("orphan")), Reason: storageleveldblogreplayrecords.OrphanMiddle},
	}
	if len(reports) != len(wantReports) {
		t.Fatalf("reports=%+v want=%+v", reports, wantReports)
	}
	for i := range wantReports {
		if reports[i] != wantReports[i] {
			t.Fatalf("reports[%d]=%+v want=%+v", i, reports[i], wantReports[i])
		}
	}
}

func TestNewAtReportFilterUsesConsumedSpanAndIncludesEquality(t *testing.T) {
	const block = storageleveldblogfragment.BlockBytes
	prefix := frame(storageleveldblogfragment.Full, []byte("pre"))
	bad := frame(storageleveldblogfragment.Full, []byte("corrupt"))
	bad[0] ^= 1
	image := make([]byte, block)
	copy(image, prefix)
	copy(image[len(prefix):], bad)
	for _, test := range []struct {
		name        string
		initial     int64
		wantReports int
	}{
		{"exact consumed span", int64(len(prefix)), 1},
		{"one byte too late", int64(len(prefix)) + 1, 0},
		{"zero floor", 0, 1},
	} {
		t.Run(test.name, func(t *testing.T) {
			var reports []Report
			input := &traceReader{image: image}
			reader, err := NewAt(input, block, test.initial, 64, func(report Report) { reports = append(reports, report) })
			if err != nil {
				t.Fatal(err)
			}
			for {
				record, ok, err := reader.Next()
				if err != nil {
					t.Fatal(err)
				}
				if !ok {
					break
				}
				_ = record
			}
			if len(reports) != test.wantReports {
				t.Fatalf("reports=%+v want count %d", reports, test.wantReports)
			}
			if test.wantReports == 1 {
				want := Report{Kind: PhysicalChecksum, Offset: int64(len(prefix)), Bytes: uint64(block - len(prefix))}
				if reports[0] != want {
					t.Fatalf("report=%+v want=%+v", reports[0], want)
				}
			}
		})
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
	if end, ok := reader.LastRecordEnd(); end != 0 || ok {
		t.Fatalf("torn EOF produced last end=(%d,%t)", end, ok)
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
	if end, ok := reader.LastRecordEnd(); end != 0 || ok {
		t.Fatalf("source failure produced last end=(%d,%t)", end, ok)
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
	if end, ok := reader.LastRecordEnd(); end != 0 || ok {
		t.Fatalf("record-size refusal produced last end=(%d,%t)", end, ok)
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
		lastEnd, hasLastEnd := reader.LastRecordEnd()
		for i := 0; i < 16; i++ {
			record, ok, err := reader.Next()
			end, hasEnd := reader.LastRecordEnd()
			if err != nil || !ok {
				if end != lastEnd || hasEnd != hasLastEnd {
					t.Fatalf("non-delivery changed last end from (%d,%t) to (%d,%t)", lastEnd, hasLastEnd, end, hasEnd)
				}
				break
			}
			if record.Offset < 0 || len(record.Bytes) > int(limit) {
				t.Fatalf("invalid record=%+v", record)
			}
			if !hasEnd || end != reader.Offset() || (hasLastEnd && end <= lastEnd) {
				t.Fatalf("delivered end=(%d,%t), prior=(%d,%t), reader offset=%d", end, hasEnd, lastEnd, hasLastEnd, reader.Offset())
			}
			lastEnd, hasLastEnd = end, hasEnd
		}
		_ = reports
	})
}

func FuzzReplayStreamAt(f *testing.F) {
	block := storageleveldblogfragment.BlockBytes
	f.Add([]byte{}, uint16(0))
	f.Add(frame(storageleveldblogfragment.Full, []byte("seed")), uint16(0))
	f.Add(frame(storageleveldblogfragment.Full, []byte("seed")), uint16(3))
	f.Add(make([]byte, block+2), uint16(block-5))
	f.Fuzz(func(t *testing.T, image []byte, rawOffset uint16) {
		if len(image) > 2*block {
			t.Skip()
		}
		initial := int64(rawOffset)
		reader, err := NewAt(&traceReader{image: image}, int64(len(image)), initial, 64, nil)
		if err != nil {
			t.Fatal(err)
		}
		lastEnd, hasLastEnd := reader.LastRecordEnd()
		for i := 0; i < 8; i++ {
			record, ok, err := reader.Next()
			end, hasEnd := reader.LastRecordEnd()
			if err != nil || !ok {
				if end != lastEnd || hasEnd != hasLastEnd {
					t.Fatalf("non-delivery changed end from (%d,%t) to (%d,%t)", lastEnd, hasLastEnd, end, hasEnd)
				}
				break
			}
			if record.Offset < initial || len(record.Bytes) > 64 {
				t.Fatalf("invalid initial-offset record=%+v, initial=%d", record, initial)
			}
			if !hasEnd || end != reader.Offset() || (hasLastEnd && end <= lastEnd) {
				t.Fatalf("delivered end=(%d,%t), prior=(%d,%t), reader offset=%d", end, hasEnd, lastEnd, hasLastEnd, reader.Offset())
			}
			lastEnd, hasLastEnd = end, hasEnd
		}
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
