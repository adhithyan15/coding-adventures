package storageleveldbwalbatchapply

import (
	"bytes"
	"encoding/binary"
	"reflect"
	"testing"

	storageleveldbsequencespan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-sequence-span"
	storageleveldbwritebatch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-write-batch"
	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

type wireOperation struct {
	kind  byte
	key   []byte
	value []byte
}

func batchWire(sequence uint64, operations ...wireOperation) []byte {
	wire := make([]byte, 12)
	binary.LittleEndian.PutUint64(wire[:8], sequence)
	binary.LittleEndian.PutUint32(wire[8:], uint32(len(operations)))
	for _, operation := range operations {
		wire = append(wire, operation.kind)
		wire = appendWireField(wire, operation.key)
		if operation.kind == byte(storageleveldbwritebatch.Put) {
			wire = appendWireField(wire, operation.value)
		}
	}
	return wire
}

func appendWireField(wire, field []byte) []byte {
	length := uint64(len(field))
	for length >= 0x80 {
		wire = append(wire, byte(length)|0x80)
		length >>= 7
	}
	wire = append(wire, byte(length))
	return append(wire, field...)
}

func TestApplyMapsBatchOperationsToConsecutiveSequences(t *testing.T) {
	operations := []wireOperation{
		{kind: byte(storageleveldbwritebatch.Put), key: []byte("x"), value: []byte("old")},
		{kind: byte(storageleveldbwritebatch.Delete), key: []byte("x"), value: []byte("ignored")},
		{kind: byte(storageleveldbwritebatch.Put), key: []byte("x"), value: []byte("new")},
		{kind: byte(storageleveldbwritebatch.Put), key: []byte("x"), value: []byte("replacement")},
		{kind: byte(storageleveldbwritebatch.Put), key: []byte{}, value: []byte{}},
		{kind: byte(storageleveldbwritebatch.Delete), key: []byte{}, value: []byte("ignored empty-key value")},
	}
	wire := batchWire(10, operations...)
	memtable := storagelsmversionedmemtable.New()
	span, err := Apply(memtable, wire, len(operations), 128)
	if err != nil || span != (storageleveldbsequencespan.Span{First: 10, Last: 15, Present: true}) {
		t.Fatalf("Apply=(%+v,%v)", span, err)
	}
	for _, test := range []struct {
		key      []byte
		snapshot uint64
		kind     storagelsmversionedmemtable.ReadKind
		sequence uint64
		value    []byte
	}{
		{[]byte("x"), 9, storagelsmversionedmemtable.ReadMissing, 0, nil},
		{[]byte("x"), 10, storagelsmversionedmemtable.ReadValue, 10, []byte("old")},
		{[]byte("x"), 11, storagelsmversionedmemtable.ReadDeleted, 11, nil},
		{[]byte("x"), 12, storagelsmversionedmemtable.ReadValue, 12, []byte("new")},
		{[]byte("x"), 15, storagelsmversionedmemtable.ReadValue, 13, []byte("replacement")},
		{[]byte{}, 15, storagelsmversionedmemtable.ReadDeleted, 15, nil},
	} {
		got, err := memtable.Get(test.key, test.snapshot)
		if err != nil || got.Kind != test.kind || got.Sequence != test.sequence || !bytes.Equal(got.Value, test.value) {
			t.Errorf("Get(%q,%d)=(%+v,%v), want kind=%d seq=%d value=%q", test.key, test.snapshot, got, err, test.kind, test.sequence, test.value)
		}
	}
}

func TestPrepareIsDetachedAndCanBeInstalledIntoIndependentMemtables(t *testing.T) {
	operations := []wireOperation{
		{kind: byte(storageleveldbwritebatch.Put), key: []byte("shared"), value: []byte("old")},
		{kind: byte(storageleveldbwritebatch.Delete), key: []byte("removed"), value: []byte("ignored")},
		{kind: byte(storageleveldbwritebatch.Put), key: []byte("shared"), value: []byte("new")},
	}
	wire := batchWire(30, operations...)
	prepared, err := Prepare(wire, len(operations), 64)
	wantSpan := storageleveldbsequencespan.Span{First: 30, Last: 32, Present: true}
	if err != nil || prepared.Span() != wantSpan {
		t.Fatalf("Prepare=(span=%+v err=%v), want %+v", prepared.Span(), err, wantSpan)
	}

	for index := range wire {
		wire[index] ^= 0xff
	}
	first, second := new(storagelsmversionedmemtable.Memtable), new(storagelsmversionedmemtable.Memtable)
	copyOfPrepared := prepared
	for _, plan := range []PreparedApply{prepared, copyOfPrepared} {
		span, err := InstallPrepared(first, plan)
		if err != nil || span != wantSpan {
			t.Fatalf("first install=(%+v,%v), want %+v", span, err, wantSpan)
		}
	}
	span, err := InstallPrepared(second, prepared)
	if err != nil || span != wantSpan {
		t.Fatalf("second install=(%+v,%v), want %+v", span, err, wantSpan)
	}
	if !reflect.DeepEqual(first.Freeze(), second.Freeze()) {
		t.Fatal("copied prepared plan installed different contents")
	}
	for _, table := range []*storagelsmversionedmemtable.Memtable{first, second} {
		value, err := table.Get([]byte("shared"), 32)
		if err != nil || value.Kind != storagelsmversionedmemtable.ReadValue || value.Sequence != 32 || string(value.Value) != "new" {
			t.Fatalf("detached duplicate order yielded %+v, %v", value, err)
		}
		deleted, err := table.Get([]byte("removed"), 31)
		if err != nil || deleted.Kind != storagelsmversionedmemtable.ReadDeleted {
			t.Fatalf("detached delete yielded %+v, %v", deleted, err)
		}
	}
	if err := first.Put([]byte("first-only"), []byte("x"), 33); err != nil {
		t.Fatal(err)
	}
	if got, err := second.Get([]byte("first-only"), 33); err != nil || got.Kind != storagelsmversionedmemtable.ReadMissing {
		t.Fatalf("prepared installs coupled independent tables: %+v, %v", got, err)
	}
}

func TestPrepareRefusalAndEmptyPlanPolicy(t *testing.T) {
	invalidSequence, err := Prepare(batchWire(internalkey.MaxSequence+1), 0, 0)
	if err != storageleveldbsequencespan.ErrFirstSequence || invalidSequence.Span() != (storageleveldbsequencespan.Span{}) {
		t.Fatalf("invalid empty sequence plan=(%+v,%v)", invalidSequence.Span(), err)
	}
	empty, err := Prepare(batchWire(0), 0, 0)
	if err != nil || empty.Span() != (storageleveldbsequencespan.Span{}) {
		t.Fatalf("empty plan=(%+v,%v)", empty.Span(), err)
	}
	var zero storagelsmversionedmemtable.Memtable
	span, err := InstallPrepared(&zero, empty)
	if err != nil || span != (storageleveldbsequencespan.Span{}) || zero.Len() != 0 {
		t.Fatalf("empty prepared install=(%+v,%v), len=%d", span, err, zero.Len())
	}
	var nilMemtable *storagelsmversionedmemtable.Memtable
	if span, err := InstallPrepared(nilMemtable, empty); err != storagelsmversionedmemtable.ErrNilMemtable || span != (storageleveldbsequencespan.Span{}) {
		t.Fatalf("nil prepared install=(%+v,%v)", span, err)
	}

	oversizedKey := make([]byte, internalkey.MaxEncodedKeyBytes-internalkey.TagBytes+1)
	lateFailureWire := batchWire(10,
		wireOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("ok"), value: []byte("owned")},
		wireOperation{kind: byte(storageleveldbwritebatch.Put), key: oversizedKey, value: []byte("too wide")},
	)
	refused, err := Prepare(lateFailureWire, 2, uint32(len(oversizedKey)))
	if err != internalkey.ErrEncodedKeyTooLarge || refused.Span() != (storageleveldbsequencespan.Span{}) {
		t.Fatalf("late inner-key plan=(%+v,%v)", refused.Span(), err)
	}
}

