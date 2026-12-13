package storagelsmrunbatchschedule

import (
	"math"
	"math/big"
	"testing"
)

func TestComposeZeroAndOneRunNeedNoPasses(t *testing.T) {
	for _, count := range []uint64{0, 1} {
		schedule, err := Compose(count, 2)
		if err != nil || schedule.RunCount() != count || schedule.PassCount() != 0 {
			t.Fatalf("Compose(%d,2)=(%+v,%v)", count, schedule, err)
		}
		if _, ok := schedule.PassAt(0); ok {
			t.Fatalf("single/empty schedule exposed a pass: %+v", schedule)
		}
	}
	if schedule, err := Compose(0, 1); schedule != (Schedule{}) || err != ErrInvalidFanIn {
		t.Fatalf("invalid empty schedule=(%+v,%v)", schedule, err)
	}
}

func TestContiguousGroupsPreserveLeftToRightPrecedence(t *testing.T) {
	schedule, err := Compose(11, 3)
	if err != nil {
		t.Fatal(err)
	}
	if schedule.PassCount() != 3 {
		t.Fatalf("pass count=%d, want 3", schedule.PassCount())
	}
	wantPasses := []struct {
		input, output uint64
		groups        []Span
	}{
		{11, 4, []Span{{0, 3}, {3, 6}, {6, 9}, {9, 11}}},
		{4, 2, []Span{{0, 3}, {3, 4}}},
		{2, 1, []Span{{0, 2}}},
	}
	for passIndex, want := range wantPasses {
		pass, ok := schedule.PassAt(uint64(passIndex))
		if !ok || pass.InputCount() != want.input || pass.OutputCount() != want.output || pass.FanIn() != 3 {
			t.Fatalf("pass %d=(%+v,%t), want input=%d output=%d", passIndex, pass, ok, want.input, want.output)
		}
		for outputIndex, expected := range want.groups {
			got, ok := pass.Batch(uint64(outputIndex))
			if !ok || got != expected {
				t.Fatalf("pass %d batch %d=(%+v,%t), want %+v", passIndex, outputIndex, got, ok, expected)
			}
		}
	}
	for index, want := range []Span{{0, 9}, {9, 11}} {
		got, ok := schedule.SourceSpanAt(1, uint64(index))
		if !ok || got != want {
			t.Fatalf("pass 1 source span %d=(%+v,%t), want %+v", index, got, ok, want)
		}
	}
	if got, ok := schedule.SourceSpanAt(2, 0); !ok || got != (Span{Start: 0, End: 11}) {
		t.Fatalf("final source span=(%+v,%t)", got, ok)
	}
}

func TestPassBatchesAreLeftToRightContiguous(t *testing.T) {
	schedule, err := Compose(10, 4)
	if err != nil {
		t.Fatal(err)
	}
	pass, ok := schedule.PassAt(0)
	if !ok {
		t.Fatal("missing first pass")
	}
	var cursor uint64
	for index := uint64(0); index < pass.OutputCount(); index++ {
		group, ok := pass.Batch(index)
		if !ok || group.Start != cursor || group.End <= group.Start {
			t.Fatalf("group %d=%+v ok=%t after %d", index, group, ok, cursor)
		}
		cursor = group.End
	}
	if cursor != pass.InputCount() {
		t.Fatalf("last group ends at %d, want %d", cursor, pass.InputCount())
	}
}

func TestOutOfRangeLookupsReturnFalse(t *testing.T) {
	schedule, err := Compose(11, 3)
	if err != nil {
		t.Fatal(err)
	}
	if pass, ok := schedule.PassAt(schedule.PassCount()); ok || pass != (Pass{}) {
		t.Fatalf("out-of-range pass=(%+v,%t)", pass, ok)
	}
	pass, _ := schedule.PassAt(0)
	func() {
		defer func() {
			if recovered := recover(); recovered != nil {
				t.Errorf("out-of-range batch panicked: %v", recovered)
			}
		}()
		span, ok := pass.Batch(pass.OutputCount())
		if ok || span != (Span{}) {
			t.Errorf("out-of-range batch=(%+v,%t)", span, ok)
		}
	}()
	if span, ok := (Pass{}).Batch(0); ok || span != (Span{}) {
		t.Fatalf("zero pass batch=(%+v,%t)", span, ok)
	}
	if span, ok := schedule.SourceSpanAt(schedule.PassCount(), 0); ok || span != (Span{}) {
		t.Fatalf("out-of-range source span=(%+v,%t)", span, ok)
	}
}

