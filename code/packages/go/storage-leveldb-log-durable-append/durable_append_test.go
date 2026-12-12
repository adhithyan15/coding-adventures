package storageleveldblogdurableappend

import (
	"bytes"
	"errors"
	"math"
	"os"
	"path/filepath"
	"testing"

	storageexactwriteat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogrecordplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-plan"
	storageleveldblogrecordwrite "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-record-write"
	storageleveldblogreplayrecords "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-replay-records"
)

var errInjected = errors.New("injected device failure")

type writeCall struct {
	offset int64
	data   []byte
	count  int
	err    error
}

type memorySyncWriter struct {
	pending      []byte
	durable      []byte
	calls        []writeCall
	syncCalls    int
	failCall     int
	failCount    int
	failErr      error
	syncErr      error
	syncPersists bool
}

func newMemorySyncWriter(durable []byte) *memorySyncWriter {
	copyOfDurable := bytes.Clone(durable)
	return &memorySyncWriter{pending: bytes.Clone(copyOfDurable), durable: copyOfDurable}
}

func (writer *memorySyncWriter) WriteAt(data []byte, offset int64) (int, error) {
	callNumber := len(writer.calls) + 1
	count, err := len(data), error(nil)
	if callNumber == writer.failCall {
		count, err = writer.failCount, writer.failErr
	}
	writer.calls = append(writer.calls, writeCall{offset: offset, data: bytes.Clone(data), count: count, err: err})
	if count >= 0 && count <= len(data) {
		end := int(offset) + count
		if offset >= 0 && end >= int(offset) {
			if end > len(writer.pending) {
				writer.pending = append(writer.pending, make([]byte, end-len(writer.pending))...)
			}
			copy(writer.pending[int(offset):end], data[:count])
		}
	}
	return count, err
}

func (writer *memorySyncWriter) Sync() error {
	writer.syncCalls++
	if writer.syncErr != nil && !writer.syncPersists {
		return writer.syncErr
	}
	writer.durable = bytes.Clone(writer.pending)
	return writer.syncErr
}

func TestAppendNoEffectRefusalsPrecedePhysicalWrites(t *testing.T) {
	receipt, err := Append(nil, 0, nil)
	_, nilErr := storageleveldblogrecordwrite.Append(nil, 0, nil)
	if receipt != (Receipt{Stage: StageNoEffects}) || err != nilErr {
		t.Fatalf("nil interface=(%+v,%v)", receipt, err)
	}
	if err != nilErr {
		t.Fatalf("nil writer did not preserve exact lower error: %v != %v", err, nilErr)
	}

	for _, test := range []struct {
		name   string
		offset int64
		want   error
	}{
		{"negative offset", -1, storageleveldblogrecordplan.ErrNegativeOffset},
		{"signed extent overflow", math.MaxInt64 - 1, storageleveldblogrecordplan.ErrExtentOverflow},
	} {
		t.Run(test.name, func(t *testing.T) {
			writer := newMemorySyncWriter(nil)
			receipt, err := Append(writer, test.offset, nil)
			if receipt != (Receipt{Stage: StageNoEffects}) || err != test.want || len(writer.calls) != 0 || writer.syncCalls != 0 {
				t.Fatalf("preflight=(%+v,%v), writes=%d syncs=%d", receipt, err, len(writer.calls), writer.syncCalls)
			}
		})
	}
}

