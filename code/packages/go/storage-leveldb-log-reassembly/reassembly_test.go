package storageleveldblogreassembly

import (
	"bytes"
	"math"
	"testing"

	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
)

func TestEmptyRecordsAndZeroLengthPendingChain(t *testing.T) {
	var zero Assembler
	record, complete, err := zero.Accept(Fragment{Type: storageleveldblogfragment.Full})
	if err != nil || !complete || record == nil || len(record) != 0 {
		t.Fatalf("zero-value empty FULL=(%v,%v,%v)", record, complete, err)
	}
	if count, pending := zero.Pending(); count != 0 || pending {
		t.Fatalf("after FULL pending=(%d,%v)", count, pending)
	}

	assembler, err := New(0)
	if err != nil {
		t.Fatal(err)
	}
	if record, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.First}); record != nil || complete || err != nil {
		t.Fatalf("empty FIRST=(%v,%v,%v)", record, complete, err)
	}
	if count, pending := assembler.Pending(); count != 0 || !pending {
		t.Fatalf("empty FIRST pending=(%d,%v)", count, pending)
	}
	if record, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.Middle}); record != nil || complete || err != nil {
		t.Fatalf("empty MIDDLE=(%v,%v,%v)", record, complete, err)
	}
	if record, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.Last}); err != nil || !complete || record == nil || len(record) != 0 {
		t.Fatalf("empty LAST=(%v,%v,%v)", record, complete, err)
	}
	if count, pending := assembler.Pending(); count != 0 || pending {
		t.Fatalf("after empty chain pending=(%d,%v)", count, pending)
	}
}

func TestValidationSequenceLimitAndTransactionalRefusals(t *testing.T) {
	if assembler, err := New(-1); assembler.limit != 0 || err != ErrNegativeLimit {
		t.Fatalf("negative limit=(%+v,%v)", assembler, err)
	}
	assembler, err := New(3)
	if err != nil {
		t.Fatal(err)
	}
	if _, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.First, Payload: []byte("abc")}); err != nil || complete {
		t.Fatalf("FIRST=(%v,%v)", complete, err)
	}
	if _, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.Full, Payload: []byte("too large")}); err != ErrSequence || complete {
		t.Fatalf("FULL while pending=(%v,%v), want sequence", complete, err)
	}
	if _, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.Type(99), Payload: []byte("too large")}); err != ErrInvalidType || complete {
		t.Fatalf("unknown while pending=(%v,%v), want invalid type first", complete, err)
	}
	if _, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.Middle, Payload: []byte("x")}); err != ErrRecordTooLarge || complete {
		t.Fatalf("over-limit MIDDLE=(%v,%v)", complete, err)
	}
	if count, pending := assembler.Pending(); count != 3 || !pending {
		t.Fatalf("after refusals pending=(%d,%v)", count, pending)
	}
	record, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.Last})
	if err != nil || !complete || !bytes.Equal(record, []byte("abc")) {
		t.Fatalf("LAST after refusals=(%q,%v,%v)", record, complete, err)
	}

	if _, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.Middle}); err != ErrSequence || complete {
		t.Fatalf("orphan MIDDLE=(%v,%v)", complete, err)
	}
	if _, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.Last}); err != ErrSequence || complete {
		t.Fatalf("orphan LAST=(%v,%v)", complete, err)
	}
	if _, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.Type(0)}); err != ErrInvalidType || complete {
		t.Fatalf("invalid type=%v complete=%v", err, complete)
	}
}

