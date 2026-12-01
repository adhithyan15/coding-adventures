package storageclienthistoryorder

import (
	"encoding/binary"
	"errors"
	"reflect"
	"testing"
)

func TestPredecessorsSparseRanksAndInputPermutations(t *testing.T) {
	histories := [][]Interval{
		{{Begin: 100, End: 200}, {Begin: 1, End: 2}, {Begin: 50, End: 80}},
		{{Begin: 50, End: 80}, {Begin: 1, End: 2}, {Begin: 100, End: 200}},
		{{Begin: 1, End: 2}, {Begin: 50, End: 80}, {Begin: 100, End: 200}},
	}
	wants := [][]uint64{{0b110, 0, 0b010}, {0b010, 0, 0b011}, {0, 0b001, 0b011}}
	for index, history := range histories {
		got, err := Predecessors(history)
		if err != nil {
			t.Fatalf("history %d: %v", index, err)
		}
		if !reflect.DeepEqual(got, wants[index]) {
			t.Fatalf("history %d masks=%b want=%b", index, got, wants[index])
		}
	}
}

func TestOverlappingIntervalsHaveNoOrder(t *testing.T) {
	intervals := []Interval{{Begin: 1, End: 5}, {Begin: 2, End: 7}}
	masks, err := Predecessors(intervals)
	if err != nil || !reflect.DeepEqual(masks, []uint64{0, 0}) {
		t.Fatalf("overlapping intervals have artificial order: masks=%v err=%v", masks, err)
	}
}

func TestPredecessorsMarksAllSixtyFourOperationBitsAndOwnsResult(t *testing.T) {
	intervals := make([]Interval, MaxOperations)
	intervals[0] = Interval{Begin: 1, End: 2}
	intervals[1] = Interval{Begin: 1_000, End: 2_000}
	for index := 2; index < len(intervals); index++ {
		intervals[index] = Interval{Begin: uint64(index * 2), End: uint64(index*2 + 1)}
	}
	original := append([]Interval(nil), intervals...)
	first, err := Predecessors(intervals)
	if err != nil {
		t.Fatal(err)
	}
	expected := ^(uint64(1) << 1)
	if first[1] != expected || first[1]&1 == 0 || first[1]&(uint64(1)<<63) == 0 {
		t.Fatalf("mask one=%064b, expected every bit except itself", first[1])
	}
	second, err := Predecessors(intervals)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(intervals, original) {
		t.Fatal("input intervals changed")
	}
	first[0] = 0
	if second[1] != expected {
		t.Fatal("a later call shared mask storage with the first result")
	}
}

func TestPredecessorsEmptyAndCapacity(t *testing.T) {
	if got, err := Predecessors(nil); got != nil || err != nil {
		t.Fatalf("empty history=(%v,%v), want (nil,nil)", got, err)
	}
	tooMany := make([]Interval, MaxOperations+1)
	if got, err := Predecessors(tooMany); got != nil || err != ErrCapacity {
		t.Fatalf("capacity refusal=(%v,%v)", got, err)
	}
	tooMany[0] = Interval{}
	if _, err := Predecessors(tooMany); err != ErrCapacity {
		t.Fatalf("capacity must precede malformed intervals, got %v", err)
	}
}

func TestPredecessorsCompetingRefusalOrderAndExactIndex(t *testing.T) {
	const aboveSafeRank = maxSafeRank + 1
	cases := []struct {
		name      string
		intervals []Interval
		index     int
		cause     error
	}{
		{"begin-before-end", []Interval{{Begin: 0, End: 0}}, 0, ErrBegin},
		{"end-before-interval", []Interval{{Begin: 9, End: 0}}, 0, ErrEnd},
		{"interval-before-duplicate", []Interval{{Begin: 1, End: 5}, {Begin: 5, End: 5}}, 1, ErrInterval},
		{"begin-matches-prior-begin", []Interval{{Begin: 1, End: 3}, {Begin: 1, End: 4}}, 1, ErrDuplicateEvent},
		{"begin-matches-prior-end", []Interval{{Begin: 1, End: 3}, {Begin: 3, End: 4}}, 1, ErrDuplicateEvent},
		{"end-matches-prior-end", []Interval{{Begin: 1, End: 5}, {Begin: 2, End: 5}}, 1, ErrDuplicateEvent},
		{"end-matches-prior-begin", []Interval{{Begin: 3, End: 4}, {Begin: 1, End: 3}}, 1, ErrDuplicateEvent},
		{"begin-over-maximum", []Interval{{Begin: aboveSafeRank, End: aboveSafeRank}}, 0, ErrBegin},
		{"end-over-maximum", []Interval{{Begin: maxSafeRank - 1, End: aboveSafeRank}}, 0, ErrEnd},
		{"later-index-first", []Interval{{Begin: 1, End: 2}, {Begin: 0, End: 0}}, 1, ErrBegin},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			got, err := Predecessors(test.intervals)
			if got != nil {
				t.Fatalf("refusal returned partial masks: %v", got)
			}
			var intervalError *IntervalError
			if !errors.As(err, &intervalError) || intervalError.Index != test.index || intervalError.Cause != test.cause || !errors.Is(err, test.cause) {
				t.Fatalf("error=%#v, want index=%d cause=%v", err, test.index, test.cause)
			}
			if message := intervalError.Error(); message == "" {
				t.Fatal("typed interval error has an empty message")
			}
		})
	}
}

