package storageleveldblogreplaystream

import (
	"bytes"
	"errors"
	"io"
	"reflect"
	"testing"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogreadblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block"
	storageleveldblogreassembly "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly"
	storageleveldblogreplayrecords "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-records"
)

var errRejectReport = errors.New("report rejected by policy")

func TestNewWithReportPolicySharesValidationAndNilCallback(t *testing.T) {
	input := &traceReader{}
	for _, test := range []struct {
		reader io.ReaderAt
		file   int64
		limit  int
		want   error
	}{
		{nil, -1, -1, storageexactreadat.ErrNilReader},
		{input, -1, -1, storageleveldblogreadblock.ErrNegativeFileSize},
		{input, 0, -1, storageleveldblogreassembly.ErrNegativeLimit},
	} {
		if reader, err := NewWithReportPolicy(test.reader, test.file, test.limit, nil); err != test.want || reader.Offset() != 0 {
			t.Fatalf("constructor=(%d,%v), want error %v", reader.Offset(), err, test.want)
		}
	}
	image := frame(storageleveldblogfragment.Full, []byte("record"))
	input = &traceReader{image: image}
	reader, err := NewWithReportPolicy(input, int64(len(image)), 100, nil)
	if err != nil {
		t.Fatal(err)
	}
	if record, ok, err := reader.Next(); err != nil || !ok || !bytes.Equal(record.Bytes, []byte("record")) {
		t.Fatalf("nil-policy reader = %+v, %t, %v", record, ok, err)
	}
}

