package storageleveldbwalfilerecovery

import (
	"bytes"
	"encoding/binary"
	"errors"
	"io"
	"reflect"
	"testing"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogreadblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-read-block"
	storageleveldblogreassembly "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly"
	storageleveldblogreplaystream "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-stream"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

type batchOperation struct {
	kind  byte
	key   []byte
	value []byte
}

func writeBatch(sequence uint64, operations ...batchOperation) []byte {
	wire := make([]byte, 12)
	binary.LittleEndian.PutUint64(wire[:8], sequence)
	binary.LittleEndian.PutUint32(wire[8:], uint32(len(operations)))
	for _, operation := range operations {
		wire = append(wire, operation.kind)
		wire = appendLengthPrefixed(wire, operation.key)
		if operation.kind == byte(storageleveldbwritebatch.Put) {
			wire = appendLengthPrefixed(wire, operation.value)
		}
	}
	return wire
}

func appendLengthPrefixed(wire, field []byte) []byte {
	length := uint64(len(field))
	for length >= 0x80 {
		wire = append(wire, byte(length)|0x80)
		length >>= 7
	}
	wire = append(wire, byte(length))
	return append(wire, field...)
}

func fullFrame(t *testing.T, offset int64, payload []byte) []byte {
	t.Helper()
	frame, err := storageleveldblogfragment.Encode(offset, storageleveldblogfragment.Full, payload)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

type traceReader struct {
	data       []byte
	failOffset int64
	failError  error
	calls      []int64
	sizes      []int
}

func (reader *traceReader) ReadAt(destination []byte, offset int64) (int, error) {
	reader.calls = append(reader.calls, offset)
	reader.sizes = append(reader.sizes, len(destination))
	if reader.failError != nil && offset == reader.failOffset {
		return 0, reader.failError
	}
	return bytes.NewReader(reader.data).ReadAt(destination, offset)
}

func testLimits() Limits {
	return Limits{MaxRecordBytes: 1 << 20, MaxOperations: 128, MaxFieldBytes: 1 << 20}
}

func TestRecoverAppliesOrderedBatchesAndTracksHighestNonemptySequence(t *testing.T) {
	first := writeBatch(10,
		batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("key"), value: []byte("old")},
		batchOperation{kind: byte(storageleveldbwritebatch.Delete), key: []byte("other")},
	)
	empty := writeBatch(500)
	later := writeBatch(12,
		batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("key"), value: []byte("new")},
		batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("empty"), value: []byte{}},
	)
	image := append(fullFrame(t, 0, first), fullFrame(t, int64(len(fullFrame(t, 0, first))), empty)...)
	image = append(image, fullFrame(t, int64(len(image)), later)...)
	source := &traceReader{data: image}
	got, err := Recover(source, int64(len(image)), testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if !got.HasSequence || got.LastSequence != 13 {
		t.Fatalf("high-water=(%d,%t), want 13/true", got.LastSequence, got.HasSequence)
	}
	if got.Run.Len() != 4 {
		t.Fatalf("frozen run length=%d, want 4", got.Run.Len())
	}
	if len(source.calls) != 1 || source.calls[0] != 0 || source.sizes[0] != len(image) {
		t.Fatalf("small file read calls=%v sizes=%v", source.calls, source.sizes)
	}
	entries := make(map[string]storagelsmversionedmemtable.Entry)
	entrySequences := make(map[string]uint64)
	for index := 0; index < got.Run.Len(); index++ {
		entry, ok := got.Run.EntryAt(index)
		if !ok {
			t.Fatalf("EntryAt(%d) missing", index)
		}
		decoded, err := internalkey.Decode(entry.InternalKey)
		if err != nil {
			t.Fatal(err)
		}
		userKey := string(decoded.UserKey)
		if _, exists := entries[userKey]; !exists || decoded.Sequence > entrySequences[userKey] {
			entries[userKey] = entry
			entrySequences[userKey] = decoded.Sequence
		}
	}
	key, err := internalkey.Decode(entries["key"].InternalKey)
	if err != nil || key.Sequence != 12 || key.Kind != internalkey.KindValue || string(entries["key"].Value) != "new" {
		t.Fatalf("latest key=%+v value=%q err=%v", key, entries["key"].Value, err)
	}
	deleted, err := internalkey.Decode(entries["other"].InternalKey)
	if err != nil || deleted.Kind != internalkey.KindDeletion || deleted.Sequence != 11 || entries["other"].Value != nil {
		t.Fatalf("tombstone=%+v value=%v err=%v", deleted, entries["other"].Value, err)
	}
	emptyKey, err := internalkey.Decode(entries["empty"].InternalKey)
	if err != nil || emptyKey.Sequence != 13 || emptyKey.Kind != internalkey.KindValue || len(entries["empty"].Value) != 0 {
		t.Fatalf("empty value=%x", entries["empty"].Value)
	}
}