func TestPredecessorsTreatsEqualEndpointsAsDuplicateEvents(t *testing.T) {
	for _, intervals := range [][]Interval{
		{{Begin: 1, End: 4}, {Begin: 4, End: 7}},
		{{Begin: 1, End: 5}, {Begin: 3, End: 5}},
	} {
		if got, err := Predecessors(intervals); got != nil || !errors.Is(err, ErrDuplicateEvent) {
			t.Fatalf("equal endpoint=(%v,%v), want duplicate refusal", got, err)
		}
	}
}

func TestPredecessorsMatchesExhaustiveIndependentShortHistories(t *testing.T) {
	choices := make([]Interval, 0, 21)
	for begin := uint64(1); begin <= 8; begin++ {
		for end := begin + 1; end <= 8; end++ {
			choices = append(choices, Interval{Begin: begin, End: end})
		}
	}
	historiesChecked := 0
	var visit func([]Interval, map[uint64]bool)
	visit = func(history []Interval, seen map[uint64]bool) {
		historiesChecked++
		want, wantCause, wantIndex := referencePredecessors(history)
		got, err := Predecessors(history)
		if wantCause == nil {
			if err != nil || !reflect.DeepEqual(got, want) {
				t.Fatalf("history=%v got=%v err=%v want=%v", history, got, err, want)
			}
		} else {
			var intervalError *IntervalError
			if !errors.As(err, &intervalError) || intervalError.Index != wantIndex || intervalError.Cause != wantCause || got != nil {
				t.Fatalf("history=%v got=%v err=%v want index=%d cause=%v", history, got, err, wantIndex, wantCause)
			}
		}
		if len(history) == 4 {
			return
		}
		for _, candidate := range choices {
			if seen[candidate.Begin] || seen[candidate.End] {
				continue
			}
			nextSeen := make(map[uint64]bool, len(seen)+2)
			for rank, used := range seen {
				nextSeen[rank] = used
			}
			nextSeen[candidate.Begin], nextSeen[candidate.End] = true, true
			visit(append(history, candidate), nextSeen)
		}
	}
	visit(nil, make(map[uint64]bool))
	if historiesChecked != 5_489 {
		t.Fatalf("independent enumeration visited %d histories, want 5489", historiesChecked)
	}
}

// referencePredecessors intentionally validates and derives masks in two
// separate passes, independent of the production map-and-bit loop.
func referencePredecessors(history []Interval) ([]uint64, error, int) {
	if len(history) > MaxOperations {
		return nil, ErrCapacity, -1
	}
	if len(history) == 0 {
		return nil, nil, -1
	}
	for index, interval := range history {
		if interval.Begin == 0 || interval.Begin > maxSafeRank {
			return nil, ErrBegin, index
		}
		if interval.End == 0 || interval.End > maxSafeRank {
			return nil, ErrEnd, index
		}
		if interval.Begin >= interval.End {
			return nil, ErrInterval, index
		}
		for previous := 0; previous < index; previous++ {
			prior := history[previous]
			if interval.Begin == prior.Begin || interval.Begin == prior.End || interval.End == prior.Begin || interval.End == prior.End {
				return nil, ErrDuplicateEvent, index
			}
		}
	}
	masks := make([]uint64, len(history))
	for operation := range history {
		for candidate := len(history) - 1; candidate >= 0; candidate-- {
			masks[operation] <<= 1
			if history[candidate].End < history[operation].Begin {
				masks[operation] |= 1
			}
		}
	}
	return masks, nil, -1
}

func FuzzPredecessors(f *testing.F) {
	f.Add(encodeIntervals([]Interval{{Begin: 100, End: 200}, {Begin: 1, End: 2}}))
	f.Add(encodeIntervals([]Interval{{Begin: maxSafeRank - 10, End: maxSafeRank - 5}, {Begin: maxSafeRank - 4, End: maxSafeRank}}))
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > MaxOperations*16 {
			input = input[:MaxOperations*16]
		}
		count := len(input) / 16
		intervals := make([]Interval, count)
		for index := range intervals {
			begin := binary.LittleEndian.Uint64(input[index*16:])
			end := binary.LittleEndian.Uint64(input[index*16+8:])
			intervals[index] = Interval{Begin: begin, End: end}
		}
		want, cause, index := referencePredecessors(intervals)
		got, err := Predecessors(intervals)
		if cause == nil {
			if err != nil || !reflect.DeepEqual(got, want) {
				t.Fatalf("got (%v,%v), want masks %v", got, err, want)
			}
			return
		}
		var intervalError *IntervalError
		if !errors.As(err, &intervalError) || intervalError.Index != index || intervalError.Cause != cause || got != nil {
			t.Fatalf("got (%v,%v), want index %d cause %v", got, err, index, cause)
		}
	})
}

func encodeIntervals(intervals []Interval) []byte {
	encoded := make([]byte, len(intervals)*16)
	for index, interval := range intervals {
		binary.LittleEndian.PutUint64(encoded[index*16:], interval.Begin)
		binary.LittleEndian.PutUint64(encoded[index*16+8:], interval.End)
	}
	return encoded
}
