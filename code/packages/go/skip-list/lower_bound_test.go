package skiplist

import (
	_ "embed"
	"encoding/json"
	"math/rand"
	"reflect"
	"sort"
	"strconv"
	"testing"
)

//go:embed testdata/lower_bound_trace.json
var lowerBoundTrace []byte

type traceRecord struct {
	Key     int `json:"key"`
	Payload int `json:"payload"`
}

type traceOperation struct {
	Action       string        `json:"action"`
	Key          int           `json:"key"`
	Payload      int           `json:"payload,omitempty"`
	WantInserted *bool         `json:"want_inserted,omitempty"`
	WantDeleted  *bool         `json:"want_deleted,omitempty"`
	WantFound    *bool         `json:"want_found,omitempty"`
	WantValue    *traceRecord  `json:"want_value,omitempty"`
	WantContents []traceRecord `json:"want_contents"`
}

type traceFixture struct {
	Name       string           `json:"name"`
	Operations []traceOperation `json:"operations"`
}

func TestPortableLowerBoundOperationTrace(t *testing.T) {
	var fixture traceFixture
	if err := json.Unmarshal(lowerBoundTrace, &fixture); err != nil {
		t.Fatal(err)
	}
	less := func(a, b traceRecord) bool { return a.Key < b.Key }
	list := New(less)
	for index, operation := range fixture.Operations {
		t.Run(fixture.Name+"/"+strconv.Itoa(index), func(t *testing.T) {
			switch operation.Action {
			case "insert":
				inserted := list.Insert(traceRecord{Key: operation.Key, Payload: operation.Payload})
				if operation.WantInserted == nil || inserted != *operation.WantInserted {
					t.Fatalf("Insert outcome = %v, want %v", inserted, operation.WantInserted)
				}
			case "delete":
				deleted := list.Delete(traceRecord{Key: operation.Key})
				if operation.WantDeleted == nil || deleted != *operation.WantDeleted {
					t.Fatalf("Delete outcome = %v, want %v", deleted, operation.WantDeleted)
				}
			case "seek":
				got, found := list.FirstGreaterOrEqual(traceRecord{Key: operation.Key})
				if operation.WantFound == nil || found != *operation.WantFound {
					t.Fatalf("seek found = %v, want %v", found, operation.WantFound)
				}
				if found {
					if operation.WantValue == nil {
						t.Fatal("successful seek is missing want_value")
					}
					want := traceRecord{Key: operation.WantValue.Key, Payload: operation.WantValue.Payload}
					if got != want {
						t.Fatalf("seek value = %+v, want %+v", got, want)
					}
				} else if operation.WantValue != nil || got != (traceRecord{}) {
					t.Fatalf("miss result = %+v, want zero value and no want_value", got)
				}
			default:
				t.Fatalf("unknown trace action %q", operation.Action)
			}
			if got := list.ToSlice(); !reflect.DeepEqual(got, operation.WantContents) {
				t.Fatalf("ordered contents = %+v, want %+v", got, operation.WantContents)
			}
		})
	}
}

func TestFirstGreaterOrEqualNilEmptyAndBoundaries(t *testing.T) {
	var nilList *SkipList[int]
	if got, ok := nilList.FirstGreaterOrEqual(1); ok || got != 0 {
		t.Fatalf("nil seek = %d, %v, want zero/false", got, ok)
	}
	list := New(func(a, b int) bool { return a < b })
	if got, ok := list.FirstGreaterOrEqual(1); ok || got != 0 {
		t.Fatalf("empty seek = %d, %v, want zero/false", got, ok)
	}
	for _, value := range []int{1, 3, 5, 7, 9} {
		list.Insert(value)
	}
	for _, test := range []struct {
		probe int
		want  int
		found bool
	}{
		{probe: 3, want: 3, found: true}, // exact match must not be skipped
		{probe: 4, want: 5, found: true}, // a gap returns the successor
		{probe: 0, want: 1, found: true}, // never return a predecessor
		{probe: 10, found: false},        // no successor
	} {
		got, found := list.FirstGreaterOrEqual(test.probe)
		if got != test.want || found != test.found {
			t.Errorf("seek(%d) = %d, %v, want %d, %v", test.probe, got, found, test.want, test.found)
		}
	}
}