func TestRecoverEmptyFileAndPresentSequenceZero(t *testing.T) {
	emptySource := &traceReader{}
	empty, err := Recover(emptySource, 0, testLimits())
	if err != nil || empty.Run.Len() != 0 || empty.HasSequence || empty.LastSequence != 0 || len(emptySource.calls) != 0 {
		t.Fatalf("empty file=(%+v,%v), reads=%v", empty, err, emptySource.calls)
	}
	zeroBatch := writeBatch(0, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("zero"), value: []byte("value")})
	image := fullFrame(t, 0, zeroBatch)
	got, err := Recover(&traceReader{data: image}, int64(len(image)), testLimits())
	if err != nil || !got.HasSequence || got.LastSequence != 0 || got.Run.Len() != 1 {
		t.Fatalf("sequence-zero recovery=(%+v,%v)", got, err)
	}
}

func TestRecoverEmptyBatchDoesNotAdvanceSequence(t *testing.T) {
	emptyBatch := fullFrame(t, 0, writeBatch(0))
	got, err := Recover(&traceReader{data: emptyBatch}, int64(len(emptyBatch)), testLimits())
	if err != nil || got.HasSequence || got.LastSequence != 0 || got.Run.Len() != 0 {
		t.Fatalf("empty batch recovery=(%+v,%v)", got, err)
	}
}

func TestRecoverWithEntryLimitAdmitsEmptyFileAtZero(t *testing.T) {
	source := &traceReader{}
	got, err := RecoverWithEntryLimit(source, 0, testLimits(), 0)
	if err != nil || !reflect.DeepEqual(got, Recovered{}) || len(source.calls) != 0 {
		t.Fatalf("zero-budget empty recovery=(%+v,%v), reads=%v", got, err, source.calls)
	}
	emptyBatch := fullFrame(t, 0, writeBatch(0))
	got, err = RecoverWithEntryLimit(&traceReader{data: emptyBatch}, int64(len(emptyBatch)), testLimits(), 0)
	if err != nil || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("zero-budget empty batch=(%+v,%v)", got, err)
	}
}

func TestRecoverWithEntryLimitRejectsOversizedBatchWithoutPrefix(t *testing.T) {
	payload := writeBatch(4,
		batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("a"), value: []byte("1")},
		batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("b"), value: []byte("2")},
		batchOperation{kind: byte(storageleveldbwritebatch.Delete), key: []byte("c")},
	)
	image := fullFrame(t, 0, payload)
	source := &traceReader{data: image}
	got, err := RecoverWithEntryLimit(source, int64(len(image)), testLimits(), 2)
	if err != ErrEntryLimit || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("oversized batch=(%+v,%v), want zero result and ErrEntryLimit", got, err)
	}
	if len(source.calls) != 1 {
		t.Fatalf("oversized batch reads=%v, want one record", source.calls)
	}
}

func TestRecoverWithEntryLimitRejectsCumulativeOverflowAndKeepsLegacyUnbounded(t *testing.T) {
	first := fullFrame(t, 0, writeBatch(10, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("first"), value: []byte("one")}))
	second := fullFrame(t, int64(len(first)), writeBatch(11, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("second"), value: []byte("two")}))
	image := append(append([]byte(nil), first...), second...)
	source := &traceReader{data: image}
	got, end, err := RecoverForAppendWithEntryLimit(source, int64(len(image)), testLimits(), 1)
	if err != ErrEntryLimit || end != 0 || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("cumulative overflow=(%+v,end=%d,err=%v), want zero result/end", got, end, err)
	}
	legacy, err := Recover(&traceReader{data: image}, int64(len(image)), testLimits())
	if err != nil || legacy.Run.Len() != 2 || !legacy.HasSequence || legacy.LastSequence != 11 {
		t.Fatalf("legacy recovery changed: (%+v,%v)", legacy, err)
	}
}

