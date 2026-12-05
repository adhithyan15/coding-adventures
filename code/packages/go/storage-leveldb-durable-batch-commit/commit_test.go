package storageleveldbdurablebatchcommit

import (
	"bytes"
	"encoding/binary"
	"errors"
	"io"
	"os"
	"reflect"
	"testing"

	storageleveldblengthprefixed "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed"
	storageleveldblogdurableappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-durable-append"
	storageleveldbsequencespan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-sequence-span"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

var errInjected = errors.New("injected durable publication failure")

type observingWriter struct {
	working       []byte
	durable       []byte
	table         *storagelsmversionedmemtable.Memtable
	key           []byte
	events        []string
	writeErr      error
	syncErr       error
	priorSequence uint64
	priorValue    []byte
	hasPrior      bool
}

func (writer *observingWriter) WriteAt(payload []byte, offset int64) (int, error) {
	writer.events = append(writer.events, "write")
	writer.assertNotVisible()
	if writer.writeErr != nil {
		return 0, writer.writeErr
	}
	if offset < 0 {
		return 0, errors.New("negative offset")
	}
	end := int(offset) + len(payload)
	if end > len(writer.working) {
		writer.working = append(writer.working, make([]byte, end-len(writer.working))...)
	}
	copy(writer.working[int(offset):end], payload)
	return len(payload), nil
}

func (writer *observingWriter) Sync() error {
	writer.events = append(writer.events, "sync")
	writer.assertNotVisible()
	if writer.syncErr != nil {
		return writer.syncErr
	}
	writer.durable = append([]byte(nil), writer.working...)
	return nil
}

func (writer *observingWriter) assertNotVisible() {
	if writer.table == nil || len(writer.key) == 0 {
		return
	}
	result, err := writer.table.Get(writer.key, storagesequenceMax)
	if writer.hasPrior {
		if err != nil || result.Kind != storagelsmversionedmemtable.ReadValue || result.Sequence != writer.priorSequence || !bytes.Equal(result.Value, writer.priorValue) {
			panic("prepared revision changed before append Sync")
		}
		return
	}
	if err != nil || result.Kind != storagelsmversionedmemtable.ReadMissing {
		panic("prepared revision became visible before append Sync")
	}
}

func testLimits() storageleveldbwalfilerecovery.Limits {
	return storageleveldbwalfilerecovery.Limits{MaxRecordBytes: 1 << 20, MaxOperations: 64, MaxFieldBytes: 1 << 16}
}

func TestPrepareOwnsCanonicalWireAndApplyPlanUntilDurablePublication(t *testing.T) {
	key := []byte("key")
	value := []byte("new")
	operations := []storageleveldbwritebatch.Operation{
		{Kind: storageleveldbwritebatch.Put, Key: key, Value: value},
		{Kind: storageleveldbwritebatch.Delete, Key: []byte("gone")},
		{Kind: storageleveldbwritebatch.Put, Key: []byte("key"), Value: []byte("last")},
	}
	prepared, err := Prepare(10, operations, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if prepared.Span() != (storageleveldbsequencespan.Span{First: 10, Last: 12, Present: true}) {
		t.Fatalf("prepared span=%+v", prepared.Span())
	}
	key[0], value[0] = 'X', 'X'
	operations[2].Value[0] = 'X'
	for index := range operations {
		operations[index].Key = []byte("changed")
		operations[index].Value = []byte("changed")
	}

	table := storagelsmversionedmemtable.New()
	if err := table.Put([]byte("key"), []byte("old"), 1); err != nil {
		t.Fatal(err)
	}
	writer := &observingWriter{table: table, key: []byte("key"), priorSequence: 1, priorValue: []byte("old"), hasPrior: true}
	receipt, err := Publish(writer, 0, table, prepared)
	if err != nil || receipt.Stage != storageleveldblogdurableappend.StageDurable {
		t.Fatalf("Publish=(%+v,%v)", receipt, err)
	}
	if !reflect.DeepEqual(writer.events, []string{"write", "sync"}) {
		t.Fatalf("durable order=%v", writer.events)
	}
	if len(writer.durable) == 0 || !bytes.Equal(writer.working, writer.durable) {
		t.Fatal("durable append bytes missing")
	}
	got, err := table.Get([]byte("key"), storagesequenceMax)
	if err != nil || got.Kind != storagelsmversionedmemtable.ReadValue || got.Sequence != 12 || !bytes.Equal(got.Value, []byte("last")) {
		t.Fatalf("published value=%+v err=%v", got, err)
	}
	deleted, err := table.Get([]byte("gone"), storagesequenceMax)
	if err != nil || deleted.Kind != storagelsmversionedmemtable.ReadDeleted || deleted.Sequence != 11 {
		t.Fatalf("published tombstone=%+v err=%v", deleted, err)
	}

	recovered, err := storageleveldbwalfilerecovery.Recover(bytes.NewReader(writer.durable), int64(len(writer.durable)), testLimits())
	if err != nil || !recovered.HasSequence || recovered.LastSequence != 12 || recovered.Run.Len() != 3 {
		t.Fatalf("cold recovery=(%+v,%v)", recovered, err)
	}
}

func TestPublishWriteFailurePreservesExactErrorAndDoesNotApply(t *testing.T) {
	prepared, err := Prepare(20, []storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("v")}}, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	table := storagelsmversionedmemtable.New()
	writer := &observingWriter{table: table, key: []byte("k"), writeErr: errInjected}
	receipt, err := Publish(writer, 0, table, prepared)
	if err != errInjected || receipt.Stage != storageleveldblogdurableappend.StageWriteAttempted {
		t.Fatalf("failure=(%+v,%v)", receipt, err)
	}
	if !reflect.DeepEqual(writer.events, []string{"write"}) || table.Len() != 0 {
		t.Fatalf("failed write effects=%v table=%d", writer.events, table.Len())
	}
}

func TestPublishSyncFailurePreservesExactErrorAndDoesNotApply(t *testing.T) {
	prepared, err := Prepare(30, []storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("v")}}, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	table := storagelsmversionedmemtable.New()
	writer := &observingWriter{table: table, key: []byte("k"), syncErr: errInjected}
	receipt, err := Publish(writer, 0, table, prepared)
	if err != errInjected || receipt.Stage != storageleveldblogdurableappend.StageSyncUncertain || receipt.End <= 0 {
		t.Fatalf("failure=(%+v,%v)", receipt, err)
	}
	if !reflect.DeepEqual(writer.events, []string{"write", "sync"}) || table.Len() != 0 {
		t.Fatalf("uncertain sync effects=%v table=%d", writer.events, table.Len())
	}
}