func TestAdmittingPolicyMatchesLegacyReportOrderAndResume(t *testing.T) {
	first := frame(storageleveldblogfragment.First, []byte("pending"))
	bad := frame(storageleveldblogfragment.Full, []byte("bad frame"))
	bad[0] ^= 1
	image := make([]byte, storageleveldblogfragment.BlockBytes*2)
	copy(image, append(append([]byte(nil), first...), bad...))
	good := frame(storageleveldblogfragment.Full, []byte("next"))
	copy(image[storageleveldblogfragment.BlockBytes:], good)

	legacyInput := &traceReader{image: bytes.Clone(image)}
	var legacyReports []Report
	legacy, err := New(legacyInput, int64(len(image)), 100, func(report Report) { legacyReports = append(legacyReports, report) })
	if err != nil {
		t.Fatal(err)
	}
	legacyRecord, legacyOK, legacyErr := legacy.Next()
	if legacyErr != nil || !legacyOK {
		t.Fatalf("legacy Next = %+v, %t, %v", legacyRecord, legacyOK, legacyErr)
	}

	policyInput := &traceReader{image: bytes.Clone(image)}
	var policyReports []Report
	policy, err := NewWithReportPolicy(policyInput, int64(len(image)), 100, func(report Report) error {
		policyReports = append(policyReports, report)
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	policyRecord, policyOK, policyErr := policy.Next()
	if policyErr != nil || !policyOK {
		t.Fatalf("admitting policy Next = %+v, %t, %v", policyRecord, policyOK, policyErr)
	}
	if !reflect.DeepEqual(policyRecord, legacyRecord) || !reflect.DeepEqual(policyReports, legacyReports) || !reflect.DeepEqual(policyInput.calls, legacyInput.calls) {
		t.Fatalf("admitting policy differs: record=%+v reports=%+v calls=%+v; legacy record=%+v reports=%+v calls=%+v", policyRecord, policyReports, policyInput.calls, legacyRecord, legacyReports, legacyInput.calls)
	}
}

func TestRejectingPhysicalReportStopsBeforeNextBlockAndSticks(t *testing.T) {
	bad := frame(storageleveldblogfragment.Full, []byte("bad"))
	bad[0] ^= 1
	image := make([]byte, storageleveldblogfragment.BlockBytes*2)
	copy(image, bad)
	input := &traceReader{image: image, failOffset: storageleveldblogfragment.BlockBytes, failError: errDevice}
	var reports []Report
	reader, err := NewWithReportPolicy(input, int64(len(image)), 100, func(report Report) error {
		reports = append(reports, report)
		return errRejectReport
	})
	if err != nil {
		t.Fatal(err)
	}
	first, ok, err := reader.Next()
	want := Report{Kind: PhysicalChecksum, Offset: 0, Bytes: storageleveldblogfragment.BlockBytes}
	if err != errRejectReport || ok || !reflect.DeepEqual(first, Record{}) || reader.Offset() != want.Offset {
		t.Fatalf("rejecting physical report=(%+v,%t,%v) offset=%d", first, ok, err, reader.Offset())
	}
	if !reflect.DeepEqual(reports, []Report{want}) || !reflect.DeepEqual(input.calls, []readCall{{offset: 0, length: storageleveldblogfragment.BlockBytes}}) {
		t.Fatalf("reports=%+v calls=%+v", reports, input.calls)
	}
	if record, ok, again := reader.Next(); again != err || ok || !reflect.DeepEqual(record, Record{}) || len(input.calls) != 1 || len(reports) != 1 {
		t.Fatalf("sticky Next=(%+v,%t,%v) calls=%+v reports=%+v", record, ok, again, input.calls, reports)
	}
}

func TestRejectingLogicalDropSuppressesAccompanyingRecord(t *testing.T) {
	first := frame(storageleveldblogfragment.First, []byte("old"))
	full := frame(storageleveldblogfragment.Full, []byte("replacement"))
	image := make([]byte, storageleveldblogfragment.BlockBytes*2)
	copy(image, append(append([]byte(nil), first...), full...))
	copy(image[storageleveldblogfragment.BlockBytes:], frame(storageleveldblogfragment.Full, []byte("later")))
	input := &traceReader{image: image}
	var reports []Report
	reader, err := NewWithReportPolicy(input, int64(len(image)), 100, func(report Report) error {
		reports = append(reports, report)
		return errRejectReport
	})
	if err != nil {
		t.Fatal(err)
	}
	record, ok, err := reader.Next()
	want := Report{Kind: LogicalDrop, Offset: int64(len(first)), Bytes: uint64(len("old")), Reason: storageleveldblogreplayrecords.PartialBeforeFull}
	if err != errRejectReport || ok || !reflect.DeepEqual(record, Record{}) || reader.Offset() != want.Offset {
		t.Fatalf("rejecting logical report=(%+v,%t,%v) offset=%d", record, ok, err, reader.Offset())
	}
	if !reflect.DeepEqual(reports, []Report{want}) || len(input.calls) != 1 || input.calls[0].offset != 0 {
		t.Fatalf("reports=%+v calls=%+v", reports, input.calls)
	}
}

func TestPhysicalThenLogicalReportsStopAtFirstRejectedCallback(t *testing.T) {
	first := frame(storageleveldblogfragment.First, []byte("pending"))
	bad := frame(storageleveldblogfragment.Full, []byte("bad"))
	bad[0] ^= 1
	faultOffset := int64(len(first))
	image := make([]byte, storageleveldblogfragment.BlockBytes*2)
	copy(image, append(append([]byte(nil), first...), bad...))
	for _, rejectKind := range []ReportKind{PhysicalChecksum, LogicalDrop} {
		input := &traceReader{image: image}
		var reports []Report
		reader, err := NewWithReportPolicy(input, int64(len(image)), 100, func(report Report) error {
			reports = append(reports, report)
			if report.Kind == rejectKind {
				return errRejectReport
			}
			return nil
		})
		if err != nil {
			t.Fatal(err)
		}
		record, ok, err := reader.Next()
		if err != errRejectReport || ok || !reflect.DeepEqual(record, Record{}) || reader.Offset() != faultOffset {
			t.Fatalf("reject kind %d result=(%+v,%t,%v), offset=%d", rejectKind, record, ok, err, reader.Offset())
		}
		want := []Report{{Kind: PhysicalChecksum, Offset: faultOffset, Bytes: uint64(storageleveldblogfragment.BlockBytes) - uint64(len(first))}}
		if rejectKind == LogicalDrop {
			want = append(want, Report{Kind: LogicalDrop, Offset: faultOffset, Bytes: uint64(len("pending")), Reason: storageleveldblogreplayrecords.BadPhysicalRecord})
		}
		if !reflect.DeepEqual(reports, want) || len(input.calls) != 1 {
			t.Fatalf("reject kind %d reports=%+v want=%+v reads=%+v", rejectKind, reports, want, input.calls)
		}
	}
}

func FuzzReplayStreamWithReportPolicy(f *testing.F) {
	f.Add(frame(storageleveldblogfragment.Full, []byte("record")), false)
	f.Add(frame(storageleveldblogfragment.Full, []byte("bad")), true)
	f.Add(append(frame(storageleveldblogfragment.First, []byte("old")), frame(storageleveldblogfragment.Full, []byte("new"))...), true)
	f.Fuzz(func(t *testing.T, image []byte, reject bool) {
		if len(image) > storageleveldblogfragment.BlockBytes*2 {
			t.Skip()
		}
		policyError := errRejectReport
		reader, err := NewWithReportPolicy(&traceReader{image: image}, int64(len(image)), 4096, func(Report) error {
			if reject {
				return policyError
			}
			return nil
		})
		if err != nil {
			t.Fatal(err)
		}
		for count := 0; count < 8; count++ {
			record, ok, err := reader.Next()
			if err != nil {
				if reject && err != policyError {
					t.Fatalf("unexpected callback error: %v", err)
				}
				if ok || !reflect.DeepEqual(record, Record{}) {
					t.Fatalf("error leaked record=(%+v,%t,%v)", record, ok, err)
				}
				return
			}
			if !ok {
				return
			}
		}
	})
}
