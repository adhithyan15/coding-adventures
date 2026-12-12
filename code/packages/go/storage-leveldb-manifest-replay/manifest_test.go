package storageleveldbmanifestreplay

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
	storageleveldblogreplaystream "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-stream"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbversioneditentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit-entry"
)

type countedReader struct {
	data       []byte
	err        error
	failOffset int64
	failError  error
	calls      int
	trace      []readCall
}

type readCall struct {
	offset int64
	size   int
}

func (reader *countedReader) ReadAt(destination []byte, offset int64) (int, error) {
	reader.calls++
	reader.trace = append(reader.trace, readCall{offset: offset, size: len(destination)})
	if reader.failError != nil && offset == reader.failOffset {
		return 0, reader.failError
	}
	if reader.err != nil {
		return 0, reader.err
	}
	return bytes.NewReader(reader.data).ReadAt(destination, offset)
}

func wireEdit(t *testing.T, edit storageleveldbversionedit.Edit) []byte {
	t.Helper()
	encoded, err := storageleveldbversionedit.Encode(edit, 1<<20, 1<<20)
	if err != nil {
		t.Fatal(err)
	}
	return encoded
}

func wireFull(t *testing.T, offset int, payload []byte) []byte {
	t.Helper()
	frame, err := storageleveldblogfragment.Encode(int64(offset), storageleveldblogfragment.Full, payload)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func TestNewPreservesLowerAndEntryLimitConfigurationErrors(t *testing.T) {
	for _, test := range []struct {
		name           string
		reader         io.ReaderAt
		fileSize       int64
		maxRecordBytes int
		maxEntries     int
		want           error
	}{
		{"nil reader first", nil, -1, -1, -1, storageexactreadat.ErrNilReader},
		{"negative file size", bytes.NewReader(nil), -1, 1, 1, storageleveldblogreadblock.ErrNegativeFileSize},
		{"negative record limit", bytes.NewReader(nil), 0, -1, 1, storageleveldblogreassembly.ErrNegativeLimit},
		{"negative entries", bytes.NewReader(nil), 0, 1, -1, storageleveldbversionedit.ErrInvalidEntryLimit},
	} {
		t.Run(test.name, func(t *testing.T) {
			_, err := New(test.reader, test.fileSize, test.maxRecordBytes, test.maxEntries, 1024)
			if test.name == "nil reader first" {
				if err != test.want {
					t.Fatalf("New error = %v", err)
				}
				return
			}
			if err != test.want {
				t.Fatalf("New error = %v; want %v", err, test.want)
			}
		})
	}
	zero := Reader{}
	if record, ok, err := zero.Next(); err != nil || ok || !reflect.DeepEqual(record, Record{}) {
		t.Fatalf("zero Reader.Next = %#v, %t, %v", record, ok, err)
	}
}

func TestNextDecodesOrderedRecordsAndExhaustsQuietly(t *testing.T) {
	firstEdit := storageleveldbversionedit.Edit{Comparator: storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("cmp-v1")}}
	secondEdit := storageleveldbversionedit.Edit{LastSequence: storageleveldbversionedit.OptionalNumber{Present: true, Value: 17}}
	first := wireFull(t, 0, wireEdit(t, firstEdit))
	second := wireFull(t, len(first), wireEdit(t, secondEdit))
	image := append(first, second...)
	reader := &countedReader{data: image}
	manifest, err := New(reader, int64(len(image)), 1024, 8, 1024)
	if err != nil {
		t.Fatal(err)
	}
	gotFirst, ok, err := manifest.Next()
	if err != nil || !ok || gotFirst.Offset != 0 || !gotFirst.Edit.Comparator.Present || string(gotFirst.Edit.Comparator.Value) != "cmp-v1" {
		t.Fatalf("first Next = %#v, %t, %v", gotFirst, ok, err)
	}
	if reader.calls != 1 || len(reader.trace) != 1 || reader.trace[0] != (readCall{offset: 0, size: len(image)}) {
		t.Fatalf("first read trace = %#v", reader.trace)
	}
	for index := range image {
		image[index] ^= 0xff
	}
	if string(gotFirst.Edit.Comparator.Value) != "cmp-v1" {
		t.Fatal("decoded edit aliases source bytes")
	}
	gotSecond, ok, err := manifest.Next()
	if err != nil || !ok || gotSecond.Offset != int64(len(first)) || !gotSecond.Edit.LastSequence.Present || gotSecond.Edit.LastSequence.Value != 17 {
		t.Fatalf("second Next = %#v, %t, %v", gotSecond, ok, err)
	}
	if reader.calls != 1 {
		t.Fatalf("second record triggered extra read: %d", reader.calls)
	}
	if got, ok, err := manifest.Next(); err != nil || ok || !reflect.DeepEqual(got, Record{}) {
		t.Fatalf("exhaustion = %#v, %t, %v", got, ok, err)
	}
	if got, ok, err := manifest.Next(); err != nil || ok || !reflect.DeepEqual(got, Record{}) || reader.calls != 1 {
		t.Fatalf("sticky quiet exhaustion = %#v, %t, %v; calls=%d", got, ok, err, reader.calls)
	}
}