func TestAppendSuccessfulEmptyAndSplitRecordsSyncOnce(t *testing.T) {
	for _, test := range []struct {
		name    string
		offset  int64
		payload []byte
	}{
		{"empty full record", 0, nil},
		{"one block full", 19, []byte("record")},
		{"zero length FIRST at block tail", storageleveldblogfragment.BlockBytes - storageleveldblogfragment.HeaderBytes, []byte("x")},
		{"trailer plus all fragment kinds", storageleveldblogfragment.BlockBytes - 3, bytes.Repeat([]byte{0xa7}, 2*storageleveldblogfragment.MaxPayloadBytes+17)},
	} {
		t.Run(test.name, func(t *testing.T) {
			writer := newMemorySyncWriter(nil)
			receipt, err := Append(writer, test.offset, test.payload)
			plan, planErr := storageleveldblogrecordplan.New(test.offset, int64(len(test.payload)))
			if planErr != nil {
				t.Fatal(planErr)
			}
			if err != nil || receipt != (Receipt{Stage: StageDurable, End: plan.End()}) || writer.syncCalls != 1 {
				t.Fatalf("Append=(%+v,%v), sync calls=%d, want end=%d", receipt, err, writer.syncCalls, plan.End())
			}
			wantCalls := plannedCalls(t, plan, test.payload)
			if len(writer.calls) != len(wantCalls) {
				t.Fatalf("physical calls=%d, want %d", len(writer.calls), len(wantCalls))
			}
			for index, expected := range wantCalls {
				if writer.calls[index].offset != expected.offset || !bytes.Equal(writer.calls[index].data, expected.data) || writer.calls[index].count != len(expected.data) || writer.calls[index].err != nil {
					t.Fatalf("call %d=%+v, want offset=%d data=%x", index+1, writer.calls[index], expected.offset, expected.data)
				}
			}
			if !bytes.Equal(writer.pending, writer.durable) {
				t.Fatal("successful sync did not make pending bytes durable")
			}
			records := replayAt(t, writer.durable, test.offset, int64(len(test.payload)))
			if len(records) != 1 || !bytes.Equal(records[0], test.payload) {
				t.Fatalf("cold replay records=%d, want one record matching payload", len(records))
			}
		})
	}
}

func TestAppendEmptyRecordAcrossEveryBlockRemainder(t *testing.T) {
	for remainder := int64(0); remainder < storageleveldblogfragment.BlockBytes; remainder++ {
		writer := &traceOnlyWriter{}
		plan, err := storageleveldblogrecordplan.New(remainder, 0)
		if err != nil {
			t.Fatal(err)
		}
		receipt, err := Append(writer, remainder, nil)
		if err != nil || receipt != (Receipt{Stage: StageDurable, End: plan.End()}) || writer.syncCalls != 1 {
			t.Fatalf("remainder %d append=(%+v,%v), sync=%d", remainder, receipt, err, writer.syncCalls)
		}
		calls := plannedCalls(t, plan, nil)
		if len(writer.calls) != len(calls) {
			t.Fatalf("remainder %d calls=%d, want %d", remainder, len(writer.calls), len(calls))
		}
		for index, expected := range calls {
			if writer.calls[index].offset != expected.offset || !bytes.Equal(writer.calls[index].data, expected.data) {
				t.Fatalf("remainder %d call %d mismatch", remainder, index+1)
			}
		}
	}
}

func TestAppendStopsAtEachWriteRefusalAndPreservesCause(t *testing.T) {
	payload := bytes.Repeat([]byte{0x5c}, 2*storageleveldblogfragment.MaxPayloadBytes+17)
	offset := int64(storageleveldblogfragment.BlockBytes - 3)
	plan, err := storageleveldblogrecordplan.New(offset, int64(len(payload)))
	if err != nil {
		t.Fatal(err)
	}
	calls := plannedCalls(t, plan, payload)
	for callIndex, planned := range calls {
		for _, mode := range []struct {
			name  string
			count int
		}{
			{"before-write", 0},
			{"partial-write", len(planned.data) / 2},
			{"full-write-with-error", len(planned.data)},
		} {
			t.Run(mode.name+"/call-"+itoa(callIndex+1), func(t *testing.T) {
				writer := newMemorySyncWriter(nil)
				writer.failCall = callIndex + 1
				writer.failCount = mode.count
				writer.failErr = errInjected
				receipt, err := Append(writer, offset, payload)
				if receipt != (Receipt{Stage: StageWriteAttempted}) || err != errInjected || writer.syncCalls != 0 || len(writer.calls) != callIndex+1 {
					t.Fatalf("write refusal=(%+v,%v), calls=%d syncs=%d", receipt, err, len(writer.calls), writer.syncCalls)
				}
				for prior := 0; prior < callIndex; prior++ {
					if writer.calls[prior].offset != calls[prior].offset || !bytes.Equal(writer.calls[prior].data, calls[prior].data) || writer.calls[prior].count != len(calls[prior].data) || writer.calls[prior].err != nil {
						t.Fatalf("prior call %d was not complete: %+v", prior+1, writer.calls[prior])
					}
				}
				attempt := writer.calls[callIndex]
				if attempt.offset != planned.offset || !bytes.Equal(attempt.data, planned.data) || attempt.count != mode.count || attempt.err != errInjected {
					t.Fatalf("fault call=%+v, want offset=%d count=%d", attempt, planned.offset, mode.count)
				}
			})
		}
	}
}