func TestLowerBoundDoesNotSkipComparatorEqualValue(t *testing.T) {
	list := New(func(a, b int) bool { return a < b })
	for _, value := range []int{1, 3, 5} {
		list.Insert(value)
	}
	if got, found := list.FirstGreaterOrEqual(3); !found || got != 3 {
		t.Fatalf("exact seek = %d, %v, want 3, true", got, found)
	}
}

func TestLowerBoundDoesNotReturnPredecessor(t *testing.T) {
	list := New(func(a, b int) bool { return a < b })
	for _, value := range []int{1, 3, 5} {
		list.Insert(value)
	}
	if got, found := list.FirstGreaterOrEqual(4); !found || got != 5 {
		t.Fatalf("gap seek = %d, %v, want successor 5, true", got, found)
	}
}

type keyedValue struct {
	Key     int
	Payload int
}

type compositeValue struct {
	Group   int
	Part    int
	Payload int
}

type historyModel[T any] struct {
	name      string
	less      func(T, T) bool
	makeItem  func(key, payload int) T
	makeProbe func(key int) T
}

func TestGeneratedHistoriesMatchIndependentSortedModel(t *testing.T) {
	models := []historyModel[keyedValue]{
		{
			name:      "ascending",
			less:      func(a, b keyedValue) bool { return a.Key < b.Key },
			makeItem:  func(key, payload int) keyedValue { return keyedValue{Key: key, Payload: payload} },
			makeProbe: func(key int) keyedValue { return keyedValue{Key: key} },
		},
		{
			name:      "descending",
			less:      func(a, b keyedValue) bool { return a.Key > b.Key },
			makeItem:  func(key, payload int) keyedValue { return keyedValue{Key: key, Payload: payload} },
			makeProbe: func(key int) keyedValue { return keyedValue{Key: key} },
		},
	}
	for _, model := range models {
		t.Run(model.name, func(t *testing.T) { runGeneratedHistory(t, model, 18, 140) })
	}
	composite := historyModel[compositeValue]{
		name: "composite-group-part",
		less: func(a, b compositeValue) bool {
			if a.Group != b.Group {
				return a.Group < b.Group
			}
			return a.Part < b.Part
		},
		makeItem: func(key, payload int) compositeValue {
			return compositeValue{Group: key / 5, Part: key % 5, Payload: payload}
		},
		makeProbe: func(key int) compositeValue { return compositeValue{Group: key / 5, Part: key % 5} },
	}
	t.Run(composite.name, func(t *testing.T) { runGeneratedHistory(t, composite, 18, 140) })
}

func runGeneratedHistory[T any](t *testing.T, model historyModel[T], seeds, operations int) {
	t.Helper()
	for seed := range seeds {
		rng := rand.New(rand.NewSource(int64(seed + 4401)))
		list := New(model.less)
		reference := make([]T, 0)
		for step := range operations {
			key := rng.Intn(41)
			item := model.makeItem(key, seed*operations+step)
			switch rng.Intn(3) {
			case 0:
				wantNew := insertReference(&reference, item, model.less)
				if got := list.Insert(item); got != wantNew {
					t.Fatalf("seed=%d step=%d Insert outcome=%v want=%v", seed, step, got, wantNew)
				}
			case 1:
				wantDeleted := deleteReference(&reference, model.makeProbe(key), model.less)
				if got := list.Delete(model.makeProbe(key)); got != wantDeleted {
					t.Fatalf("seed=%d step=%d Delete outcome=%v want=%v", seed, step, got, wantDeleted)
				}
			case 2:
				probe := model.makeProbe(key)
				want, wantFound := referenceLowerBound(reference, probe, model.less)
				got, found := list.FirstGreaterOrEqual(probe)
				if found != wantFound || found && !sameByOrder(got, want, model.less) {
					t.Fatalf("seed=%d step=%d Seek found=%v want=%v", seed, step, found, wantFound)
				}
			}
			if got := list.ToSlice(); !reflect.DeepEqual(got, reference) {
				t.Fatalf("seed=%d step=%d contents mismatch", seed, step)
			}
			for probeKey := range 42 {
				probe := model.makeProbe(probeKey)
				want, wantFound := referenceLowerBound(reference, probe, model.less)
				got, found := list.FirstGreaterOrEqual(probe)
				if found != wantFound || found && !sameByOrder(got, want, model.less) {
					t.Fatalf("seed=%d step=%d probe=%d got=%v/%v want=%v/%v", seed, step, probeKey, got, found, want, wantFound)
				}
			}
		}
	}
}