func TestRecoverWithEntryLimitChargesRepeatedInternalKeyOperations(t *testing.T) {
	operation := batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("same"), value: []byte("value")}
	first := fullFrame(t, 0, writeBatch(5, operation))
	second := fullFrame(t, int64(len(first)), writeBatch(5, operation))
	image := append(append([]byte(nil), first...), second...)
	bounded, err := RecoverWithEntryLimit(&traceReader{data: image}, int64(len(image)), testLimits(), 1)
	if err != ErrEntryLimit || !reflect.DeepEqual(bounded, Recovered{}) {
		t.Fatalf("repeated-key budget=(%+v,%v), want refusal without prefix", bounded, err)
	}
	legacy, err := Recover(&traceReader{data: image}, int64(len(image)), testLimits())
	if err != nil || legacy.Run.Len() != 1 {
		t.Fatalf("legacy repeated-key recovery=(%+v,%v), want one deduplicated internal key", legacy, err)
	}
}

func TestRecoverWithEntryLimitValidatesBatchBeforeBudget(t *testing.T) {
	valid := fullFrame(t, 0, writeBatch(5, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("prior"), value: []byte("private")}))
	invalid := fullFrame(t, int64(len(valid)), writeBatch(7, batchOperation{kind: 0x7f, key: []byte("bad")}))
	image := append(append([]byte(nil), valid...), invalid...)
	source := &traceReader{data: image}
	got, err := RecoverWithEntryLimit(source, int64(len(image)), testLimits(), 1)
	if err != storageleveldbwritebatch.ErrUnknownKind || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("invalid batch precedence=(%+v,%v), want WriteBatch validation error", got, err)
	}
	if len(source.calls) != 1 {
		t.Fatalf("invalid batch reads=%v, want only its containing record", source.calls)
	}
}

func TestRecoverWithEntryLimitPreservesRawReadError(t *testing.T) {
	deviceErr := errors.New("bounded replay device failure")
	source := &traceReader{failError: deviceErr}
	got, end, err := RecoverForAppendWithEntryLimit(source, storageleveldblogfragment.BlockBytes, testLimits(), 0)
	if err != deviceErr || end != 0 || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("raw bounded read error=(%+v,end=%d,err=%v)", got, end, err)
	}
}

func TestRecoverForAppendUsesLastAdmittedPhysicalRecord(t *testing.T) {
	high := fullFrame(t, 0, writeBatch(20, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("key"), value: []byte("high")}))
	lower := fullFrame(t, int64(len(high)), writeBatch(3, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("lower"), value: []byte("still admitted")}))
	image := append(append([]byte(nil), high...), lower...)
	got, end, err := RecoverForAppend(&traceReader{data: image}, int64(len(image)), testLimits())
	if err != nil || end != int64(len(image)) {
		t.Fatalf("append recovery=(%+v,end=%d,err=%v), want end=%d", got, end, err, len(image))
	}
	if !got.HasSequence || got.LastSequence != 20 || got.Run.Len() != 2 {
		t.Fatalf("append recovery high-water=%d/%t run=%d", got.LastSequence, got.HasSequence, got.Run.Len())
	}
	legacy, err := Recover(&traceReader{data: image}, int64(len(image)), testLimits())
	if err != nil || !reflect.DeepEqual(legacy, got) {
		t.Fatalf("Recover/RecoverForAppend result mismatch: legacy=%+v append=%+v err=%v", legacy, got, err)
	}
}

func TestRecoverForAppendCountsEmptyBatchesButNotEmptyFilesAsSequence(t *testing.T) {
	emptySource := &traceReader{}
	empty, end, err := RecoverForAppend(emptySource, 0, testLimits())
	if err != nil || end != 0 || !reflect.DeepEqual(empty, Recovered{}) || len(emptySource.calls) != 0 {
		t.Fatalf("empty append recovery=(%+v,end=%d,err=%v) reads=%v", empty, end, err, emptySource.calls)
	}

	first := fullFrame(t, 0, writeBatch(9, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("key"), value: []byte("value")}))
	emptyBatch := fullFrame(t, int64(len(first)), writeBatch(700))
	image := append(append([]byte(nil), first...), emptyBatch...)
	got, end, err := RecoverForAppend(&traceReader{data: image}, int64(len(image)), testLimits())
	if err != nil || end != int64(len(image)) || !got.HasSequence || got.LastSequence != 9 || got.Run.Len() != 1 {
		t.Fatalf("empty final batch=(%+v,end=%d,err=%v), want physical end %d and high-water 9", got, end, err, len(image))
	}

	onlyEmpty := fullFrame(t, 0, writeBatch(0))
	got, end, err = RecoverForAppend(&traceReader{data: onlyEmpty}, int64(len(onlyEmpty)), testLimits())
	if err != nil || end != int64(len(onlyEmpty)) || got.HasSequence || got.LastSequence != 0 || got.Run.Len() != 0 {
		t.Fatalf("only empty batch=(%+v,end=%d,err=%v)", got, end, err)
	}
}