func TestAppendClassifiesExactWriterContractRefusalsAsAttempts(t *testing.T) {
	for _, test := range []struct {
		name  string
		count func(int) int
		err   error
		want  error
	}{
		{"short count", func(n int) int { return n - 1 }, nil, storageexactwriteat.ErrShortWrite},
		{"invalid count", func(n int) int { return n + 1 }, nil, storageexactwriteat.ErrInvalidWriteSize},
		{"underlying error", func(int) int { return 0 }, errInjected, errInjected},
	} {
		t.Run(test.name, func(t *testing.T) {
			writer := newMemorySyncWriter(nil)
			writer.failCall = 1
			writer.failCount = test.count(8)
			writer.failErr = test.err
			receipt, err := Append(writer, 0, []byte("x"))
			if receipt != (Receipt{Stage: StageWriteAttempted}) || err != test.want || len(writer.calls) != 1 || writer.syncCalls != 0 {
				t.Fatalf("contract refusal=(%+v,%v), calls=%d syncs=%d", receipt, err, len(writer.calls), writer.syncCalls)
			}
		})
	}
}

func TestAppendDelegatesTypedNilWriterBehavior(t *testing.T) {
	var writer *typedNilSyncWriter
	var combined SyncWriter = writer
	receipt, err := Append(combined, 0, []byte("x"))
	if receipt != (Receipt{Stage: StageWriteAttempted}) || err != errTypedNilWriter || typedNilSyncCalls != 0 {
		t.Fatalf("typed nil=(%+v,%v), sync calls=%d", receipt, err, typedNilSyncCalls)
	}
}

func TestAppendSyncFailureRetainsKnownEndAndExactCause(t *testing.T) {
	payload := []byte("complete before sync")
	plan, err := storageleveldblogrecordplan.New(0, int64(len(payload)))
	if err != nil {
		t.Fatal(err)
	}
	for _, persist := range []bool{false, true} {
		t.Run(map[bool]string{false: "sync-before-durability", true: "sync-lost-ack-after-durability"}[persist], func(t *testing.T) {
			writer := newMemorySyncWriter(nil)
			writer.syncErr = errInjected
			writer.syncPersists = persist
			receipt, err := Append(writer, 0, payload)
			if receipt != (Receipt{Stage: StageSyncUncertain, End: plan.End()}) || err != errInjected || writer.syncCalls != 1 {
				t.Fatalf("sync refusal=(%+v,%v), sync calls=%d", receipt, err, writer.syncCalls)
			}
			if !persist && len(writer.durable) != 0 {
				t.Fatal("failed pre-durability Sync changed durable image")
			}
			if persist {
				records := replayAt(t, writer.durable, 0, int64(len(payload)))
				if len(records) != 1 || !bytes.Equal(records[0], payload) {
					t.Fatal("lost sync acknowledgement did not retain complete record")
				}
			} else if records := replayAt(t, writer.durable, 0, int64(len(payload))); len(records) != 0 {
				t.Fatalf("record appeared durable before Sync: %d records", len(records))
			}
		})
	}
}

func TestAppendRetryUsesOnlyColdDurableBytes(t *testing.T) {
	first := []byte("old durable record")
	second := []byte("retry after an interrupted write")
	writer := newMemorySyncWriter(nil)
	firstReceipt, err := Append(writer, 0, first)
	if err != nil || firstReceipt.Stage != StageDurable {
		t.Fatalf("first append=(%+v,%v)", firstReceipt, err)
	}
	writer.failCall = len(writer.calls) + 1
	writer.failCount = 3
	writer.failErr = errInjected
	failed, err := Append(writer, firstReceipt.End, second)
	if failed != (Receipt{Stage: StageWriteAttempted}) || err != errInjected || writer.syncCalls != 1 {
		t.Fatalf("interrupted append=(%+v,%v), sync calls=%d", failed, err, writer.syncCalls)
	}

	cold := newMemorySyncWriter(writer.durable)
	retried, err := Append(cold, firstReceipt.End, second)
	if err != nil || retried.Stage != StageDurable {
		t.Fatalf("retry=(%+v,%v)", retried, err)
	}
	if records := replayAt(t, cold.durable, 0, int64(len(first))); len(records) != 1 || !bytes.Equal(records[0], first) {
		t.Fatal("first durable record changed after retry")
	}
	if records := replayAt(t, cold.durable, firstReceipt.End, int64(len(second))); len(records) != 1 || !bytes.Equal(records[0], second) {
		t.Fatal("retried record did not cold-replay")
	}
}