func TestCorruptionReportPrecedesRecordAndBecomesSticky(t *testing.T) {
	payload := wireEdit(t, storageleveldbversionedit.Edit{LastSequence: storageleveldbversionedit.OptionalNumber{Present: true, Value: 9}})
	bad := wireFull(t, 0, payload)
	bad[0] ^= 0xff
	image := make([]byte, storageleveldblogfragment.BlockBytes*2)
	copy(image, bad)
	copy(image[storageleveldblogfragment.BlockBytes:], wireFull(t, 0, payload))
	secondBlockError := errors.New("second block must remain unread")
	reader := &countedReader{data: image, failOffset: storageleveldblogfragment.BlockBytes, failError: secondBlockError}
	manifest, err := New(reader, int64(len(image)), 1024, 8, 1024)
	if err != nil {
		t.Fatal(err)
	}
	got, ok, err := manifest.Next()
	var corruption *CorruptionError
	if ok || !reflect.DeepEqual(got, Record{}) || !errors.Is(err, ErrLogCorruption) || !errors.As(err, &corruption) {
		t.Fatalf("Next = %#v, %t, %v; want typed corruption", got, ok, err)
	}
	if corruption.Report.Kind != storageleveldblogreplaystream.PhysicalChecksum || corruption.Report.Offset != 0 {
		t.Fatalf("corruption report = %#v", corruption.Report)
	}
	if reader.calls != 1 || !reflect.DeepEqual(reader.trace, []readCall{{offset: 0, size: storageleveldblogfragment.BlockBytes}}) {
		t.Fatalf("report refusal touched later source: calls=%d trace=%+v", reader.calls, reader.trace)
	}
	calls := reader.calls
	if got, ok, repeated := manifest.Next(); repeated != err || ok || !reflect.DeepEqual(got, Record{}) || reader.calls != calls {
		t.Fatalf("sticky corruption Next = %#v, %t, %v; calls=%d", got, ok, repeated, reader.calls)
	}
}

func TestLogicalReportSuppressesReadableFollowingRecord(t *testing.T) {
	first, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.First, []byte("discard"))
	if err != nil {
		t.Fatal(err)
	}
	full, err := storageleveldblogfragment.Encode(int64(len(first)), storageleveldblogfragment.Full, wireEdit(t, storageleveldbversionedit.Edit{LastSequence: storageleveldbversionedit.OptionalNumber{Present: true, Value: 9}}))
	if err != nil {
		t.Fatal(err)
	}
	image := make([]byte, storageleveldblogfragment.BlockBytes)
	copy(image, append(first, full...))
	reader := &countedReader{data: image}
	manifest, err := New(reader, int64(len(image)), 1024, 8, 1024)
	if err != nil {
		t.Fatal(err)
	}
	got, ok, err := manifest.Next()
	var corruption *CorruptionError
	if ok || !reflect.DeepEqual(got, Record{}) || !errors.Is(err, ErrLogCorruption) || !errors.As(err, &corruption) {
		t.Fatalf("logical corruption = %#v, %t, %v", got, ok, err)
	}
	wantOffset := int64(len(first))
	if corruption.Report.Kind != storageleveldblogreplaystream.LogicalDrop || corruption.Report.Offset != wantOffset || reader.calls != 1 {
		t.Fatalf("logical report=%+v reads=%d", corruption.Report, reader.calls)
	}
	if repeated, found, again := manifest.Next(); again != err || found || !reflect.DeepEqual(repeated, Record{}) || reader.calls != 1 {
		t.Fatalf("sticky logical refusal=(%+v,%t,%v), reads=%d", repeated, found, again, reader.calls)
	}
}