func TestRecoverForAppendKeepsAdmittedPrefixBeforeQuietTornTail(t *testing.T) {
	valid := fullFrame(t, 0, writeBatch(4, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("kept"), value: []byte("value")}))
	image := append(append([]byte(nil), valid...), 0x01, 0x02)
	got, end, err := RecoverForAppend(&traceReader{data: image}, int64(len(image)), testLimits())
	if err != nil || end != int64(len(valid)) || end >= int64(len(image)) || !got.HasSequence || got.LastSequence != 4 || got.Run.Len() != 1 {
		t.Fatalf("torn-tail recovery=(%+v,end=%d,err=%v), prior end=%d file=%d", got, end, err, len(valid), len(image))
	}
}

func TestRecoverForAppendQuietlyDropsIncompleteFinalLogicalRecord(t *testing.T) {
	valid := fullFrame(t, 0, writeBatch(6, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("kept"), value: []byte("yes")}))
	partialBatch := writeBatch(7, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("partial"), value: []byte("no")})
	first, err := storageleveldblogfragment.Encode(int64(len(valid)), storageleveldblogfragment.First, partialBatch[:4])
	if err != nil {
		t.Fatal(err)
	}
	image := append(append([]byte(nil), valid...), first...)
	got, end, err := RecoverForAppend(&traceReader{data: image}, int64(len(image)), testLimits())
	if err != nil || end != int64(len(valid)) || !got.HasSequence || got.LastSequence != 6 || got.Run.Len() != 1 {
		t.Fatalf("incomplete logical tail=(%+v,end=%d,err=%v), admitted end=%d", got, end, err, len(valid))
	}
}

func TestRecoverFragmentedMultiBlockRecord(t *testing.T) {
	key := bytes.Repeat([]byte{0x6b}, 40_000)
	payload := writeBatch(7, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: key, value: []byte("large")})
	if len(payload) <= storageleveldblogfragment.MaxPayloadBytes {
		t.Fatalf("test payload length=%d did not require fragments", len(payload))
	}
	first, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.First, payload[:storageleveldblogfragment.MaxPayloadBytes])
	if err != nil || len(first) != storageleveldblogfragment.BlockBytes {
		t.Fatalf("first fragment=(%d,%v)", len(first), err)
	}
	last, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Last, payload[storageleveldblogfragment.MaxPayloadBytes:])
	if err != nil {
		t.Fatal(err)
	}
	image := append(first, last...)
	source := &traceReader{data: image}
	got, err := Recover(source, int64(len(image)), Limits{MaxRecordBytes: 1 << 20, MaxOperations: 1, MaxFieldBytes: 50_000})
	if err != nil || !got.HasSequence || got.LastSequence != 7 || got.Run.Len() != 1 {
		t.Fatalf("fragmented recovery=(%+v,%v)", got, err)
	}
	if !reflect.DeepEqual(source.calls, []int64{0, storageleveldblogfragment.BlockBytes}) {
		t.Fatalf("fragmented reads=%v", source.calls)
	}
	entry, ok := got.Run.EntryAt(0)
	decoded, decodeErr := internalkey.Decode(entry.InternalKey)
	if !ok || decodeErr != nil || !bytes.Equal(decoded.UserKey, key) || string(entry.Value) != "large" {
		t.Fatalf("fragmented run entry ok=%t keylen=%d value=%q err=%v", ok, len(decoded.UserKey), entry.Value, decodeErr)
	}
}