func TestApplyEmptyAndNilOwnerPrecedence(t *testing.T) {
	var nilMemtable *storagelsmversionedmemtable.Memtable
	if span, err := Apply(nilMemtable, nil, -1, 0); err != storagelsmversionedmemtable.ErrNilMemtable || span != (storageleveldbsequencespan.Span{}) {
		t.Fatalf("nil owner=(%+v,%v)", span, err)
	}
	var zero storagelsmversionedmemtable.Memtable
	wire := batchWire(0)
	span, err := Apply(&zero, wire, 0, 0)
	if err != nil || span != (storageleveldbsequencespan.Span{}) || zero.Len() != 0 {
		t.Fatalf("empty apply=(%+v,%v), len=%d", span, err, zero.Len())
	}
	allocations := testing.AllocsPerRun(20, func() {
		_, _ = Apply(&zero, wire, 0, 0)
	})
	if allocations != 0 {
		t.Fatalf("empty batch allocated %.1f objects", allocations)
	}
	if span, err = Apply(&zero, batchWire(internalkey.MaxSequence+1), 0, 0); err != storageleveldbsequencespan.ErrFirstSequence || span != (storageleveldbsequencespan.Span{}) || zero.Len() != 0 {
		t.Fatalf("invalid empty first sequence=(%+v,%v), len=%d", span, err, zero.Len())
	}
}

