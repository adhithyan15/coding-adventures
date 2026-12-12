// Package storagelsmrunbatchschedule plans bounded left-to-right groups over
// ordered immutable runs without allocating a slice for the original runs.
package storagelsmrunbatchschedule

import "errors"

// ErrInvalidFanIn reports a fan-in smaller than two.
var ErrInvalidFanIn = errors.New("LSM run batch schedule: fan-in must be at least two")

// Schedule is an immutable, allocation-free description of repeated
// left-to-right grouping. Its zero value describes zero runs and zero passes.
type Schedule struct {
	runCount  uint64
	fanIn     uint64
	passCount uint64
}

// Pass is one immutable grouping step. InputCount and OutputCount refer to
// positions in this pass, not to byte data or run contents.
type Pass struct {
	index       uint64
	inputCount  uint64
	outputCount uint64
	fanIn       uint64
}

// Span is a half-open interval of positions. For Pass.Batch it indexes the
// previous pass's outputs, or original runs for pass zero. For
// Schedule.SourceSpanAt it always indexes original runs.
type Span struct {
	Start uint64
	End   uint64
}

// Compose plans contiguous groups of at most fanIn adjacent runs until one
// group remains. Groups stay in input order, so precedence of the earliest
// source run remains implicit and unchanged across passes. The schedule stores
// only three counters; construction does not allocate in proportion to
// runCount. Zero or one run needs no merge pass.
func Compose(runCount, fanIn uint64) (Schedule, error) {
	if fanIn < 2 {
		return Schedule{}, ErrInvalidFanIn
	}

	count := runCount
	var passCount uint64
	for count > 1 {
		count = ceilDiv(count, fanIn)
		passCount++
	}
	return Schedule{runCount: runCount, fanIn: fanIn, passCount: passCount}, nil
}

// RunCount reports the original number of runs.
func (schedule Schedule) RunCount() uint64 { return schedule.runCount }

// FanIn reports the maximum number of adjacent inputs in each group.
func (schedule Schedule) FanIn() uint64 { return schedule.fanIn }

// PassCount reports how many grouping passes are needed to reach one output.
func (schedule Schedule) PassCount() uint64 { return schedule.passCount }

// Index reports this pass's zero-based position in the schedule.
func (pass Pass) Index() uint64 { return pass.index }

// InputCount reports the number of adjacent items entering this pass.
func (pass Pass) InputCount() uint64 { return pass.inputCount }

// OutputCount reports the number of groups produced by this pass.
func (pass Pass) OutputCount() uint64 { return pass.outputCount }

// FanIn reports the maximum group width for this pass.
func (pass Pass) FanIn() uint64 { return pass.fanIn }

// PassAt returns one pass. Pass descriptions contain no caller-owned slices
// and cannot mutate the schedule. Out-of-range indexes return false.
func (schedule Schedule) PassAt(index uint64) (Pass, bool) {
	if index >= schedule.passCount || schedule.runCount <= 1 || schedule.fanIn < 2 {
		return Pass{}, false
	}
	count := schedule.runCount
	for current := uint64(0); current < index; current++ {
		count = ceilDiv(count, schedule.fanIn)
	}
	return Pass{
		index:       index,
		inputCount:  count,
		outputCount: ceilDiv(count, schedule.fanIn),
		fanIn:       schedule.fanIn,
	}, true
}

// Batch returns the half-open input-position range for outputIndex. It
// validates the pass's private invariants before doing arithmetic, so a zero
// Pass or malformed value cannot wrap an index. The last group may be short.
func (pass Pass) Batch(outputIndex uint64) (Span, bool) {
	if pass.fanIn < 2 || pass.inputCount == 0 || pass.outputCount == 0 || outputIndex >= pass.outputCount {
		return Span{}, false
	}
	start := outputIndex * pass.fanIn
	remaining := pass.inputCount - start
	length := pass.fanIn
	if remaining < length {
		length = remaining
	}
	return Span{Start: start, End: start + length}, true
}

// SourceSpanAt maps one pass output back to its contiguous range of original
// runs. It recomputes at most one bounded schedule's pass counts and allocates
// nothing. Out-of-range passes or group indexes return false.
func (schedule Schedule) SourceSpanAt(passIndex, outputIndex uint64) (Span, bool) {
	pass, ok := schedule.PassAt(passIndex)
	if !ok {
		return Span{}, false
	}
	if _, ok := pass.Batch(outputIndex); !ok {
		return Span{}, false
	}
	span := Span{Start: outputIndex, End: outputIndex + 1}
	for depth := uint64(0); depth <= passIndex; depth++ {
		span.Start = multiplyClamped(span.Start, schedule.fanIn, schedule.runCount)
		span.End = multiplyClamped(span.End, schedule.fanIn, schedule.runCount)
	}
	if span.Start >= span.End || span.End > schedule.runCount {
		return Span{}, false
	}
	return span, true
}

func ceilDiv(count, divisor uint64) uint64 {
	quotient := count / divisor
	if count%divisor != 0 {
		quotient++
	}
	return quotient
}

func multiplyClamped(value, multiplier, limit uint64) uint64 {
	if value == 0 || limit == 0 {
		return 0
	}
	if value > limit/multiplier {
		return limit
	}
	return value * multiplier
}
