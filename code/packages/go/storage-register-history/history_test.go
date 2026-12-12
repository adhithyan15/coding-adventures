package storageregisterhistory

import (
	"errors"
	"math/rand"
	"reflect"
	"testing"

	storageclienthistoryorder "github.com/adhithyan15/coding-adventures/code/packages/go/storage-client-history-order"
)

func present(bytes string) Value { return Value{Present: true, Bytes: bytes} }

func operation(begin, end uint64, kind Kind, value Value) Operation {
	return Operation{Interval: storageclienthistoryorder.Interval{Begin: begin, End: end}, Kind: kind, Value: value}
}

func TestCheckHandlesEmptyAbsentAndPresentEmptyValues(t *testing.T) {
	for _, initial := range []Value{{}, present("")} {
		result, err := Check(initial, nil)
		if err != nil || !result.Admitted || result.Order != nil {
			t.Fatalf("empty history initial=%+v => (%+v,%v), want admitted nil order", initial, result, err)
		}
	}
	absentRead := []Operation{operation(1, 2, Get, Value{})}
	assertReplay(t, Value{}, absentRead, []int{0})
	emptyRoundTrip := []Operation{
		operation(1, 2, Put, present("")),
		operation(3, 4, Get, present("")),
	}
	assertReplay(t, Value{}, emptyRoundTrip, []int{0, 1})
	deleteEmpty := []Operation{
		operation(1, 2, Delete, Value{}),
		operation(3, 4, Get, Value{}),
	}
	assertReplay(t, present(""), deleteEmpty, []int{0, 1})
}

func TestCheckComparesArbitraryBytesAndReturnsFirstOrder(t *testing.T) {
	oddBytes := string([]byte{0, 0xff, 0x80, 'x', 0})
	operations := []Operation{
		operation(1, 4, Put, present(oddBytes)),
		operation(2, 5, Put, present(oddBytes)),
	}
	original := append([]Operation(nil), operations...)
	first, err := Check(Value{}, operations)
	if err != nil || !first.Admitted || !reflect.DeepEqual(first.Order, []int{0, 1}) {
		t.Fatalf("lexicographic overlapping replay=(%+v,%v)", first, err)
	}
	second, err := Check(Value{}, operations)
	if err != nil || !second.Admitted || !reflect.DeepEqual(second.Order, []int{0, 1}) {
		t.Fatalf("repeat replay=(%+v,%v)", second, err)
	}
	first.Order[0] = 99
	if second.Order[0] != 0 {
		t.Fatal("replay order aliases a later result")
	}
	if !reflect.DeepEqual(operations, original) {
		t.Fatal("Check modified the input operations")
	}
	assertReplay(t, present(oddBytes), []Operation{operation(1, 2, Get, present(oddBytes))}, []int{0})
}

func TestCheckAcceptsMaximumHistoryLength(t *testing.T) {
	operations := make([]Operation, MaxOperations)
	for index := range operations {
		operations[index] = operation(uint64(index+1), uint64(index+MaxOperations+1), Put, present("same"))
	}
	want := []int{0, 1, 2, 3, 4, 5, 6, 7}
	assertReplay(t, Value{}, operations, want)
}

func TestCheckAllowsOverlapButPreservesRequiredRealtimeEdges(t *testing.T) {
	old := present("old")
	newValue := present("new")
	overlap := []Operation{
		operation(2, 4, Put, newValue),
		operation(1, 3, Get, old),
	}
	assertReplay(t, old, overlap, []int{1, 0})

	staleAfterPut := []Operation{
		operation(1, 2, Put, newValue),
		operation(3, 4, Get, old),
	}
	assertNoReplay(t, old, staleAfterPut)

	lateReadAtLowerInputIndex := []Operation{
		operation(3, 4, Get, old),
		operation(1, 2, Put, newValue),
	}
	assertNoReplay(t, old, lateReadAtLowerInputIndex)
}

func TestCheckRejectsStaleReadAfterPut(t *testing.T) {
	operations := []Operation{
		operation(1, 2, Put, present("new")),
		operation(3, 4, Get, present("old")),
	}
	assertNoReplay(t, present("old"), operations)
}

func TestCheckHonorsRealTimePredecessorWhenInputOrderDisagrees(t *testing.T) {
	operations := []Operation{
		operation(3, 4, Get, present("old")),
		operation(1, 2, Put, present("new")),
	}
	assertNoReplay(t, present("old"), operations)
}

func TestCheckReturnsZeroResultWhenNoReplayExists(t *testing.T) {
	operations := []Operation{
		operation(1, 2, Put, present("x")),
		operation(3, 4, Get, present("y")),
	}
	result, err := Check(Value{}, operations)
	if err != nil || !isZeroResult(result) {
		t.Fatalf("no-witness result=(%+v,%v), want zero and nil", result, err)
	}
}