func TestResetPreservesLimitAndDetachesBorrowedAndReturnedBytes(t *testing.T) {
	assembler, err := New(8)
	if err != nil {
		t.Fatal(err)
	}
	first := []byte("first")
	if _, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.First, Payload: first}); err != nil || complete {
		t.Fatalf("FIRST=(%v,%v)", complete, err)
	}
	first[0] = 'X'
	if count, pending := assembler.Pending(); count != 5 || !pending {
		t.Fatalf("borrowed input changed state=(%d,%v)", count, pending)
	}
	assembler.Reset()
	if count, pending := assembler.Pending(); count != 0 || pending {
		t.Fatalf("after reset=(%d,%v)", count, pending)
	}
	if _, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.First, Payload: []byte("one")}); err != nil || complete {
		t.Fatalf("second FIRST=(%v,%v)", complete, err)
	}
	last := []byte("two")
	record, complete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.Last, Payload: last})
	if err != nil || !complete || !bytes.Equal(record, []byte("onetwo")) {
		t.Fatalf("record=(%q,%v,%v)", record, complete, err)
	}
	record[0] = 'X'
	last[0] = 'Y'
	next, nextComplete, err := assembler.Accept(Fragment{Type: storageleveldblogfragment.Full, Payload: []byte("fresh")})
	if err != nil || !nextComplete || !bytes.Equal(next, []byte("fresh")) || bytes.Equal(record, next) {
		t.Fatalf("next=%q complete=%v err=%v; prior=%q", next, nextComplete, err, record)
	}
	if assembler.limit != 8 {
		t.Fatalf("Reset changed limit to %d", assembler.limit)
	}
}

func TestLongChainAndLargeLimitDoNotPreallocate(t *testing.T) {
	allocations := testing.AllocsPerRun(1000, func() {
		_, err := New(math.MaxInt)
		if err != nil {
			panic(err)
		}
	})
	if allocations != 0 {
		t.Fatalf("New(MaxInt) allocations=%v", allocations)
	}
	const pieces = 12_000
	assembler, err := New(pieces * 2)
	if err != nil {
		t.Fatal(err)
	}
	for index := 0; index < pieces; index++ {
		typ := storageleveldblogfragment.Middle
		if index == 0 {
			typ = storageleveldblogfragment.First
		} else if index == pieces-1 {
			typ = storageleveldblogfragment.Last
		}
		payload := []byte{byte(index), byte(index >> 8)}
		if index == pieces-1 {
			record, complete, err := assembler.Accept(Fragment{Type: typ, Payload: payload})
			if err != nil || !complete || len(record) != 2*pieces {
				t.Fatalf("long chain=(len %d,%v,%v)", len(record), complete, err)
			}
		} else if record, complete, err := assembler.Accept(Fragment{Type: typ, Payload: payload}); record != nil || complete || err != nil {
			t.Fatalf("chain step %d=(%v,%v,%v)", index, record, complete, err)
		}
	}
}

func TestNewDoesNotAllocateForConfiguredCapacity(t *testing.T) {
	allocations := testing.AllocsPerRun(1000, func() {
		if _, err := New(math.MaxInt); err != nil {
			panic(err)
		}
	})
	if allocations != 0 {
		t.Fatalf("New(MaxInt) allocations=%v, want zero", allocations)
	}
}

func TestExhaustiveShortOperationTracesAgainstIndependentModel(t *testing.T) {
	operations := []traceOperation{
		{typ: storageleveldblogfragment.Full, payload: []byte("a")},
		{typ: storageleveldblogfragment.First, payload: []byte("b")},
		{typ: storageleveldblogfragment.Middle, payload: []byte("c")},
		{typ: storageleveldblogfragment.Last, payload: []byte("d")},
		{typ: storageleveldblogfragment.Type(0), payload: nil},
		{typ: storageleveldblogfragment.Type(9), payload: []byte("e")},
		{reset: true},
	}
	for limit := 0; limit <= 3; limit++ {
		trace := make([]int, 5)
		var walk func(int)
		walk = func(depth int) {
			if depth == len(trace) {
				checkTrace(t, limit, trace, operations)
				return
			}
			for index := range operations {
				trace[depth] = index
				walk(depth + 1)
			}
		}
		walk(0)
	}
}