func insertReference[T any](values *[]T, item T, less func(T, T) bool) bool {
	index := sort.Search(len(*values), func(i int) bool { return !less((*values)[i], item) })
	if index < len(*values) && !less(item, (*values)[index]) {
		(*values)[index] = item
		return false
	}
	*values = append(*values, item)
	copy((*values)[index+1:], (*values)[index:])
	(*values)[index] = item
	return true
}

func deleteReference[T any](values *[]T, item T, less func(T, T) bool) bool {
	index := sort.Search(len(*values), func(i int) bool { return !less((*values)[i], item) })
	if index == len(*values) || less(item, (*values)[index]) {
		return false
	}
	copy((*values)[index:], (*values)[index+1:])
	*values = (*values)[:len(*values)-1]
	return true
}

func referenceLowerBound[T any](values []T, probe T, less func(T, T) bool) (T, bool) {
	index := sort.Search(len(values), func(i int) bool { return !less(values[i], probe) })
	if index == len(values) {
		var zero T
		return zero, false
	}
	return values[index], true
}

func sameByOrder[T any](a, b T, less func(T, T) bool) bool {
	return !less(a, b) && !less(b, a)
}

var lowerBoundAllocationSink int

func TestLowerBoundAllocatesNothingAndDoesNotScanEveryElement(t *testing.T) {
	comparisons := 0
	list := New(func(a, b int) bool {
		comparisons++
		return a < b
	})
	const length = 4096
	for value := range length {
		list.Insert(value * 2)
	}
	probe := 6145
	allocations := testing.AllocsPerRun(1000, func() {
		value, found := list.FirstGreaterOrEqual(probe)
		if found {
			lowerBoundAllocationSink = value
		}
	})
	if allocations != 0 {
		t.Fatalf("seek allocations = %v, want 0", allocations)
	}
	comparisons = 0
	got, found := list.FirstGreaterOrEqual(probe)
	usedComparisons := comparisons
	if !found || got != 6146 {
		t.Fatalf("seek(%d) = %d, %v, want 6146, true", probe, got, found)
	}
	t.Logf("indexed seek visited %d comparators for %d stored values", usedComparisons, length)
	if usedComparisons == 0 || usedComparisons >= 64 {
		t.Fatalf("seek used %d comparator calls for %d nodes; expected indexed traversal", usedComparisons, length)
	}
}

func FuzzFirstGreaterOrEqualMatchesSortedModel(f *testing.F) {
	f.Add([]byte{0, 4, 1, 9, 0, 2, 2, 5, 1, 4, 2, 9})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, operations []byte) {
		if len(operations) > 256 {
			operations = operations[:256]
		}
		less := func(a, b keyedValue) bool { return a.Key < b.Key }
		list := New(less)
		reference := make([]keyedValue, 0)
		for index := 0; index+1 < len(operations); index += 2 {
			op, rawKey := operations[index], operations[index+1]
			key := int(rawKey % 32)
			probe := keyedValue{Key: key}
			switch op % 3 {
			case 0:
				item := keyedValue{Key: key, Payload: index + int(op)}
				if got, want := list.Insert(item), insertReference(&reference, item, less); got != want {
					t.Fatalf("insert got=%v want=%v", got, want)
				}
			case 1:
				if got, want := list.Delete(probe), deleteReference(&reference, probe, less); got != want {
					t.Fatalf("delete got=%v want=%v", got, want)
				}
			case 2:
				got, found := list.FirstGreaterOrEqual(probe)
				want, wantFound := referenceLowerBound(reference, probe, less)
				if found != wantFound || found && got != want {
					t.Fatalf("seek got=%+v/%v want=%+v/%v", got, found, want, wantFound)
				}
			}
			if !reflect.DeepEqual(list.ToSlice(), reference) {
				t.Fatal("contents differ from sorted model")
			}
		}
	})
}