func TestRecoverReportAndRecordRefusalsReturnZeroAndStopReads(t *testing.T) {
	valid := fullFrame(t, 0, writeBatch(1, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("prior"), value: []byte("must remain private")}))
	bad := fullFrame(t, int64(len(valid)), writeBatch(2, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("bad"), value: []byte("bad frame")}))
	bad[0] ^= 0x80
	image := make([]byte, storageleveldblogfragment.BlockBytes*2)
	copy(image, append(valid, bad...))
	deviceErr := errors.New("later block must not be read")
	source := &traceReader{data: image, failOffset: storageleveldblogfragment.BlockBytes, failError: deviceErr}
	got, err := Recover(source, int64(len(image)), testLimits())
	var corruption *CorruptionError
	if !errors.Is(err, ErrLogCorruption) || !errors.As(err, &corruption) || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("corruption recovery=(%+v,%v)", got, err)
	}
	if corruption.Report.Kind != storageleveldblogreplaystream.PhysicalChecksum || len(source.calls) != 1 || source.calls[0] != 0 {
		t.Fatalf("report=%+v calls=%v", corruption.Report, source.calls)
	}

	oversizedKey := make([]byte, internalkey.MaxEncodedKeyBytes-internalkey.TagBytes+1)
	validFrame := fullFrame(t, 0, writeBatch(4, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("existing"), value: []byte("before")}))
	invalidBatch := writeBatch(4, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("existing"), value: []byte("after")}, batchOperation{kind: byte(storageleveldbwritebatch.Put), key: oversizedKey, value: []byte("too wide")})
	firstOffset := len(validFrame)
	firstPayloadLength := storageleveldblogfragment.BlockBytes - firstOffset - storageleveldblogfragment.HeaderBytes
	firstFragment, err := storageleveldblogfragment.Encode(int64(firstOffset), storageleveldblogfragment.First, invalidBatch[:firstPayloadLength])
	if err != nil {
		t.Fatal(err)
	}
	next := firstPayloadLength
	middleLength := min(storageleveldblogfragment.MaxPayloadBytes, len(invalidBatch)-next)
	middleFragment, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Middle, invalidBatch[next:next+middleLength])
	if err != nil {
		t.Fatal(err)
	}
	next += middleLength
	lastFragment, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Last, invalidBatch[next:])
	if err != nil {
		t.Fatal(err)
	}
	invalidImage := make([]byte, storageleveldblogfragment.BlockBytes*4)
	copy(invalidImage, validFrame)
	copy(invalidImage[firstOffset:], firstFragment)
	copy(invalidImage[storageleveldblogfragment.BlockBytes:], middleFragment)
	copy(invalidImage[storageleveldblogfragment.BlockBytes*2:], lastFragment)
	invalidSource := &traceReader{data: invalidImage, failOffset: storageleveldblogfragment.BlockBytes * 3, failError: deviceErr}
	limits := Limits{MaxRecordBytes: 1 << 20, MaxOperations: 4, MaxFieldBytes: 70_000}
	refused, end, err := RecoverForAppend(invalidSource, int64(len(invalidImage)), limits)
	if err != internalkey.ErrEncodedKeyTooLarge || !reflect.DeepEqual(refused, Recovered{}) || end != 0 {
		t.Fatalf("late semantic refusal=(%+v,end=%d,err=%v)", refused, end, err)
	}
	if !reflect.DeepEqual(invalidSource.calls, []int64{0, storageleveldblogfragment.BlockBytes, storageleveldblogfragment.BlockBytes * 2}) {
		t.Fatalf("semantic refusal read later block: %v", invalidSource.calls)
	}
}

func TestRecoverConstructorAndOperationErrorOrder(t *testing.T) {
	if got, err := Recover(nil, -1, Limits{MaxRecordBytes: -1, MaxOperations: -1}); err != storageexactreadat.ErrNilReader || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("nil source order=(%+v,%v)", got, err)
	}
	if got, err := Recover(&traceReader{}, -1, Limits{MaxRecordBytes: -1, MaxOperations: -1}); err != storageleveldblogreadblock.ErrNegativeFileSize || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("negative file size order=(%+v,%v)", got, err)
	}
	if got, err := Recover(&traceReader{}, 0, Limits{MaxRecordBytes: -1, MaxOperations: -1}); err != storageleveldblogreassembly.ErrNegativeLimit || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("lower constructor order=(%+v,%v)", got, err)
	}
	source := &traceReader{}
	if got, err := Recover(source, 0, Limits{MaxRecordBytes: 1, MaxOperations: -1}); err != storageleveldbwritebatch.ErrInvalidOperationLimit || !reflect.DeepEqual(got, Recovered{}) || len(source.calls) != 0 {
		t.Fatalf("operation limit order=(%+v,%v), reads=%v", got, err, source.calls)
	}
	if got, end, err := RecoverForAppend(nil, -1, Limits{MaxRecordBytes: -1, MaxOperations: -1}); err != storageexactreadat.ErrNilReader || end != 0 || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("nil append source=(%+v,end=%d,err=%v)", got, end, err)
	}
	if got, end, err := RecoverForAppend(&traceReader{}, -1, Limits{MaxRecordBytes: -1, MaxOperations: -1}); err != storageleveldblogreadblock.ErrNegativeFileSize || end != 0 || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("negative append file size=(%+v,end=%d,err=%v)", got, end, err)
	}
}