func TestUint64MaximumCountsDoNotOverflow(t *testing.T) {
	maximum := uint64(math.MaxUint64)
	schedule, err := Compose(maximum, 2)
	if err != nil {
		t.Fatal(err)
	}
	if schedule.PassCount() != 64 {
		t.Fatalf("MaxUint64 fan-in 2 pass count=%d, want 64", schedule.PassCount())
	}
	first, ok := schedule.PassAt(0)
	if !ok || first.InputCount() != maximum || first.OutputCount() != uint64(1)<<63 {
		t.Fatalf("first pass=(%+v,%t)", first, ok)
	}
	last, ok := first.Batch(first.OutputCount() - 1)
	if !ok || last != (Span{Start: maximum - 1, End: maximum}) {
		t.Fatalf("final first-pass batch=(%+v,%t)", last, ok)
	}
	whole, ok := schedule.SourceSpanAt(schedule.PassCount()-1, 0)
	if !ok || whole != (Span{Start: 0, End: maximum}) {
		t.Fatalf("MaxUint64 final source span=(%+v,%t)", whole, ok)
	}

	widest, err := Compose(maximum, maximum)
	if err != nil || widest.PassCount() != 1 {
		t.Fatalf("MaxUint64 fan-in schedule=(%+v,%v)", widest, err)
	}
	pass, _ := widest.PassAt(0)
	if got, ok := pass.Batch(0); !ok || got != (Span{Start: 0, End: maximum}) {
		t.Fatalf("widest batch=(%+v,%t)", got, ok)
	}
}

func TestSmallSchedulesMatchEnumeratedGrouping(t *testing.T) {
	for runCount := uint64(0); runCount <= 160; runCount++ {
		for fanIn := uint64(2); fanIn <= 13; fanIn++ {
			schedule, err := Compose(runCount, fanIn)
			if err != nil {
				t.Fatalf("Compose(%d,%d): %v", runCount, fanIn, err)
			}
			currentCount := runCount
			for passIndex := uint64(0); passIndex < schedule.PassCount(); passIndex++ {
				pass, ok := schedule.PassAt(passIndex)
				if !ok || pass.InputCount() != currentCount || pass.OutputCount() != referenceCeilDiv(currentCount, fanIn) {
					t.Fatalf("schedule=(%d,%d), pass %d=%+v", runCount, fanIn, passIndex, pass)
				}
				var inputPosition uint64
				for outputIndex := uint64(0); outputIndex < pass.OutputCount(); outputIndex++ {
					wantEnd := inputPosition + fanIn
					if wantEnd > currentCount {
						wantEnd = currentCount
					}
					want := Span{Start: inputPosition, End: wantEnd}
					got, ok := pass.Batch(outputIndex)
					if !ok || got != want {
						t.Fatalf("schedule=(%d,%d), pass=%d output=%d got=%+v want=%+v", runCount, fanIn, passIndex, outputIndex, got, want)
					}
					source, ok := schedule.SourceSpanAt(passIndex, outputIndex)
					wantSource := referenceSourceSpan(runCount, fanIn, passIndex, outputIndex)
					if !ok || source != wantSource {
						t.Fatalf("schedule=(%d,%d), pass=%d output=%d source=%+v want=%+v", runCount, fanIn, passIndex, outputIndex, source, wantSource)
					}
					inputPosition = wantEnd
				}
				if inputPosition != currentCount {
					t.Fatalf("groups ended at %d, want %d", inputPosition, currentCount)
				}
				currentCount = pass.OutputCount()
			}
			if runCount > 1 && currentCount != 1 {
				t.Fatalf("schedule(%d,%d) ended with %d groups", runCount, fanIn, currentCount)
			}
		}
	}
}