func TestCheckRefusalPrecedenceAndExactErrors(t *testing.T) {
	tooMany := make([]Operation, MaxOperations+1)
	if result, err := Check(Value{Bytes: "bad initial"}, tooMany); !isZeroResult(result) || err != ErrCapacity {
		t.Fatalf("capacity precedes initial validation: (%+v,%v)", result, err)
	}
	badInitialAndInterval := []Operation{operation(0, 0, Kind(99), present("x"))}
	if result, err := Check(Value{Bytes: "not absent"}, badInitialAndInterval); !isZeroResult(result) || err != ErrInitial {
		t.Fatalf("initial validation precedes interval: (%+v,%v)", result, err)
	}
	badIntervalAndKind := []Operation{operation(1, 1, Kind(99), Value{})}
	result, err := Check(Value{}, badIntervalAndKind)
	var lowerError *storageclienthistoryorder.IntervalError
	if !isZeroResult(result) || !errors.As(err, &lowerError) || lowerError.Index != 0 || lowerError.Cause != storageclienthistoryorder.ErrInterval {
		t.Fatalf("lower interval error not preserved: (%+v,%#v)", result, err)
	}
	badKindAndValue := []Operation{operation(1, 2, Kind(99), present("x"))}
	assertOperationError(t, badKindAndValue, 0, ErrKind)
	badGet := []Operation{operation(1, 2, Get, Value{Bytes: "absent with bytes"})}
	assertOperationError(t, badGet, 0, ErrValue)
	badPut := []Operation{operation(1, 2, Put, Value{})}
	assertOperationError(t, badPut, 0, ErrValue)
	badDelete := []Operation{operation(1, 2, Delete, present("x"))}
	assertOperationError(t, badDelete, 0, ErrValue)
}

func TestCheckKeepsFirstMalformedOperationIndex(t *testing.T) {
	operations := []Operation{
		operation(1, 2, Put, present("ok")),
		operation(3, 4, Get, Value{Bytes: "malformed absent"}),
		operation(5, 6, Kind(99), Value{}),
	}
	assertOperationError(t, operations, 1, ErrValue)
}

func TestCheckMatchesIndependentPermutationOracle(t *testing.T) {
	values := []Value{{}, present(""), present("a"), present(string([]byte{0xff, 0x00}))}
	for seed := int64(14); seed < 5_014; seed++ {
		random := rand.New(rand.NewSource(seed))
		count := random.Intn(6)
		initial := values[random.Intn(len(values))]
		events := random.Perm(count * 2)
		operations := make([]Operation, count)
		for index := range operations {
			first, second := uint64(events[index*2]+1), uint64(events[index*2+1]+1)
			if first > second {
				first, second = second, first
			}
			kind := Kind(random.Intn(3) + 1)
			value := values[random.Intn(len(values))]
			operations[index] = operation(first, second, kind, value)
		}
		want, wantErr := referenceCheck(initial, operations)
		got, gotErr := Check(initial, operations)
		if wantErr != nil {
			if !sameValidationError(gotErr, wantErr) || !isZeroResult(got) {
				t.Fatalf("seed %d got=(%+v,%v), want error %v", seed, got, gotErr, wantErr)
			}
		} else if gotErr != nil || got.Admitted != want.Admitted || !reflect.DeepEqual(got.Order, want.Order) {
			t.Fatalf("seed %d got=(%+v,%v), want=(%+v,nil), ops=%+v", seed, got, gotErr, want, operations)
		}
	}
}

func assertReplay(t *testing.T, initial Value, operations []Operation, order []int) {
	t.Helper()
	result, err := Check(initial, operations)
	if err != nil || !result.Admitted || !reflect.DeepEqual(result.Order, order) {
		t.Fatalf("Check=(%+v,%v), want order %v", result, err, order)
	}
}

func isZeroResult(result Result) bool { return !result.Admitted && result.Order == nil }

func assertNoReplay(t *testing.T, initial Value, operations []Operation) {
	t.Helper()
	result, err := Check(initial, operations)
	if err != nil || !isZeroResult(result) {
		t.Fatalf("Check=(%+v,%v), want zero result and nil", result, err)
	}
}

func assertOperationError(t *testing.T, operations []Operation, index int, cause error) {
	t.Helper()
	result, err := Check(Value{}, operations)
	var operationError *OperationError
	if !isZeroResult(result) || !errors.As(err, &operationError) || operationError.Index != index || operationError.Cause != cause || !errors.Is(err, cause) {
		t.Fatalf("Check=(%+v,%#v), want operation index=%d cause=%v", result, err, index, cause)
	}
}