func TestPublishRefusesNilTableAndZeroPlanBeforeWriter(t *testing.T) {
	var nilTable *storagelsmversionedmemtable.Memtable
	writer := &observingWriter{}
	if receipt, err := Publish(writer, 0, nilTable, PreparedBatch{}); err != storagelsmversionedmemtable.ErrNilMemtable || receipt.Stage != storageleveldblogdurableappend.StageNoEffects {
		t.Fatalf("nil table precedence=(%+v,%v)", receipt, err)
	}
	table := storagelsmversionedmemtable.New()
	if receipt, err := Publish(writer, 0, table, PreparedBatch{}); err != ErrUnpreparedBatch || receipt.Stage != storageleveldblogdurableappend.StageNoEffects {
		t.Fatalf("zero plan=(%+v,%v)", receipt, err)
	}
	if len(writer.events) != 0 {
		t.Fatalf("invalid publication caused effects: %v", writer.events)
	}
	prepared, err := Prepare(1, []storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("v")}}, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	if receipt, err := Publish(nil, 0, table, prepared); err == nil || receipt.Stage != storageleveldblogdurableappend.StageNoEffects {
		t.Fatalf("nil writer=(%+v,%v)", receipt, err)
	}
	if table.Len() != 0 {
		t.Fatalf("nil writer published memory: %d", table.Len())
	}
}