func TestSourceAndEditErrorsAreExactAndSticky(t *testing.T) {
	deviceError := errors.New("source fault")
	reader := &countedReader{err: deviceError}
	manifest, err := New(reader, 12, 100, 4, 100)
	if err != nil {
		t.Fatal(err)
	}
	if record, ok, gotErr := manifest.Next(); gotErr != deviceError || ok || !reflect.DeepEqual(record, Record{}) {
		t.Fatalf("source failure = %#v, %t, %v", record, ok, gotErr)
	}
	calls := reader.calls
	if _, ok, gotErr := manifest.Next(); gotErr != deviceError || ok || reader.calls != calls {
		t.Fatalf("sticky source failure = %v; calls=%d", gotErr, reader.calls)
	}

	badFrame := wireFull(t, 0, []byte{0x7f})
	badReader := &countedReader{data: badFrame}
	badManifest, err := New(badReader, int64(len(badFrame)), 100, 4, 100)
	if err != nil {
		t.Fatal(err)
	}
	if record, ok, gotErr := badManifest.Next(); gotErr != storageleveldbversioneditentry.ErrUnknownTag || ok || !reflect.DeepEqual(record, Record{}) {
		t.Fatalf("edit failure = %#v, %t, %v", record, ok, gotErr)
	}
	calls = badReader.calls
	if _, ok, gotErr := badManifest.Next(); gotErr != storageleveldbversioneditentry.ErrUnknownTag || ok || badReader.calls != calls {
		t.Fatalf("sticky edit failure = %v; calls=%d", gotErr, badReader.calls)
	}

	tooManyFrame := wireFull(t, 0, wireEdit(t, storageleveldbversionedit.Edit{LastSequence: storageleveldbversionedit.OptionalNumber{Present: true, Value: 1}}))
	limited, err := New(&countedReader{data: tooManyFrame}, int64(len(tooManyFrame)), 100, 0, 100)
	if err != nil {
		t.Fatal(err)
	}
	if record, ok, gotErr := limited.Next(); gotErr != storageleveldbversionedit.ErrTooManyEntries || ok || !reflect.DeepEqual(record, Record{}) {
		t.Fatalf("entry limit refusal = %#v, %t, %v", record, ok, gotErr)
	}

	emptyFrame := wireFull(t, 0, wireEdit(t, storageleveldbversionedit.Edit{}))
	emptyManifest, err := New(&countedReader{data: emptyFrame}, int64(len(emptyFrame)), 0, 0, 0)
	if err != nil {
		t.Fatal(err)
	}
	if record, ok, gotErr := emptyManifest.Next(); gotErr != nil || !ok || !reflect.DeepEqual(record.Edit, storageleveldbversionedit.Edit{}) {
		t.Fatalf("empty VersionEdit record = %#v, %t, %v", record, ok, gotErr)
	}
}

func TestLastRecordEndAdvancesOnlyAfterDecodedEditsAndSharesCopies(t *testing.T) {
	first := wireFull(t, 0, wireEdit(t, storageleveldbversionedit.Edit{LastSequence: storageleveldbversionedit.OptionalNumber{Present: true, Value: 3}}))
	second := wireFull(t, len(first), wireEdit(t, storageleveldbversionedit.Edit{}))
	image := append(append([]byte(nil), first...), second...)
	source := &countedReader{data: image}
	reader, err := New(source, int64(len(image)), 1024, 8, 1024)
	if err != nil {
		t.Fatal(err)
	}
	if end, ok := reader.LastRecordEnd(); end != 0 || ok || source.calls != 0 {
		t.Fatalf("initial safe end=(%d,%t), reads=%d", end, ok, source.calls)
	}
	copyOfReader := reader
	for index, want := range []int64{int64(len(first)), int64(len(image))} {
		record, ok, err := reader.Next()
		if err != nil || !ok {
			t.Fatalf("record %d=(%#v,%t,%v)", index, record, ok, err)
		}
		reads := source.calls
		end, present := copyOfReader.LastRecordEnd()
		if end != want || !present || source.calls != reads {
			t.Fatalf("record %d safe end=(%d,%t), reads=%d want=%d", index, end, present, source.calls, want)
		}
	}
	if _, ok, err := reader.Next(); err != nil || ok {
		t.Fatalf("EOF=(%t,%v)", ok, err)
	}
	if end, ok := reader.LastRecordEnd(); end != int64(len(image)) || !ok {
		t.Fatalf("EOF changed safe end=(%d,%t)", end, ok)
	}
}

func TestLastRecordEndRetainsValidPrefixAcrossTornFragmentedTail(t *testing.T) {
	valid := wireFull(t, 0, wireEdit(t, storageleveldbversionedit.Edit{LogNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 2}}))
	partial, err := storageleveldblogfragment.Encode(int64(len(valid)), storageleveldblogfragment.First, []byte("incomplete"))
	if err != nil {
		t.Fatal(err)
	}
	image := append(append([]byte(nil), valid...), partial...)
	reader, err := New(bytes.NewReader(image), int64(len(image)), 1024, 8, 1024)
	if err != nil {
		t.Fatal(err)
	}
	if _, ok, err := reader.Next(); err != nil || !ok {
		t.Fatalf("valid record=(%t,%v)", ok, err)
	}
	if end, ok := reader.LastRecordEnd(); end != int64(len(valid)) || !ok {
		t.Fatalf("valid prefix end=(%d,%t), want %d", end, ok, len(valid))
	}
	if _, ok, err := reader.Next(); err != nil || ok {
		t.Fatalf("torn tail=(%t,%v)", ok, err)
	}
	if end, ok := reader.LastRecordEnd(); end != int64(len(valid)) || !ok {
		t.Fatalf("torn tail changed safe end=(%d,%t)", end, ok)
	}
	var zero *Reader
	if end, ok := zero.LastRecordEnd(); end != 0 || ok {
		t.Fatalf("nil Reader safe end=(%d,%t)", end, ok)
	}
	zeroValue := Reader{}
	if end, ok := zeroValue.LastRecordEnd(); end != 0 || ok {
		t.Fatalf("zero Reader safe end=(%d,%t)", end, ok)
	}
}