func referenceCheck(initial Value, operations []Operation) (Result, error) {
	if len(operations) > MaxOperations {
		return Result{}, ErrCapacity
	}
	if !initial.Present && initial.Bytes != "" {
		return Result{}, ErrInitial
	}
	seen := make(map[uint64]bool, len(operations)*2)
	const maxSafeRank = uint64(9_007_199_254_740_991)
	for index, operation := range operations {
		if operation.Interval.Begin == 0 || operation.Interval.Begin > maxSafeRank {
			return Result{}, &storageclienthistoryorder.IntervalError{Index: index, Cause: storageclienthistoryorder.ErrBegin}
		}
		if operation.Interval.End == 0 || operation.Interval.End > maxSafeRank {
			return Result{}, &storageclienthistoryorder.IntervalError{Index: index, Cause: storageclienthistoryorder.ErrEnd}
		}
		if operation.Interval.Begin >= operation.Interval.End {
			return Result{}, &storageclienthistoryorder.IntervalError{Index: index, Cause: storageclienthistoryorder.ErrInterval}
		}
		if seen[operation.Interval.Begin] || seen[operation.Interval.End] {
			return Result{}, &storageclienthistoryorder.IntervalError{Index: index, Cause: storageclienthistoryorder.ErrDuplicateEvent}
		}
		seen[operation.Interval.Begin] = true
		seen[operation.Interval.End] = true
	}
	for index, operation := range operations {
		if operation.Kind != Get && operation.Kind != Put && operation.Kind != Delete {
			return Result{}, &OperationError{Index: index, Cause: ErrKind}
		}
		valid := operation.Value.Present || operation.Value.Bytes == ""
		if operation.Kind == Put {
			valid = operation.Value.Present
		}
		if operation.Kind == Delete {
			valid = operation.Value == (Value{})
		}
		if !valid {
			return Result{}, &OperationError{Index: index, Cause: ErrValue}
		}
	}
	if len(operations) == 0 {
		return Result{Admitted: true}, nil
	}
	used := make([]bool, len(operations))
	order := make([]int, 0, len(operations))
	var witness []int
	var search func(Value) bool
	search = func(current Value) bool {
		if len(order) == len(operations) {
			witness = append([]int(nil), order...)
			return true
		}
		for index, operation := range operations {
			if used[index] {
				continue
			}
			blocked := false
			for predecessor, candidate := range operations {
				if candidate.Interval.End < operation.Interval.Begin && !used[predecessor] {
					blocked = true
					break
				}
			}
			if blocked {
				continue
			}
			next := current
			switch operation.Kind {
			case Get:
				if operation.Value != current {
					continue
				}
			case Put:
				next = operation.Value
			case Delete:
				next = Value{}
			}
			used[index] = true
			order = append(order, index)
			if search(next) {
				return true
			}
			used[index] = false
			order = order[:len(order)-1]
		}
		return false
	}
	if !search(initial) {
		return Result{}, nil
	}
	return Result{Admitted: true, Order: witness}, nil
}

func sameValidationError(got, want error) bool {
	if got == nil || want == nil {
		return got == want
	}
	var gotInterval, wantInterval *storageclienthistoryorder.IntervalError
	if errors.As(got, &gotInterval) && errors.As(want, &wantInterval) {
		return gotInterval.Index == wantInterval.Index && gotInterval.Cause == wantInterval.Cause
	}
	var gotOperation, wantOperation *OperationError
	if errors.As(got, &gotOperation) && errors.As(want, &wantOperation) {
		return gotOperation.Index == wantOperation.Index && gotOperation.Cause == wantOperation.Cause
	}
	return got == want
}

func FuzzCheckHistory(f *testing.F) {
	f.Add([]byte{0, 0, 0, 2, 1, 2, 1, 0, 0, 0, 3, 4, 2, 1, 0xff, 0x80})
	f.Add([]byte{1, 0xff, 0x00, 1, 1, 2, 0, 1, 0xff, 0x00})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 128 {
			data = data[:128]
		}
		if len(data) < 4 {
			data = append(append([]byte(nil), data...), make([]byte, 4-len(data))...)
		}
		initial := Value{Present: data[0]&1 != 0, Bytes: string(data[1:3])}
		count := int(data[3] % 6)
		operations := make([]Operation, count)
		for index := range operations {
			start := 4 + index*6
			var record [6]byte
			if start < len(data) {
				copy(record[:], data[start:min(start+len(record), len(data))])
			}
			value := Value{Present: record[3]&1 != 0, Bytes: string([]byte{record[4], record[5]})}
			operations[index] = operation(uint64(record[1])+1, uint64(record[2])+1, Kind(record[0]), value)
		}
		want, wantErr := referenceCheck(initial, operations)
		got, gotErr := Check(initial, operations)
		if wantErr != nil {
			if !sameValidationError(gotErr, wantErr) || !isZeroResult(got) {
				t.Fatalf("got=(%+v,%v), want refusal %v", got, gotErr, wantErr)
			}
		} else if gotErr != nil || got.Admitted != want.Admitted || !reflect.DeepEqual(got.Order, want.Order) {
			t.Fatalf("got=(%+v,%v), want=(%+v,nil)", got, gotErr, want)
		}
	})
}