func FuzzRunBatchSchedule(f *testing.F) {
	f.Add(uint64(0), uint64(2))
	f.Add(uint64(1), uint64(9))
	f.Add(uint64(11), uint64(3))
	f.Add(uint64(math.MaxUint64), uint64(2))
	f.Add(uint64(math.MaxUint64), uint64(math.MaxUint64))
	f.Add(uint64(7), uint64(1))
	f.Fuzz(func(t *testing.T, runCount, fanIn uint64) {
		schedule, err := Compose(runCount, fanIn)
		if fanIn < 2 {
			if err != ErrInvalidFanIn || schedule != (Schedule{}) {
				t.Fatalf("invalid fan-in result=(%+v,%v)", schedule, err)
			}
			return
		}
		if err != nil || schedule.RunCount() != runCount || schedule.FanIn() != fanIn {
			t.Fatalf("Compose(%d,%d)=(%+v,%v)", runCount, fanIn, schedule, err)
		}
		count := runCount
		for passIndex := uint64(0); passIndex < schedule.PassCount(); passIndex++ {
			pass, ok := schedule.PassAt(passIndex)
			wantOutputs := referenceCeilDiv(count, fanIn)
			if !ok || pass.InputCount() != count || pass.OutputCount() != wantOutputs {
				t.Fatalf("pass %d=(%+v,%t) count=%d want outputs=%d", passIndex, pass, ok, count, wantOutputs)
			}
			for _, outputIndex := range sampleGroups(wantOutputs) {
				batch, ok := pass.Batch(outputIndex)
				if !ok || batch.Start >= batch.End || batch.End > count {
					t.Fatalf("pass=%d group=%d batch=%+v ok=%t count=%d", passIndex, outputIndex, batch, ok, count)
				}
				want := referenceSourceSpan(runCount, fanIn, passIndex, outputIndex)
				got, ok := schedule.SourceSpanAt(passIndex, outputIndex)
				if !ok || got != want {
					t.Fatalf("source span pass=%d group=%d got=%+v want=%+v ok=%t", passIndex, outputIndex, got, want, ok)
				}
			}
			first, _ := pass.Batch(0)
			last, _ := pass.Batch(pass.OutputCount() - 1)
			if first.Start != 0 || last.End != count {
				t.Fatalf("pass=%d does not cover input: first=%+v last=%+v count=%d", passIndex, first, last, count)
			}
			count = wantOutputs
		}
		if runCount <= 1 {
			if schedule.PassCount() != 0 {
				t.Fatalf("small input has passes: %+v", schedule)
			}
		} else if count != 1 {
			t.Fatalf("final count=%d", count)
		}
	})
}

func sampleGroups(count uint64) []uint64 {
	if count == 0 {
		return nil
	}
	last := count - 1
	if last == 0 {
		return []uint64{0}
	}
	middle := last / 2
	if middle == 0 || middle == last {
		return []uint64{0, last}
	}
	return []uint64{0, middle, last}
}

func referenceCeilDiv(count, divisor uint64) uint64 {
	quotient := count / divisor
	if count%divisor != 0 {
		quotient++
	}
	return quotient
}

func referenceSourceSpan(runCount, fanIn, passIndex, outputIndex uint64) Span {
	width := new(big.Int).SetUint64(1)
	factor := new(big.Int).SetUint64(fanIn)
	for index := uint64(0); index <= passIndex; index++ {
		width.Mul(width, factor)
	}
	start := new(big.Int).Mul(new(big.Int).SetUint64(outputIndex), width)
	end := new(big.Int).Add(new(big.Int).SetUint64(outputIndex), big.NewInt(1))
	end.Mul(end, width)
	limit := new(big.Int).SetUint64(runCount)
	if start.Cmp(limit) > 0 {
		start.Set(limit)
	}
	if end.Cmp(limit) > 0 {
		end.Set(limit)
	}
	return Span{Start: start.Uint64(), End: end.Uint64()}
}

func TestSpanValuesAreDetachedFromSchedule(t *testing.T) {
	schedule, err := Compose(7, 2)
	if err != nil {
		t.Fatal(err)
	}
	pass, _ := schedule.PassAt(0)
	span, ok := pass.Batch(0)
	if !ok {
		t.Fatal("missing batch")
	}
	span.Start = 5
	if next, ok := pass.Batch(0); !ok || next != (Span{Start: 0, End: 2}) {
		t.Fatalf("mutated returned span changed pass: %+v", next)
	}
}
