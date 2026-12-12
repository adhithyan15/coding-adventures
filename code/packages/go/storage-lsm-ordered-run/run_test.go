package storagelsmorderedrun

import (
	"bytes"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"testing"

	storagecrc32c "github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c"
	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	memtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

type writeResult struct {
	n   int
	err error
}

type scriptedWriter struct {
	buffer  bytes.Buffer
	calls   int
	results map[int]writeResult
}

func (writer *scriptedWriter) Write(p []byte) (int, error) {
	writer.calls++
	result, scripted := writer.results[writer.calls]
	if !scripted {
		result.n = len(p)
	}
	if result.n >= 0 && result.n <= len(p) {
		_, _ = writer.buffer.Write(p[:result.n])
	}
	return result.n, result.err
}

type scriptedReaderAt struct {
	data      []byte
	calls     int
	failAt    int
	err       error
	eofOnFull bool
	invalidAt int
	invalidN  int
}

func (reader *scriptedReaderAt) ReadAt(p []byte, offset int64) (int, error) {
	reader.calls++
	if reader.calls == reader.failAt {
		return 0, reader.err
	}
	if reader.calls == reader.invalidAt {
		return reader.invalidN, reader.err
	}
	if offset < 0 || offset >= int64(len(reader.data)) {
		return 0, io.EOF
	}
	n := copy(p, reader.data[offset:])
	if n < len(p) {
		return n, io.EOF
	}
	if reader.eofOnFull {
		return n, io.EOF
	}
	return n, nil
}

func testLimits() Limits {
	return Limits{MaxRunBytes: 1 << 20, MaxEntries: 32, MaxKeyBytes: internalkey.MaxEncodedKeyBytes, MaxValueBytes: 1 << 18}
}

func testEntry(t *testing.T, user string, sequence uint64, kind internalkey.Kind, value string) memtable.Entry {
	t.Helper()
	key, err := internalkey.Encode([]byte(user), sequence, kind)
	if err != nil {
		t.Fatal(err)
	}
	return memtable.Entry{InternalKey: key, Value: []byte(value)}
}

func writeRun(t *testing.T, limits Limits, entries ...memtable.Entry) ([]byte, Receipt) {
	t.Helper()
	destination := &scriptedWriter{}
	writer, err := NewWriter(destination, limits)
	if err != nil {
		t.Fatal(err)
	}
	for index, entry := range entries {
		if err := writer.Append(entry); err != nil {
			t.Fatalf("Append %d: %v", index, err)
		}
	}
	receipt, err := writer.Finish()
	if err != nil {
		t.Fatal(err)
	}
	return bytes.Clone(destination.buffer.Bytes()), receipt
}

func TestRoundTripOrderedVersionsAndVerifiedEOF(t *testing.T) {
	limits := testLimits()
	entries := []memtable.Entry{
		testEntry(t, "", 0, internalkey.KindDeletion, ""),
		testEntry(t, "a", 7, internalkey.KindValue, "new"),
		testEntry(t, "a", 3, internalkey.KindDeletion, ""),
	}
	data, wantReceipt := writeRun(t, limits, entries...)
	if len(data) != int(wantReceipt.FileBytes) || len(data) < minimumRunSize || !bytes.Equal(data[:8], headerMagic[:]) || !bytes.Equal(data[len(data)-footerSize:len(data)-footerSize+8], footerMagic[:]) {
		t.Fatalf("wire length/magic=%d receipt=%+v", len(data), wantReceipt)
	}
	readerAt := &scriptedReaderAt{data: data, eofOnFull: true}
	reader, err := Open(readerAt, int64(len(data)), limits)
	if err != nil {
		t.Fatal(err)
	}
	if _, ok := reader.Verified(); ok {
		t.Fatal("run verified before iteration")
	}
	for index, expected := range entries {
		got, ok, err := reader.Next()
		if err != nil || !ok || !bytes.Equal(got.InternalKey, expected.InternalKey) || !bytes.Equal(got.Value, expected.Value) {
			t.Fatalf("Next %d=(%+v,%t,%v), want %+v", index, got, ok, err, expected)
		}
		if index == len(entries)-1 {
			if _, verified := reader.Verified(); verified {
				t.Fatal("reader verified before successful EOF was returned")
			}
		}
	}
	got, ok, err := reader.Next()
	if err != nil || ok || !zeroEntry(got) {
		t.Fatalf("verified EOF=(%+v,%t,%v)", got, ok, err)
	}
	if receipt, verified := reader.Verified(); !verified || receipt != wantReceipt {
		t.Fatalf("verified receipt=(%+v,%t), want %+v", receipt, verified, wantReceipt)
	}
	calls := readerAt.calls
	if _, ok, err := reader.Next(); err != nil || ok || readerAt.calls != calls {
		t.Fatalf("repeated EOF=(%t,%v), calls=%d want %d", ok, err, readerAt.calls, calls)
	}
}

func TestEmptyRunAndZeroEntryValueBudgets(t *testing.T) {
	limits := Limits{MaxRunBytes: minimumRunSize, MaxEntries: 0, MaxKeyBytes: 0, MaxValueBytes: 0}
	data, receipt := writeRun(t, limits)
	if len(data) != minimumRunSize || receipt != (Receipt{FileBytes: minimumRunSize, Checksum: storagecrc32c.Checksum(data[:headerSize])}) {
		t.Fatalf("empty run=(%x,%+v)", data, receipt)
	}
	reader, err := Open(bytes.NewReader(data), int64(len(data)), limits)
	if err != nil {
		t.Fatal(err)
	}
	if entry, ok, err := reader.Next(); err != nil || ok || !zeroEntry(entry) {
		t.Fatalf("empty EOF=(%+v,%t,%v)", entry, ok, err)
	}
	if got, ok := reader.Verified(); !ok || got != receipt {
		t.Fatalf("empty verified=(%+v,%t)", got, ok)
	}

	valueLimits := testLimits()
	valueLimits.MaxValueBytes = 0
	valueLimits.MaxEntries = 1
	valueBytes, valueReceipt := writeRun(t, valueLimits, testEntry(t, "a", 1, internalkey.KindDeletion, ""))
	if valueReceipt.EntryCount != 1 || len(valueBytes) <= minimumRunSize {
		t.Fatalf("empty value run=(%d,%+v)", len(valueBytes), valueReceipt)
	}
	destination := &scriptedWriter{}
	writer, err := NewWriter(destination, valueLimits)
	if err != nil {
		t.Fatal(err)
	}
	if err := writer.Append(testEntry(t, "a", 1, internalkey.KindValue, "x")); err != ErrValueTooLarge {
		t.Fatalf("nonempty value with zero budget error=%v", err)
	}
	calls := destination.calls
	if err := writer.Append(testEntry(t, "b", 1, internalkey.KindValue, "")); err != ErrValueTooLarge || destination.calls != calls {
		t.Fatalf("sticky zero-value budget=(%v,calls=%d want %d)", err, destination.calls, calls)
	}
}

func TestWriterFinishIsIdempotentAndAppendAfterFinishIsInert(t *testing.T) {
	destination := &scriptedWriter{}
	writer, err := NewWriter(destination, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if err := writer.Append(testEntry(t, "a", 1, internalkey.KindValue, "v")); err != nil {
		t.Fatal(err)
	}
	first, err := writer.Finish()
	if err != nil {
		t.Fatal(err)
	}
	calls := destination.calls
	second, err := writer.Finish()
	if err != nil || second != first || destination.calls != calls {
		t.Fatalf("repeat Finish=(%+v,%v) calls=%d want %+v/%d", second, err, destination.calls, first, calls)
	}
	if err := writer.Append(testEntry(t, "b", 1, internalkey.KindValue, "later")); err != ErrWriterFinished || destination.calls != calls {
		t.Fatalf("append after finish err=%v calls=%d want %d", err, destination.calls, calls)
	}
}

func TestWriterValidationFailureIsStickyAndDoesNotWriteFurther(t *testing.T) {
	destination := &scriptedWriter{}
	writer, err := NewWriter(destination, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if err := writer.Append(testEntry(t, "a", 1, internalkey.KindValue, "first")); err != nil {
		t.Fatal(err)
	}
	if err := writer.Append(testEntry(t, "a", 1, internalkey.KindValue, "duplicate")); err != ErrUnorderedKey {
		t.Fatalf("duplicate append error=%v", err)
	}
	calls := destination.calls
	if err := writer.Append(testEntry(t, "b", 1, internalkey.KindValue, "later")); err != ErrUnorderedKey || destination.calls != calls {
		t.Fatalf("sticky Append=(%v,calls=%d want %d)", err, destination.calls, calls)
	}
	if receipt, err := writer.Finish(); err != ErrUnorderedKey || receipt != (Receipt{}) || destination.calls != calls {
		t.Fatalf("sticky Finish=(%+v,%v) calls=%d", receipt, err, destination.calls)
	}
}

func TestWriterLimitRefusalsAndZeroValueEndpoints(t *testing.T) {
	for _, limits := range []Limits{
		{MaxRunBytes: minimumRunSize - 1},
		{MaxRunBytes: uint64(mathMaxInt64()) + 1},
		{MaxRunBytes: minimumRunSize, MaxKeyBytes: internalkey.MaxEncodedKeyBytes + 1},
	} {
		destination := &scriptedWriter{}
		if writer, err := NewWriter(destination, limits); writer != nil || err != ErrInvalidLimits || destination.calls != 0 {
			t.Fatalf("invalid limits=(%v,%v) calls=%d", writer, err, destination.calls)
		}
	}
	zeroWriter := &Writer{}
	if err := zeroWriter.Append(memtable.Entry{}); err != ErrUninitializedWriter {
		t.Fatalf("zero Writer.Append error=%v", err)
	}
	if receipt, err := zeroWriter.Finish(); receipt != (Receipt{}) || err != ErrUninitializedWriter {
		t.Fatalf("zero Writer.Finish=(%+v,%v)", receipt, err)
	}
	var zeroReader Reader
	if entry, ok, err := zeroReader.Next(); !zeroEntry(entry) || ok || err != ErrUninitializedReader {
		t.Fatalf("zero Reader.Next=(%+v,%t,%v)", entry, ok, err)
	}
	if receipt, ok := zeroReader.Verified(); receipt != (Receipt{}) || ok {
		t.Fatalf("zero Reader.Verified=(%+v,%t)", receipt, ok)
	}
	if writer, err := NewWriter(nil, testLimits()); writer != nil || err != ErrNilWriter {
		t.Fatalf("nil writer=(%v,%v)", writer, err)
	}
	var typedNil *scriptedWriter
	if writer, err := NewWriter(typedNil, testLimits()); writer != nil || err != ErrNilWriter {
		t.Fatalf("typed nil writer=(%v,%v)", writer, err)
	}
}

func TestWriterEntryAndRunCapsRefuseBeforeFrameWrites(t *testing.T) {
	tests := []struct {
		name    string
		limits  Limits
		entry   memtable.Entry
		wantErr error
	}{
		{"entry count", Limits{MaxRunBytes: 4096, MaxEntries: 0, MaxKeyBytes: 64, MaxValueBytes: 64}, testEntry(t, "a", 1, internalkey.KindValue, ""), ErrEntryLimit},
		{"key bytes", Limits{MaxRunBytes: 4096, MaxEntries: 2, MaxKeyBytes: 8, MaxValueBytes: 64}, testEntry(t, "a", 1, internalkey.KindValue, ""), ErrKeyTooLarge},
		{"value bytes", Limits{MaxRunBytes: 4096, MaxEntries: 2, MaxKeyBytes: 64, MaxValueBytes: 1}, testEntry(t, "a", 1, internalkey.KindValue, "long"), ErrValueTooLarge},
		{"total bytes", Limits{MaxRunBytes: minimumRunSize, MaxEntries: 2, MaxKeyBytes: 64, MaxValueBytes: 64}, testEntry(t, "a", 1, internalkey.KindValue, ""), ErrRunTooLarge},
		{"malformed key", Limits{MaxRunBytes: 4096, MaxEntries: 2, MaxKeyBytes: 64, MaxValueBytes: 64}, memtable.Entry{InternalKey: []byte("bad")}, internalkey.ErrInvalidKeyWidth},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			destination := &scriptedWriter{}
			writer, err := NewWriter(destination, test.limits)
			if err != nil {
				t.Fatal(err)
			}
			if err := writer.Append(test.entry); err != test.wantErr {
				t.Fatalf("Append error=%v want %v", err, test.wantErr)
			}
			calls := destination.calls
			if receipt, err := writer.Finish(); receipt != (Receipt{}) || err != test.wantErr || destination.calls != calls {
				t.Fatalf("sticky Finish=(%+v,%v), calls=%d want %v/%d", receipt, err, destination.calls, test.wantErr, calls)
			}
		})
	}
}

func TestReaderAppliesEntryAndFieldCaps(t *testing.T) {
	data, _ := writeRun(t, testLimits(), testEntry(t, "a", 1, internalkey.KindValue, "payload"))
	if _, err := Open(bytes.NewReader(data), int64(len(data)), Limits{MaxRunBytes: 1 << 20, MaxEntries: 0, MaxKeyBytes: 64, MaxValueBytes: 64}); err != ErrEntryLimit {
		t.Fatalf("entry count refusal=%v", err)
	}
	for _, limits := range []Limits{
		{MaxRunBytes: 1 << 20, MaxEntries: 4, MaxKeyBytes: 8, MaxValueBytes: 64},
		{MaxRunBytes: 1 << 20, MaxEntries: 4, MaxKeyBytes: 64, MaxValueBytes: 1},
	} {
		reader, err := Open(bytes.NewReader(data), int64(len(data)), limits)
		if err != nil {
			t.Fatal(err)
		}
		_, _, err = reader.Next()
		if err != ErrKeyTooLarge && err != ErrValueTooLarge {
			t.Fatalf("field refusal=%v", err)
		}
	}
}

func TestWriterRawAndShortErrorsAreSticky(t *testing.T) {
	sentinel := errors.New("sink refused")
	for _, test := range []struct {
		name   string
		result writeResult
		want   error
	}{
		{"raw error wins even with invalid count", writeResult{n: 999, err: sentinel}, sentinel},
		{"short nil write", writeResult{n: 1}, io.ErrShortWrite},
	} {
		t.Run(test.name, func(t *testing.T) {
			destination := &scriptedWriter{results: map[int]writeResult{2: test.result}}
			writer, err := NewWriter(destination, testLimits())
			if err != nil {
				t.Fatal(err)
			}
			if err := writer.Append(testEntry(t, "a", 1, internalkey.KindValue, "v")); err != test.want {
				t.Fatalf("Append error=%v want %v", err, test.want)
			}
			calls := destination.calls
			if err := writer.Append(testEntry(t, "b", 1, internalkey.KindValue, "later")); err != test.want || destination.calls != calls {
				t.Fatalf("terminal Append err=%v calls=%d want %d", err, destination.calls, calls)
			}
			if receipt, err := writer.Finish(); err != test.want || receipt != (Receipt{}) || destination.calls != calls {
				t.Fatalf("terminal Finish=(%+v,%v) calls=%d", receipt, err, destination.calls)
			}
		})
	}
}

func TestWriterFooterErrorDoesNotReturnReceipt(t *testing.T) {
	sentinel := errors.New("footer refused")
	destination := &scriptedWriter{results: map[int]writeResult{3: {n: 2, err: sentinel}}}
	writer, err := NewWriter(destination, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if err := writer.Append(testEntry(t, "a", 1, internalkey.KindValue, "v")); err != nil {
		t.Fatal(err)
	}
	if receipt, err := writer.Finish(); receipt != (Receipt{}) || err != sentinel {
		t.Fatalf("Finish=(%+v,%v)", receipt, err)
	}
	calls := destination.calls
	if receipt, err := writer.Finish(); receipt != (Receipt{}) || err != sentinel || destination.calls != calls {
		t.Fatalf("sticky Finish=(%+v,%v) calls=%d", receipt, err, destination.calls)
	}
}

func TestOpenRefusalsCoverExtentHeaderAndFooter(t *testing.T) {
	data, _ := writeRun(t, testLimits(), testEntry(t, "a", 1, internalkey.KindValue, "v"))
	if reader, err := Open(nil, int64(len(data)), testLimits()); reader != nil || err != ErrNilReader {
		t.Fatalf("nil ReaderAt=(%v,%v)", reader, err)
	}
	var typedNil *scriptedReaderAt
	if reader, err := Open(typedNil, int64(len(data)), testLimits()); reader != nil || err != ErrNilReader {
		t.Fatalf("typed nil ReaderAt=(%v,%v)", reader, err)
	}
	if _, err := Open(bytes.NewReader(data), -1, testLimits()); err != ErrNegativeExtent {
		t.Fatalf("negative extent error=%v", err)
	}
	if _, err := Open(bytes.NewReader(data[:minimumRunSize-1]), minimumRunSize-1, testLimits()); err != ErrTruncated {
		t.Fatalf("short envelope error=%v", err)
	}
	badHeader := bytes.Clone(data)
	badHeader[8] = 1
	if _, err := Open(bytes.NewReader(badHeader), int64(len(badHeader)), testLimits()); err != ErrInvalidHeader {
		t.Fatalf("bad header error=%v", err)
	}
	badFooter := bytes.Clone(data)
	badFooter[len(badFooter)-1] ^= 0x80
	if _, err := Open(bytes.NewReader(badFooter), int64(len(badFooter)), testLimits()); err != ErrInvalidFooter {
		t.Fatalf("bad footer error=%v", err)
	}
	if _, err := Open(bytes.NewReader(data), int64(len(data)), Limits{MaxRunBytes: uint64(len(data) - 1), MaxKeyBytes: internalkey.MaxEncodedKeyBytes}); err != ErrRunTooLarge {
		t.Fatalf("oversize extent error=%v", err)
	}
}

func TestReaderDetectsFrameAggregateAndCountCorruption(t *testing.T) {
	data, _ := writeRun(t, testLimits(), testEntry(t, "a", 2, internalkey.KindValue, "v2"), testEntry(t, "a", 1, internalkey.KindDeletion, ""))
	frameHeader := headerSize
	keyBytes := int(binary.LittleEndian.Uint32(data[frameHeader : frameHeader+4]))
	valueBytes := int(binary.LittleEndian.Uint64(data[frameHeader+4 : frameHeader+12]))
	firstFrameBytes := frameHeaderSize + keyBytes + valueBytes + frameTrailerSize
	badRecord := bytes.Clone(data)
	badRecord[frameHeader+frameHeaderSize+keyBytes] ^= 0x40
	if _, err := consumeRun(t, badRecord); err != ErrRecordChecksum {
		t.Fatalf("bad record error=%v", err)
	}

	badAggregate := bytes.Clone(data)
	footerOffset := len(badAggregate) - footerSize
	badAggregate[footerOffset+16] ^= 1
	binary.LittleEndian.PutUint32(badAggregate[footerOffset+20:], storagecrc32c.Checksum(badAggregate[footerOffset:footerOffset+20]))
	reader, err := Open(bytes.NewReader(badAggregate), int64(len(badAggregate)), testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if _, ok, err := reader.Next(); err != nil || !ok {
		t.Fatalf("aggregate prefix Next=(%t,%v)", ok, err)
	}
	if entry, ok, err := reader.Next(); err != ErrAggregateChecksum || ok || !zeroEntry(entry) {
		t.Fatalf("aggregate terminal Next=(%+v,%t,%v)", entry, ok, err)
	}
	if _, _, err := reader.Next(); err != ErrAggregateChecksum {
		t.Fatalf("aggregate sticky error=%v", err)
	}

	withPayload := bytes.Clone(data)
	footerOffset = len(withPayload) - footerSize
	withPayload = append(withPayload[:footerOffset], append([]byte{0x7f}, withPayload[footerOffset:]...)...)
	footerOffset++
	binary.LittleEndian.PutUint32(withPayload[footerOffset+20:footerOffset+24], storagecrc32c.Checksum(withPayload[footerOffset:footerOffset+20]))
	if _, err := consumeRun(t, withPayload); err != ErrUnexpectedPayload {
		t.Fatalf("unaccounted payload error=%v", err)
	}

	tooFew := bytes.Clone(data)
	footerOffset = len(tooFew) - footerSize
	binary.LittleEndian.PutUint64(tooFew[footerOffset+8:footerOffset+16], 0)
	binary.LittleEndian.PutUint32(tooFew[footerOffset+20:footerOffset+24], storagecrc32c.Checksum(tooFew[footerOffset:footerOffset+20]))
	if _, err := consumeRun(t, tooFew); err != ErrUnexpectedPayload {
		t.Fatalf("short footer count error=%v", err)
	}

	brokenLength := bytes.Clone(data)
	binary.LittleEndian.PutUint64(brokenLength[frameHeader+4:frameHeader+12], uint64(len(data)))
	reader, err = Open(bytes.NewReader(brokenLength), int64(len(brokenLength)), testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if _, ok, err := reader.Next(); err != ErrTruncated || ok {
		t.Fatalf("oversized framed extent Next=(%t,%v), frame bytes=%d", ok, err, firstFrameBytes)
	}
}

func TestReaderPreservesRawErrorsAndMakesNoReadsAfterTerminalState(t *testing.T) {
	data, _ := writeRun(t, testLimits(), testEntry(t, "a", 2, internalkey.KindValue, "prefix"), testEntry(t, "b", 1, internalkey.KindValue, "later"))
	sentinel := errors.New("reader refused")
	openFailure := &scriptedReaderAt{data: data, failAt: 1, err: sentinel}
	if reader, err := Open(openFailure, int64(len(data)), testLimits()); reader != nil || err != sentinel {
		t.Fatalf("Open raw failure=(%v,%v)", reader, err)
	}

	readFailure := &scriptedReaderAt{data: data, failAt: 7, err: sentinel}
	reader, err := Open(readFailure, int64(len(data)), testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if entry, ok, err := reader.Next(); err != nil || !ok || string(entry.Value) != "prefix" {
		t.Fatalf("reader prefix=(%+v,%t,%v)", entry, ok, err)
	}
	if entry, ok, err := reader.Next(); err != sentinel || ok || !zeroEntry(entry) {
		t.Fatalf("Next raw failure=(%+v,%t,%v)", entry, ok, err)
	}
	calls := readFailure.calls
	if _, ok, err := reader.Next(); err != sentinel || ok || readFailure.calls != calls {
		t.Fatalf("sticky raw Next=(%t,%v), calls=%d want %d", ok, err, readFailure.calls, calls)
	}

	badCount := &scriptedReaderAt{data: data, invalidAt: 1, invalidN: 999, err: sentinel}
	if _, err := Open(badCount, int64(len(data)), testLimits()); err != storageexactreadat.ErrInvalidReadSize {
		t.Fatalf("invalid read count precedence error=%v", err)
	}
}

func TestReaderMapsDeclaredExtentEOFToTruncation(t *testing.T) {
	data, _ := writeRun(t, testLimits(), testEntry(t, "a", 1, internalkey.KindValue, "v"))
	short := &scriptedReaderAt{data: data[:len(data)-1]}
	if reader, err := Open(short, int64(len(data)), testLimits()); reader != nil || err != ErrTruncated {
		t.Fatalf("short declared extent=(%v,%v)", reader, err)
	}
}

func FuzzOrderedRunRoundTrip(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 4, 5})
	f.Add([]byte{255, 0, 0, 255})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 64 {
			input = input[:64]
		}
		count := 0
		if len(input) > 0 {
			count = int(input[0] % 9)
		}
		entries := make([]memtable.Entry, count)
		for index := range entries {
			kind := internalkey.KindValue
			value := fmt.Sprintf("%x", input[(index+1)%max(1, len(input)):])
			if index%2 == 1 {
				kind = internalkey.KindDeletion
				value = ""
			}
			entries[index] = testEntry(t, fmt.Sprintf("k%02d", index), uint64(count-index), kind, value)
		}
		limits := Limits{MaxRunBytes: 1 << 20, MaxEntries: 16, MaxKeyBytes: 1024, MaxValueBytes: 1 << 16}
		data, receipt := writeRun(t, limits, entries...)
		reader, err := Open(bytes.NewReader(data), int64(len(data)), limits)
		if err != nil {
			t.Fatal(err)
		}
		for index, expected := range entries {
			got, ok, err := reader.Next()
			if err != nil || !ok || !bytes.Equal(got.InternalKey, expected.InternalKey) || !bytes.Equal(got.Value, expected.Value) {
				t.Fatalf("Next %d=(%+v,%t,%v) want %+v", index, got, ok, err, expected)
			}
		}
		if _, ok, err := reader.Next(); err != nil || ok {
			t.Fatalf("EOF=(%t,%v)", ok, err)
		}
		if got, ok := reader.Verified(); !ok || got != receipt {
			t.Fatalf("receipt=(%+v,%t), want %+v", got, ok, receipt)
		}
	})
}

func consumeRun(t *testing.T, data []byte) (Receipt, error) {
	t.Helper()
	reader, err := Open(bytes.NewReader(data), int64(len(data)), testLimits())
	if err != nil {
		return Receipt{}, err
	}
	for {
		_, ok, err := reader.Next()
		if err != nil {
			return Receipt{}, err
		}
		if !ok {
			receipt, verified := reader.Verified()
			if !verified {
				t.Fatal("successful EOF did not verify run")
			}
			return receipt, nil
		}
	}
}

func zeroEntry(entry memtable.Entry) bool {
	return len(entry.InternalKey) == 0 && len(entry.Value) == 0
}

func mathMaxInt64() uint64 { return uint64(^uint64(0) >> 1) }