func TestLastRecordEndRemainsAbsentForTornFragmentedOnly(t *testing.T) {
	partial, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.First, []byte("incomplete"))
	if err != nil {
		t.Fatal(err)
	}
	reader, err := New(bytes.NewReader(partial), int64(len(partial)), 1024, 8, 1024)
	if err != nil {
		t.Fatal(err)
	}
	if _, ok, err := reader.Next(); err != nil || ok {
		t.Fatalf("torn-only tail=(%t,%v)", ok, err)
	}
	if end, ok := reader.LastRecordEnd(); end != 0 || ok {
		t.Fatalf("torn-only tail created safe end=(%d,%t)", end, ok)
	}
}

func TestLastRecordEndDoesNotCrossCompleteInvalidVersionEdit(t *testing.T) {
	valid := wireFull(t, 0, wireEdit(t, storageleveldbversionedit.Edit{NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 5}}))
	invalid := wireFull(t, len(valid), []byte{0x7f})
	trailing := wireFull(t, len(valid)+len(invalid), wireEdit(t, storageleveldbversionedit.Edit{LastSequence: storageleveldbversionedit.OptionalNumber{Present: true, Value: 7}}))
	image := append(append(append([]byte(nil), valid...), invalid...), trailing...)
	reader, err := New(bytes.NewReader(image), int64(len(image)), 1024, 8, 1024)
	if err != nil {
		t.Fatal(err)
	}
	if _, ok, err := reader.Next(); err != nil || !ok {
		t.Fatalf("first valid edit=(%t,%v)", ok, err)
	}
	firstEnd := int64(len(valid))
	if end, ok := reader.LastRecordEnd(); end != firstEnd || !ok {
		t.Fatalf("first safe end=(%d,%t), want %d", end, ok, firstEnd)
	}
	if record, ok, err := reader.Next(); err != storageleveldbversioneditentry.ErrUnknownTag || ok || !reflect.DeepEqual(record, Record{}) {
		t.Fatalf("invalid complete edit=(%#v,%t,%v)", record, ok, err)
	}
	if end, ok := reader.LastRecordEnd(); end != firstEnd || !ok {
		t.Fatalf("invalid edit advanced safe end=(%d,%t), want %d", end, ok, firstEnd)
	}
	if record, ok, err := reader.Next(); err != storageleveldbversioneditentry.ErrUnknownTag || ok || !reflect.DeepEqual(record, Record{}) {
		t.Fatalf("sticky invalid edit=(%#v,%t,%v)", record, ok, err)
	}
	if end, ok := reader.LastRecordEnd(); end != firstEnd || !ok {
		t.Fatalf("sticky error changed safe end=(%d,%t)", end, ok)
	}
}

func FuzzNewAndNext(f *testing.F) {
	f.Add([]byte("\x01\x01\x01"), int32(64), int32(8), uint32(64))
	f.Add([]byte{}, int32(64), int32(0), uint32(0))
	f.Add([]byte("\x7f"), int32(64), int32(8), uint32(64))
	f.Fuzz(func(t *testing.T, image []byte, maxRecord, maxEntries int32, maxField uint32) {
		if maxRecord < 0 || maxRecord > 4096 || maxEntries < 0 || maxEntries > 128 || maxField > 4096 {
			return
		}
		if len(image) > storageleveldblogfragment.MaxPayloadBytes {
			return
		}
		frame := wireFull(t, 0, image)
		manifest, err := New(bytes.NewReader(frame), int64(len(frame)), int(maxRecord), int(maxEntries), maxField)
		if err != nil {
			t.Fatal(err)
		}
		record, ok, err := manifest.Next()
		if err != nil {
			if ok || !reflect.DeepEqual(record, Record{}) {
				t.Fatalf("refusal leaked record: %#v, %t, %v", record, ok, err)
			}
			return
		}
		if !ok {
			if !reflect.DeepEqual(record, Record{}) {
				t.Fatalf("exhaustion leaked record: %#v", record)
			}
			return
		}
		if record.Offset != 0 {
			t.Fatalf("single-record offset = %d", record.Offset)
		}
		if _, err := storageleveldbversionedit.Encode(record.Edit, int(maxRecord), maxField); err != nil {
			t.Fatalf("decoded edit cannot be canonically encoded: %v", err)
		}
	})
}
