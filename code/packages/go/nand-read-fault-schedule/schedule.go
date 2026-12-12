// Package nandreadfaultschedule provides immutable ordinal schedules for
// one-shot retryable NAND read faults.
package nandreadfaultschedule

import "errors"

const (
	maxBlocks        = 1_024
	maxPagesPerBlock = 256
	maxEvents        = 4_096
	maxAttempt       = uint64(9_007_199_254_740_991)
)

var (
	ErrGeometry      = errors.New("schedule geometry outside supported range")
	ErrTooManyEvents = errors.New("too many scheduled read faults")
	ErrEventAttempt  = errors.New("invalid scheduled read attempt ordinal")
	ErrBlock         = errors.New("block index out of range")
	ErrPage          = errors.New("page index out of range")
	ErrUnconfigured  = errors.New("read fault schedule is unconfigured")
	ErrAttemptLimit  = errors.New("read attempt limit reached")
)

// Event injects one retryable read fault at one exact accepted-read ordinal
// and physical address.
type Event struct {
	Attempt uint64
	Block   int
	Page    int
}

// Decision is the schedule's result for one admitted read attempt.
type Decision uint8

const (
	PassThrough Decision = iota
	Retryable
)

// Schedule is an immutable value. Successors share only the private event
// slice created by New; callers cannot obtain or mutate that storage.
type Schedule struct {
	blocks        int
	pagesPerBlock int
	events        []Event
	attempt       uint64
	nextEvent     int
	configured    bool
}

// New validates and copies a one-shot event schedule.
func New(blocks, pagesPerBlock int, events []Event) (Schedule, error) {
	if blocks < 1 || blocks > maxBlocks || pagesPerBlock < 1 || pagesPerBlock > maxPagesPerBlock {
		return Schedule{}, ErrGeometry
	}
	if len(events) > maxEvents {
		return Schedule{}, ErrTooManyEvents
	}
	var previous uint64
	for _, event := range events {
		if event.Attempt == 0 || event.Attempt > maxAttempt || event.Attempt <= previous {
			return Schedule{}, ErrEventAttempt
		}
		if event.Block < 0 || event.Block >= blocks {
			return Schedule{}, ErrBlock
		}
		if event.Page < 0 || event.Page >= pagesPerBlock {
			return Schedule{}, ErrPage
		}
		previous = event.Attempt
	}
	ownedEvents := append([]Event(nil), events...)
	return Schedule{
		blocks: blocks, pagesPerBlock: pagesPerBlock, events: ownedEvents,
		configured: true,
	}, nil
}

// Advance consumes one admitted attempt, or returns the unchanged predecessor
// and a typed refusal. An event at this ordinal expires even when its address
// does not match the requested page.
func (schedule Schedule) Advance(block, page int) (Schedule, Decision, error) {
	if !schedule.configured {
		return schedule, PassThrough, ErrUnconfigured
	}
	if block < 0 || block >= schedule.blocks {
		return schedule, PassThrough, ErrBlock
	}
	if page < 0 || page >= schedule.pagesPerBlock {
		return schedule, PassThrough, ErrPage
	}
	if schedule.attempt >= maxAttempt {
		return schedule, PassThrough, ErrAttemptLimit
	}

	nextAttempt := schedule.attempt + 1
	nextEvent := schedule.nextEvent
	decision := PassThrough
	if nextEvent < len(schedule.events) && schedule.events[nextEvent].Attempt == nextAttempt {
		event := schedule.events[nextEvent]
		if event.Block == block && event.Page == page {
			decision = Retryable
		}
		// The scheduled ordinal has happened. A wrong address consumes that
		// ordinal and expires the one-shot fault just as an exact match does.
		nextEvent++
	}

	next := schedule
	next.attempt = nextAttempt
	next.nextEvent = nextEvent
	return next, decision, nil
}

// Attempt returns the number of admitted read attempts. The zero value
// schedule therefore reports zero.
func (schedule Schedule) Attempt() uint64 {
	return schedule.attempt
}