func TestApplyRefusalOrderAndAtomicLateMemtableFailure(t *testing.T) {
	invalidTag := make([]byte, 12)
	binary.LittleEndian.PutUint64(invalidTag[:8], internalkey.MaxSequence+1)
	binary.LittleEndian.PutUint32(invalidTag[8:], 1)
	invalidTag = append(invalidTag, 0xff)
	if span, err := Apply(storagelsmversionedmemtable.New(), invalidTag, 1, 8); err != storageleveldbwritebatch.ErrUnknownKind || span != (storageleveldbsequencespan.Span{}) {
		t.Fatalf("decoder error did not precede sequence error: (%+v,%v)", span, err)
	}
	sequenceOverflow := batchWire(internalkey.MaxSequence, wireOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("x"), value: []byte("one")}, wireOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("y"), value: []byte("two")})
	if span, err := Apply(storagelsmversionedmemtable.New(), sequenceOverflow, 2, 8); err != storageleveldbsequencespan.ErrSequenceSpan || span != (storageleveldbsequencespan.Span{}) {
		t.Fatalf("sequence refusal=(%+v,%v)", span, err)
	}

	memtable := storagelsmversionedmemtable.New()
	if err := memtable.Put([]byte("existing"), []byte("before"), 20); err != nil {
		t.Fatal(err)
	}
	before := memtable.Freeze()
	oversizedKey := make([]byte, internalkey.MaxEncodedKeyBytes-internalkey.TagBytes+1)
	wire := batchWire(20,
		wireOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("existing"), value: []byte("replacement")},
		wireOperation{kind: byte(storageleveldbwritebatch.Put), key: oversizedKey, value: []byte("too wide")},
	)
	span, err := Apply(memtable, wire, 2, uint32(len(oversizedKey)))
	if err != internalkey.ErrEncodedKeyTooLarge || span != (storageleveldbsequencespan.Span{}) {
		t.Fatalf("late key refusal=(%+v,%v)", span, err)
	}
	if !reflect.DeepEqual(memtable.Freeze(), before) {
		t.Fatal("late key refusal partially published the replacement")
	}
	got, err := memtable.Get([]byte("existing"), 20)
	if err != nil || string(got.Value) != "before" {
		t.Fatalf("late refusal changed visible value: %+v, %v", got, err)
	}
}

func TestApplyBoundaryAndDetachedWire(t *testing.T) {
	wire := batchWire(internalkey.MaxSequence, wireOperation{kind: byte(storageleveldbwritebatch.Put), key: []byte("k"), value: []byte("v")})
	memtable := storagelsmversionedmemtable.New()
	span, err := Apply(memtable, wire, 1, 8)
	if err != nil || span != (storageleveldbsequencespan.Span{First: internalkey.MaxSequence, Last: internalkey.MaxSequence, Present: true}) {
		t.Fatalf("maximum sequence=(%+v,%v)", span, err)
	}
	for index := range wire {
		wire[index] ^= 0xff
	}
	got, err := memtable.Get([]byte("k"), internalkey.MaxSequence)
	if err != nil || got.Kind != storagelsmversionedmemtable.ReadValue || string(got.Value) != "v" {
		t.Fatalf("memtable retained input wire: %+v, %v", got, err)
	}
}

func FuzzApply(f *testing.F) {
	f.Add([]byte{0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 1, 'k', 1, 'v'}, int16(2), uint32(32))
	f.Add([]byte{}, int16(0), uint32(0))
	f.Add([]byte{0xff}, int16(1), uint32(1))
	f.Fuzz(func(t *testing.T, wire []byte, maxOperations int16, maxField uint32) {
		if len(wire) > 8192 || maxField > 4096 {
			t.Skip()
		}
		memtable := storagelsmversionedmemtable.New()
		if err := memtable.Put([]byte("seed"), []byte("before"), 1); err != nil {
			t.Fatal(err)
		}
		before := memtable.Freeze()
		prepared, prepareErr := Prepare(wire, int(maxOperations), maxField)
		span, err := Apply(memtable, wire, int(maxOperations), maxField)
		if err != nil {
			if prepareErr != err || prepared.Span() != (storageleveldbsequencespan.Span{}) || span != (storageleveldbsequencespan.Span{}) || !reflect.DeepEqual(memtable.Freeze(), before) {
				t.Fatalf("refusal changed state: prepared=(%+v,%v) apply=(%+v,%v)", prepared.Span(), prepareErr, span, err)
			}
			return
		}
		if prepareErr != nil || prepared.Span() != span {
			t.Fatalf("successful prepare/apply disagree: prepared=(%+v,%v) apply=(%+v,%v)", prepared.Span(), prepareErr, span, err)
		}
		preparedTable := storagelsmversionedmemtable.New()
		if err := preparedTable.Put([]byte("seed"), []byte("before"), 1); err != nil {
			t.Fatal(err)
		}
		installedSpan, err := InstallPrepared(preparedTable, prepared)
		if err != nil || installedSpan != span || !reflect.DeepEqual(preparedTable.Freeze(), memtable.Freeze()) {
			t.Fatalf("prepared installation disagrees: span=(%+v,%v), contents equal=%t", installedSpan, err, reflect.DeepEqual(preparedTable.Freeze(), memtable.Freeze()))
		}
		if !span.Present && len(wire) != 12 {
			t.Fatalf("unexpected absent span for nonempty framing: %x", wire)
		}
	})
}