func TestAppendUsesRealFileAndSync(t *testing.T) {
	file, err := os.CreateTemp(t.TempDir(), "durable-log-*.log")
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()

	payload := []byte{0, 'r', 0xff, 'e', 'c'}
	receipt, err := Append(file, 0, payload)
	if err != nil || receipt.Stage != StageDurable {
		t.Fatalf("file append=(%+v,%v)", receipt, err)
	}
	image, err := os.ReadFile(filepath.Clean(file.Name()))
	if err != nil {
		t.Fatal(err)
	}
	if int64(len(image)) != receipt.End {
		t.Fatalf("file length=%d, receipt end=%d", len(image), receipt.End)
	}
	if records := replayAt(t, image, 0, int64(len(payload))); len(records) != 1 || !bytes.Equal(records[0], payload) {
		t.Fatal("synced file record did not cold-replay")
	}
}

func FuzzAppend(f *testing.F) {
	f.Add(int64(0), []byte{}, uint8(0), false)
	f.Add(int64(storageleveldblogfragment.BlockBytes-3), []byte("cross block"), uint8(2), false)
	f.Add(int64(storageleveldblogfragment.BlockBytes-storageleveldblogfragment.HeaderBytes), []byte("x"), uint8(6), true)
	f.Add(int64(math.MaxInt64), []byte{}, uint8(0), false)
	f.Fuzz(func(t *testing.T, offset int64, payload []byte, fault uint8, syncPersists bool) {
		// The in-memory persistence model uses a flat slice. Extreme signed
		// offsets are covered by a directed no-effect test rather than asking
		// this fuzz helper to allocate a sparse multi-gigabyte image.
		if len(payload) > 8192 || offset > 1<<20 || offset < -(1<<20) {
			t.Skip()
		}
		plan, planErr := storageleveldblogrecordplan.New(offset, int64(len(payload)))
		writer := newMemorySyncWriter(nil)
		if fault >= 1 && fault <= 5 && planErr == nil {
			calls := plannedCalls(t, plan, payload)
			if len(calls) > 0 {
				writer.failCall = int(fault)%len(calls) + 1
				switch fault % 5 {
				case 1:
					writer.failCount, writer.failErr = 0, errInjected
				case 2:
					writer.failCount, writer.failErr = len(calls[writer.failCall-1].data)/2, errInjected
				case 3:
					writer.failCount, writer.failErr = len(calls[writer.failCall-1].data), errInjected
				case 4:
					writer.failCount, writer.failErr = len(calls[writer.failCall-1].data)-1, nil
				case 0:
					writer.failCount, writer.failErr = len(calls[writer.failCall-1].data)+1, nil
				}
			}
		} else if fault == 6 {
			writer.syncErr = errInjected
			writer.syncPersists = syncPersists
		}

		receipt, err := Append(writer, offset, payload)
		if planErr != nil {
			if receipt != (Receipt{Stage: StageNoEffects}) || err != planErr || len(writer.calls) != 0 || writer.syncCalls != 0 {
				t.Fatalf("invalid extent=(%+v,%v), calls=%d syncs=%d", receipt, err, len(writer.calls), writer.syncCalls)
			}
			return
		}
		if err == nil {
			if receipt != (Receipt{Stage: StageDurable, End: plan.End()}) || writer.syncCalls != 1 {
				t.Fatalf("durable append=(%+v,%v), syncs=%d", receipt, err, writer.syncCalls)
			}
			records := replayAt(t, writer.durable, offset, int64(len(payload)))
			if len(records) != 1 || !bytes.Equal(records[0], payload) {
				t.Fatal("durable append did not cold-replay")
			}
			return
		}
		if writer.syncCalls > 0 {
			if receipt != (Receipt{Stage: StageSyncUncertain, End: plan.End()}) || writer.syncCalls != 1 || err != errInjected {
				t.Fatalf("uncertain append=(%+v,%v), syncs=%d", receipt, err, writer.syncCalls)
			}
			return
		}
		if receipt != (Receipt{Stage: StageWriteAttempted}) || len(writer.calls) == 0 {
			t.Fatalf("write refusal=(%+v,%v), calls=%d", receipt, err, len(writer.calls))
		}
	})
}