func FuzzAssemblerModel(f *testing.F) {
	f.Add(uint8(3), []byte{1, 2, 3, 4, 5})
	f.Add(uint8(0), []byte{0, 1, 2, 3})
	f.Add(uint8(255), []byte{4, 4, 4})
	f.Fuzz(func(t *testing.T, rawLimit uint8, actions []byte) {
		if len(actions) > 512 {
			t.Skip()
		}
		limit := int(rawLimit % 33)
		assembler, err := New(limit)
		if err != nil {
			t.Fatal(err)
		}
		model := traceModel{limit: limit}
		for index, action := range actions {
			if action == 0xff {
				assembler.Reset()
				model.reset()
				continue
			}
			typ := storageleveldblogfragment.Type(action % 6)
			payload := []byte{byte(index), action >> 1}
			checkOneStep(t, &assembler, &model, Fragment{Type: typ, Payload: payload})
		}
		if gotCount, gotPending := assembler.Pending(); gotCount != len(model.pending) || gotPending != model.active {
			t.Fatalf("final pending=(%d,%v), model=(%d,%v)", gotCount, gotPending, len(model.pending), model.active)
		}
	})
}

type traceOperation struct {
	typ     storageleveldblogfragment.Type
	payload []byte
	reset   bool
}

func checkTrace(t *testing.T, limit int, trace []int, operations []traceOperation) {
	t.Helper()
	assembler, err := New(limit)
	if err != nil {
		t.Fatal(err)
	}
	model := traceModel{limit: limit}
	for _, operationIndex := range trace {
		operation := operations[operationIndex]
		if operation.reset {
			assembler.Reset()
			model.reset()
			continue
		}
		checkOneStep(t, &assembler, &model, Fragment{Type: operation.typ, Payload: operation.payload})
	}
}

func checkOneStep(t *testing.T, assembler *Assembler, model *traceModel, fragment Fragment) {
	t.Helper()
	borrowed := bytes.Clone(fragment.Payload)
	wantRecord, wantComplete, wantErr := model.accept(fragment)
	gotRecord, gotComplete, gotErr := assembler.Accept(fragment)
	if gotErr != wantErr || gotComplete != wantComplete || !bytes.Equal(gotRecord, wantRecord) || (gotRecord == nil) != (wantRecord == nil) {
		t.Fatalf("Accept(type=%d,payload=%x)=(%x,%v,%v), model=(%x,%v,%v)", fragment.Type, fragment.Payload, gotRecord, gotComplete, gotErr, wantRecord, wantComplete, wantErr)
	}
	if !bytes.Equal(fragment.Payload, borrowed) {
		t.Fatal("Accept modified borrowed payload")
	}
	gotCount, gotPending := assembler.Pending()
	if gotCount != len(model.pending) || gotPending != model.active {
		t.Fatalf("pending=(%d,%v), model=(%d,%v)", gotCount, gotPending, len(model.pending), model.active)
	}
	if gotComplete && gotRecord != nil && len(gotRecord) > 0 {
		gotRecord[0] ^= 0xff
	}
}

type traceModel struct {
	limit   int
	pending []byte
	active  bool
}

func (model *traceModel) accept(fragment Fragment) ([]byte, bool, error) {
	if fragment.Type < storageleveldblogfragment.Full || fragment.Type > storageleveldblogfragment.Last {
		return nil, false, ErrInvalidType
	}
	if !model.active {
		if fragment.Type == storageleveldblogfragment.Middle || fragment.Type == storageleveldblogfragment.Last {
			return nil, false, ErrSequence
		}
	} else if fragment.Type == storageleveldblogfragment.Full || fragment.Type == storageleveldblogfragment.First {
		return nil, false, ErrSequence
	}
	if len(fragment.Payload) > model.limit-len(model.pending) {
		return nil, false, ErrRecordTooLarge
	}
	switch fragment.Type {
	case storageleveldblogfragment.Full:
		record := make([]byte, len(fragment.Payload))
		copy(record, fragment.Payload)
		return record, true, nil
	case storageleveldblogfragment.First:
		model.pending = append(model.pending[:0], fragment.Payload...)
		model.active = true
		return nil, false, nil
	case storageleveldblogfragment.Middle:
		model.pending = append(model.pending, fragment.Payload...)
		return nil, false, nil
	case storageleveldblogfragment.Last:
		record := append(model.pending, fragment.Payload...)
		if record == nil {
			record = []byte{}
		}
		model.pending = nil
		model.active = false
		return record, true, nil
	default:
		return nil, false, ErrInvalidType
	}
}

func (model *traceModel) reset() {
	model.pending = nil
	model.active = false
}