func TestPrepareUsesRecoveryRecordFieldAndSequenceLimits(t *testing.T) {
	for _, test := range []struct {
		name       string
		sequence   uint64
		operations []storageleveldbwritebatch.Operation
		limits     storageleveldbwalfilerecovery.Limits
		want       error
	}{
		{"record cap", 0, []storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("v")}}, storageleveldbwalfilerecovery.Limits{MaxRecordBytes: 12, MaxOperations: 1, MaxFieldBytes: 1}, storageleveldbwritebatch.ErrRecordTooLarge},
		{"field cap", 0, []storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("key"), Value: []byte("v")}}, storageleveldbwalfilerecovery.Limits{MaxRecordBytes: 100, MaxOperations: 1, MaxFieldBytes: 2}, storageleveldblengthprefixed.ErrFieldTooLarge},
		{"sequence span", storagesequenceMax, []storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("a")}, {Kind: storageleveldbwritebatch.Delete, Key: []byte("b")}}, testLimits(), storageleveldbsequencespan.ErrSequenceSpan},
		{"maximum sequence is admitted for one operation", storagesequenceMax, []storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("a"), Value: []byte("v")}}, testLimits(), nil},
		{"first sequence", storagesequenceMax + 1, nil, testLimits(), storageleveldbsequencespan.ErrFirstSequence},
		{"operation error before sequence range", storagesequenceMax + 1, []storageleveldbwritebatch.Operation{{Kind: 99}}, testLimits(), storageleveldbwritebatch.ErrUnknownKind},
	} {
		t.Run(test.name, func(t *testing.T) {
			prepared, err := Prepare(test.sequence, test.operations, test.limits)
			if err != test.want {
				t.Fatalf("Prepare=(%+v,%v), want %v", prepared, err, test.want)
			}
			if test.want != nil && prepared.wire != nil {
				t.Fatal("refused preparation retained a wire")
			}
		})
	}
}

func TestPreparedEmptyBatchStillWritesHeaderAndSyncs(t *testing.T) {
	prepared, err := Prepare(1, nil, testLimits())
	if err != nil || prepared.Span().Present || prepared.wire == nil || len(prepared.wire) != 12 {
		t.Fatalf("empty preparation=(%+v,%v)", prepared.Span(), err)
	}
	table := storagelsmversionedmemtable.New()
	writer := &observingWriter{table: table}
	receipt, err := Publish(writer, 0, table, prepared)
	if err != nil || receipt.Stage != storageleveldblogdurableappend.StageDurable || table.Len() != 0 || len(writer.durable) == 0 {
		t.Fatalf("empty publication=(%+v,%v) table=%d bytes=%x", receipt, err, table.Len(), writer.durable)
	}
	if binary.LittleEndian.Uint32(writer.durable[8:12]) != 0 {
		t.Fatalf("empty batch count=%d", binary.LittleEndian.Uint32(writer.durable[8:12]))
	}
}