func TestRecoverExactShortReadError(t *testing.T) {
	source := &traceReader{data: []byte{1, 2, 3}}
	got, err := Recover(source, 10, testLimits())
	if err != io.EOF || !reflect.DeepEqual(got, Recovered{}) {
		t.Fatalf("short I/O=(%+v,%v)", got, err)
	}
}

func FuzzRecover(f *testing.F) {
	f.Add([]byte{}, int16(8), uint32(128))
	f.Add(writeBatch(0), int16(0), uint32(0))
	f.Add([]byte{0xff}, int16(1), uint32(1))
	f.Fuzz(func(t *testing.T, image []byte, maxOperations int16, maxFieldBytes uint32) {
		if len(image) > storageleveldblogfragment.BlockBytes*2 || maxFieldBytes > 4096 {
			t.Skip()
		}
		got, err := Recover(bytes.NewReader(image), int64(len(image)), Limits{
			MaxRecordBytes: storageleveldblogfragment.MaxPayloadBytes,
			MaxOperations:  int(maxOperations),
			MaxFieldBytes:  maxFieldBytes,
		})
		if err != nil && !reflect.DeepEqual(got, Recovered{}) {
			t.Fatalf("refusal leaked recovered prefix: %+v, %v", got, err)
		}
	})
}

func FuzzRecoverWithEntryLimit(f *testing.F) {
	f.Add(uint8(0), uint8(0), false)
	f.Add(uint8(3), uint8(3), false)
	f.Add(uint8(4), uint8(1), false)
	f.Add(uint8(2), uint8(7), true)
	f.Fuzz(func(t *testing.T, rawCount, rawBudget uint8, invalidSpan bool) {
		count := int(rawCount % 8)
		budget := uint64(rawBudget % 9)
		sequence := uint64(16)
		if invalidSpan {
			if count < 2 {
				count = 2
			}
			sequence = internalkey.MaxSequence
		}
		operations := make([]batchOperation, count)
		for index := range operations {
			operations[index] = batchOperation{
				kind:  byte(storageleveldbwritebatch.Put),
				key:   []byte{byte('a' + index%2)},
				value: []byte{byte(index)},
			}
		}
		image := fullFrame(t, 0, writeBatch(sequence, operations...))
		legacy, legacyErr := Recover(bytes.NewReader(image), int64(len(image)), testLimits())
		bounded, boundedErr := RecoverWithEntryLimit(bytes.NewReader(image), int64(len(image)), testLimits(), budget)
		appendBounded, appendEnd, appendErr := RecoverForAppendWithEntryLimit(bytes.NewReader(image), int64(len(image)), testLimits(), budget)
		if invalidSpan {
			if legacyErr == nil ||
				boundedErr != legacyErr || appendErr != legacyErr ||
				!reflect.DeepEqual(bounded, Recovered{}) ||
				!reflect.DeepEqual(appendBounded, Recovered{}) || appendEnd != 0 {
				t.Fatalf("invalid sequence span results legacy=(%+v,%v), bounded=(%+v,%v), append=(%+v,%d,%v)", legacy, legacyErr, bounded, boundedErr, appendBounded, appendEnd, appendErr)
			}
			return
		}
		if legacyErr != nil {
			t.Fatalf("generated valid batch refused by legacy recovery: %v", legacyErr)
		}
		if uint64(count) > budget {
			if boundedErr != ErrEntryLimit || appendErr != ErrEntryLimit ||
				!reflect.DeepEqual(bounded, Recovered{}) ||
				!reflect.DeepEqual(appendBounded, Recovered{}) || appendEnd != 0 {
				t.Fatalf("over-budget results bounded=(%+v,%v), append=(%+v,%d,%v)", bounded, boundedErr, appendBounded, appendEnd, appendErr)
			}
			return
		}
		if boundedErr != nil || appendErr != nil || appendEnd != int64(len(image)) ||
			!reflect.DeepEqual(bounded, legacy) || !reflect.DeepEqual(appendBounded, legacy) {
			t.Fatalf("admitted results legacy=(%+v,%v), bounded=(%+v,%v), append=(%+v,%d,%v)", legacy, legacyErr, bounded, boundedErr, appendBounded, appendEnd, appendErr)
		}
	})
}