func TestAppendErrorWithoutWriteStillReportsNoEffects(t *testing.T) {
	writer := newMemorySyncWriter(nil)
	receipt, err := Append(writer, math.MaxInt64, nil)
	if receipt.Stage != StageNoEffects || err != storageleveldblogrecordplan.ErrExtentOverflow || len(writer.calls) != 0 || writer.syncCalls != 0 {
		t.Fatalf("overflow append=(%+v,%v), calls=%d syncs=%d", receipt, err, len(writer.calls), writer.syncCalls)
	}
}

type plannedWrite struct {
	offset int64
	data   []byte
}

var (
	errTypedNilWriter = errors.New("typed nil WriteAt")
	typedNilSyncCalls int
)

type typedNilSyncWriter struct{}

func (*typedNilSyncWriter) WriteAt([]byte, int64) (int, error) { return 0, errTypedNilWriter }
func (*typedNilSyncWriter) Sync() error {
	typedNilSyncCalls++
	return nil
}

type traceOnlyWriter struct {
	calls     []writeCall
	syncCalls int
}

func (writer *traceOnlyWriter) WriteAt(data []byte, offset int64) (int, error) {
	writer.calls = append(writer.calls, writeCall{offset: offset, data: bytes.Clone(data), count: len(data)})
	return len(data), nil
}

func (writer *traceOnlyWriter) Sync() error {
	writer.syncCalls++
	return nil
}

func plannedCalls(t *testing.T, plan storageleveldblogrecordplan.Plan, payload []byte) []plannedWrite {
	t.Helper()
	var calls []plannedWrite
	cursor := plan.Cursor()
	for {
		instruction, ok := cursor.Next()
		if !ok {
			break
		}
		if instruction.PaddingBytes > 0 {
			calls = append(calls, plannedWrite{offset: instruction.PaddingOffset, data: make([]byte, int(instruction.PaddingBytes))})
		}
		start := int(instruction.PayloadOffset)
		end := start + int(instruction.PayloadLength)
		frame, err := storageleveldblogfragment.Encode(instruction.Offset%storageleveldblogfragment.BlockBytes, instruction.Type, payload[start:end])
		if err != nil {
			t.Fatal(err)
		}
		calls = append(calls, plannedWrite{offset: instruction.Offset, data: frame})
	}
	return calls
}

func replayAt(t *testing.T, image []byte, offset, payloadLength int64) [][]byte {
	t.Helper()
	plan, err := storageleveldblogrecordplan.New(offset, payloadLength)
	if err != nil {
		t.Fatal(err)
	}
	replayer, err := storageleveldblogreplayrecords.New(int(payloadLength + 1))
	if err != nil {
		t.Fatal(err)
	}
	var records [][]byte
	cursor := plan.Cursor()
	for {
		instruction, ok := cursor.Next()
		if !ok {
			break
		}
		if instruction.PaddingBytes > 0 {
			start := int(instruction.PaddingOffset)
			end := start + int(instruction.PaddingBytes)
			if end > len(image) || !bytes.Equal(image[start:end], make([]byte, int(instruction.PaddingBytes))) {
				t.Fatalf("cold image has incorrect padding at %d", instruction.PaddingOffset)
			}
		}
		frameStart := int(instruction.Offset)
		frameBytes := storageleveldblogfragment.HeaderBytes + int(instruction.PayloadLength)
		frameEnd := frameStart + frameBytes
		if frameStart < 0 || frameEnd > len(image) {
			return records
		}
		fragment, consumed, err := storageleveldblogfragment.Decode(instruction.Offset%storageleveldblogfragment.BlockBytes, image[frameStart:frameEnd])
		if err != nil || consumed != frameBytes {
			return records
		}
		outcome, err := replayer.Feed(instruction.Offset, fragment)
		if err != nil {
			t.Fatalf("replay Feed at %d: %v", instruction.Offset, err)
		}
		if outcome.Complete {
			records = append(records, bytes.Clone(outcome.Bytes))
		}
	}
	return records
}

func itoa(value int) string {
	if value == 0 {
		return "0"
	}
	var digits [20]byte
	position := len(digits)
	for value > 0 {
		position--
		digits[position] = byte('0' + value%10)
		value /= 10
	}
	return string(digits[position:])
}