func TestPreparedPlanCanPublishToIndependentOwners(t *testing.T) {
	prepared, err := Prepare(40, []storageleveldbwritebatch.Operation{{Kind: storageleveldbwritebatch.Put, Key: []byte("k"), Value: []byte("v")}}, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 2; i++ {
		table := storagelsmversionedmemtable.New()
		writer := &observingWriter{table: table, key: []byte("k")}
		receipt, err := Publish(writer, 0, table, prepared)
		if err != nil || receipt.Stage != storageleveldblogdurableappend.StageDurable {
			t.Fatalf("owner %d publication=(%+v,%v)", i, receipt, err)
		}
		got, err := table.Get([]byte("k"), storagesequenceMax)
		if err != nil || got.Kind != storagelsmversionedmemtable.ReadValue || got.Sequence != 40 || !bytes.Equal(got.Value, []byte("v")) {
			t.Fatalf("owner %d value=%+v err=%v", i, got, err)
		}
	}
}

func TestPublishToRealFileColdReopensExactly(t *testing.T) {
	file, err := os.CreateTemp(t.TempDir(), "durable-batch-*.log")
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	prepared, err := Prepare(50, []storageleveldbwritebatch.Operation{
		{Kind: storageleveldbwritebatch.Put, Key: []byte("a"), Value: []byte("one")},
		{Kind: storageleveldbwritebatch.Put, Key: []byte("a"), Value: []byte("two")},
		{Kind: storageleveldbwritebatch.Delete, Key: []byte("gone")},
	}, testLimits())
	if err != nil {
		t.Fatal(err)
	}
	table := storagelsmversionedmemtable.New()
	receipt, err := Publish(file, 0, table, prepared)
	if err != nil || receipt.Stage != storageleveldblogdurableappend.StageDurable {
		t.Fatalf("real-file publish=(%+v,%v)", receipt, err)
	}
	info, err := file.Stat()
	if err != nil {
		t.Fatal(err)
	}
	recovered, err := storageleveldbwalfilerecovery.Recover(io.NewSectionReader(file, 0, info.Size()), info.Size(), testLimits())
	if err != nil || !recovered.HasSequence || recovered.LastSequence != 52 || recovered.Run.Len() != 3 {
		t.Fatalf("real-file cold recovery=(%+v,%v)", recovered, err)
	}
	latest, err := table.Get([]byte("a"), storagesequenceMax)
	if err != nil || latest.Kind != storagelsmversionedmemtable.ReadValue || latest.Sequence != 51 || !bytes.Equal(latest.Value, []byte("two")) {
		t.Fatalf("real-file latest value=%+v err=%v", latest, err)
	}
}

func FuzzPreparedBatchRoundTripsDurably(f *testing.F) {
	f.Add(uint64(1), []byte("key"), []byte("value"), int16(64))
	f.Add(storagesequenceMax, []byte{0, 0xff}, []byte{}, int16(28))
	f.Add(storagesequenceMax+1, []byte("invalid"), []byte("sequence"), int16(128))
	f.Fuzz(func(t *testing.T, sequence uint64, key, value []byte, maxRecord int16) {
		if len(key) > 2048 || len(value) > 2048 {
			t.Skip()
		}
		limits := storageleveldbwalfilerecovery.Limits{MaxRecordBytes: int(maxRecord), MaxOperations: 1, MaxFieldBytes: 2048}
		operation := storageleveldbwritebatch.Operation{Kind: storageleveldbwritebatch.Put, Key: key, Value: value}
		prepared, err := Prepare(sequence, []storageleveldbwritebatch.Operation{operation}, limits)
		if err != nil {
			return
		}
		table := storagelsmversionedmemtable.New()
		writer := &observingWriter{table: table, key: bytes.Clone(key)}
		receipt, err := Publish(writer, 0, table, prepared)
		if err != nil || receipt.Stage != storageleveldblogdurableappend.StageDurable {
			t.Fatalf("Publish=(%+v,%v)", receipt, err)
		}
		recovered, err := storageleveldbwalfilerecovery.Recover(bytes.NewReader(writer.durable), int64(len(writer.durable)), storageleveldbwalfilerecovery.Limits{MaxRecordBytes: 1 << 16, MaxOperations: 1, MaxFieldBytes: 2048})
		if err != nil || !recovered.HasSequence || recovered.LastSequence != sequence || recovered.Run.Len() != 1 {
			t.Fatalf("cold recovery=(%+v,%v)", recovered, err)
		}
		got, err := table.Get(key, storagesequenceMax)
		if err != nil || got.Kind != storagelsmversionedmemtable.ReadValue || got.Sequence != sequence || !bytes.Equal(got.Value, value) {
			t.Fatalf("published value=%+v err=%v", got, err)
		}
	})
}

const storagesequenceMax = uint64(1<<56 - 1)

var _ io.WriterAt = (*observingWriter)(nil)
