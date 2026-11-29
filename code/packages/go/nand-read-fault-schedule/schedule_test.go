package nandreadfaultschedule

import (
	"errors"
	"math/rand"
	"reflect"
	"testing"
)

type modelSchedule struct {
	blocks        int
	pagesPerBlock int
	events        map[uint64]Event
	attempt       uint64
	configured    bool
}

func TestEverySmallScheduleAndAddressHistoryMatchesEventMap(t *testing.T) {
	checked := 0
	for blocks := 1; blocks <= 2; blocks++ {
		for pages := 1; pages <= 2; pages++ {
			addresses := smallAddresses(blocks, pages)
			eventSchedules := smallEventSchedules(blocks, pages)
			for _, events := range eventSchedules {
				schedule, err := New(blocks, pages, events)
				if err != nil {
					t.Fatalf("generated schedule rejected: %+v: %v", events, err)
				}
				model := newModelSchedule(blocks, pages, events)
				for depth := 0; depth <= 2; depth++ {
					var visit func(Schedule, modelSchedule, []address)
					visit = func(runtime Schedule, oracle modelSchedule, history []address) {
						if len(history) == depth {
							checked++
							return
						}
						for _, request := range addresses {
							next, decision, gotErr := runtime.Advance(request.block, request.page)
							want, wantDecision, wantErr := oracleAdvance(oracle, request.block, request.page)
							if !sameFaultError(gotErr, wantErr) || decision != wantDecision || next.Attempt() != want.attempt {
								t.Fatalf("geometry=%dx%d events=%+v history=%v request=%+v => %d/%d/%v; want %d/%d/%v", blocks, pages, events, history, request, next.Attempt(), decision, gotErr, want.attempt, wantDecision, wantErr)
							}
							visit(next, want, append(history, request))
						}
					}
					visit(schedule, model, nil)
				}
			}
		}
	}
	if checked < 20_000 {
		t.Fatalf("small-schedule enumeration unexpectedly small: %d", checked)
	}
	t.Logf("bounded schedule/address/history enumeration: %d leaves", checked)
}

func TestNewValidationPrecedenceAndEventBounds(t *testing.T) {
	tooMany := make([]Event, maxEvents+1)
	for index := range tooMany {
		tooMany[index] = Event{Attempt: uint64(index + 1), Block: 0, Page: 0}
	}
	if _, err := New(0, 0, tooMany); !errors.Is(err, ErrGeometry) {
		t.Fatalf("geometry must precede event cap: %v", err)
	}
	tooMany[0] = Event{}
	if _, err := New(1, 1, tooMany); !errors.Is(err, ErrTooManyEvents) {
		t.Fatalf("event cap must precede event declarations: %v", err)
	}
	tooMany[0] = Event{Attempt: 1, Block: 0, Page: 0}
	accepted, err := New(1, 1, tooMany[:maxEvents])
	if err != nil || accepted.Attempt() != 0 {
		t.Fatalf("maximum event list should construct: %v", err)
	}
	for _, testCase := range []struct {
		name   string
		events []Event
		want   error
	}{
		{"zero ordinal precedes address", []Event{{Block: -1, Page: -1}}, ErrEventAttempt},
		{"invalid block precedes page", []Event{{Attempt: 1, Block: -1, Page: -1}}, ErrBlock},
		{"invalid page follows block", []Event{{Attempt: 1, Block: 0, Page: 1}}, ErrPage},
		{"duplicate ordinal", []Event{{Attempt: 1}, {Attempt: 1}}, ErrEventAttempt},
		{"decreasing ordinal", []Event{{Attempt: 2}, {Attempt: 1}}, ErrEventAttempt},
		{"portable ordinal over limit", []Event{{Attempt: maxAttempt + 1}}, ErrEventAttempt},
	} {
		t.Run(testCase.name, func(t *testing.T) {
			if _, err := New(1, 1, testCase.events); !errors.Is(err, testCase.want) {
				t.Fatalf("New error=%v, want %v", err, testCase.want)
			}
		})
	}
}

func TestAdvancePrecedenceDoesNotConsumeInvalidRequests(t *testing.T) {
	var zero Schedule
	if successor, decision, err := zero.Advance(0, 0); !errors.Is(err, ErrUnconfigured) || decision != PassThrough || successor.Attempt() != 0 {
		t.Fatalf("zero schedule result=%d/%d/%v", successor.Attempt(), decision, err)
	}
	schedule, err := New(1, 2, []Event{{Attempt: 1, Block: 0, Page: 1}})
	if err != nil {
		t.Fatal(err)
	}
	for _, request := range []struct {
		block, page int
		want        error
	}{{-1, 2, ErrBlock}, {0, -1, ErrPage}, {0, 2, ErrPage}} {
		successor, decision, callErr := schedule.Advance(request.block, request.page)
		if !errors.Is(callErr, request.want) || decision != PassThrough || successor.Attempt() != 0 {
			t.Fatalf("invalid request %+v changed schedule: attempt=%d decision=%d error=%v", request, successor.Attempt(), decision, callErr)
		}
	}
	matched, decision, err := schedule.Advance(0, 1)
	if err != nil || decision != Retryable || matched.Attempt() != 1 {
		t.Fatalf("valid attempt after invalid requests=%d/%d/%v", matched.Attempt(), decision, err)
	}
}

func TestWrongAddressConsumesOrdinalAndExpiresEvent(t *testing.T) {
	schedule, err := New(1, 2, []Event{{Attempt: 1, Block: 0, Page: 0}, {Attempt: 2, Block: 0, Page: 1}})
	if err != nil {
		t.Fatal(err)
	}
	wrong, decision, err := schedule.Advance(0, 1)
	if err != nil || decision != PassThrough || wrong.Attempt() != 1 {
		t.Fatalf("wrong address at event ordinal should pass through: %d/%d/%v", wrong.Attempt(), decision, err)
	}
	second, decision, err := wrong.Advance(0, 1)
	if err != nil || decision != Retryable || second.Attempt() != 2 {
		t.Fatalf("later event after expiry should retry: %d/%d/%v", second.Attempt(), decision, err)
	}
}

func TestCallerEventMutationAndPredecessorBranches(t *testing.T) {
	events := []Event{{Attempt: 1, Block: 0, Page: 0}, {Attempt: 2, Block: 0, Page: 1}}
	schedule, err := New(1, 2, events)
	if err != nil {
		t.Fatal(err)
	}
	events[0].Page = 1
	rootPass, decision, err := schedule.Advance(0, 1)
	if err != nil || decision != PassThrough || rootPass.Attempt() != 1 {
		t.Fatalf("mutating caller events changed constructed config: %d/%d/%v", rootPass.Attempt(), decision, err)
	}
	rootRetry, decision, err := schedule.Advance(0, 0)
	if err != nil || decision != Retryable || rootRetry.Attempt() != 1 {
		t.Fatalf("branch from predecessor lost first event: %d/%d/%v", rootRetry.Attempt(), decision, err)
	}
	left, leftDecision, err := rootPass.Advance(0, 1)
	if err != nil || leftDecision != Retryable || left.Attempt() != 2 {
		t.Fatalf("first successor branch=%d/%d/%v", left.Attempt(), leftDecision, err)
	}
	right, rightDecision, err := rootRetry.Advance(0, 1)
	if err != nil || rightDecision != Retryable || right.Attempt() != 2 {
		t.Fatalf("second predecessor branch=%d/%d/%v", right.Attempt(), rightDecision, err)
	}
}

func TestExactPortableAttemptCeilingAndPrecedence(t *testing.T) {
	schedule, err := New(1, 1, []Event{{Attempt: maxAttempt, Block: 0, Page: 0}})
	if err != nil {
		t.Fatal(err)
	}
	schedule.attempt = maxAttempt - 1 // package-local boundary seed; never public.
	last, decision, err := schedule.Advance(0, 0)
	if err != nil || decision != Retryable || last.Attempt() != maxAttempt {
		t.Fatalf("last portable ordinal=%d/%d/%v", last.Attempt(), decision, err)
	}
	for _, request := range []struct {
		block, page int
		want        error
	}{{-1, 0, ErrBlock}, {0, -1, ErrPage}, {0, 0, ErrAttemptLimit}} {
		successor, result, callErr := last.Advance(request.block, request.page)
		if !errors.Is(callErr, request.want) || result != PassThrough || successor.Attempt() != maxAttempt {
			t.Fatalf("ceiling request %+v => %d/%d/%v", request, successor.Attempt(), result, callErr)
		}
	}
	if schedule.Attempt() != maxAttempt-1 {
		t.Fatal("successor advancement mutated its predecessor")
	}
}

func TestSeededScheduleHistoriesMatchEventMap(t *testing.T) {
	const seed = 0x52454144
	rng := rand.New(rand.NewSource(seed))
	for history := 0; history < 4_000; history++ {
		blocks, pages := 1+rng.Intn(4), 1+rng.Intn(6)
		events := make([]Event, 0, 5)
		attempt := uint64(0)
		for index := 0; index < rng.Intn(6); index++ {
			attempt += uint64(1 + rng.Intn(3))
			events = append(events, Event{Attempt: attempt, Block: rng.Intn(blocks), Page: rng.Intn(pages)})
		}
		schedule, err := New(blocks, pages, events)
		if err != nil {
			t.Fatalf("seed=%d history=%d generated schedule: %v", seed, history, err)
		}
		model := newModelSchedule(blocks, pages, events)
		for step := 0; step < 32; step++ {
			block, page := rng.Intn(blocks+2)-1, rng.Intn(pages+2)-1
			next, decision, gotErr := schedule.Advance(block, page)
			want, wantDecision, wantErr := oracleAdvance(model, block, page)
			if !sameFaultError(gotErr, wantErr) || decision != wantDecision || next.Attempt() != want.attempt {
				t.Fatalf("seed=%d history=%d step=%d request=%d/%d got=%d/%d/%v want=%d/%d/%v", seed, history, step, block, page, next.Attempt(), decision, gotErr, want.attempt, wantDecision, wantErr)
			}
			schedule, model = next, want
		}
	}
}

func FuzzReadFaultHistories(f *testing.F) {
	f.Add([]byte{2, 3, 3, 1, 1, 0, 0, 2, 1, 2, 0, 1, 0})
	f.Add([]byte{1, 1, 0, 0})
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 512 || len(raw) < 3 {
			return
		}
		blocks := 1 + int(raw[0]%4)
		pages := 1 + int(raw[1]%8)
		count := int(raw[2] % 9)
		if len(raw) < 3+count*3 {
			return
		}
		events := make([]Event, count)
		attempt := uint64(0)
		for index := range events {
			part := raw[3+index*3 : 6+index*3]
			attempt += uint64(1 + part[0]%4)
			events[index] = Event{Attempt: attempt, Block: int(part[1] % byte(blocks)), Page: int(part[2] % byte(pages))}
		}
		schedule, err := New(blocks, pages, events)
		if err != nil {
			t.Fatalf("generated valid fuzz schedule rejected: %v", err)
		}
		model := newModelSchedule(blocks, pages, events)
		for offset := 3 + count*3; offset+1 < len(raw); offset += 2 {
			block := int(raw[offset])%(blocks+2) - 1
			page := int(raw[offset+1])%(pages+2) - 1
			next, decision, gotErr := schedule.Advance(block, page)
			want, wantDecision, wantErr := oracleAdvance(model, block, page)
			if !sameFaultError(gotErr, wantErr) || decision != wantDecision || next.Attempt() != want.attempt {
				t.Fatalf("fuzz schedule mismatch at %d/%d: %d/%d/%v want %d/%d/%v", block, page, next.Attempt(), decision, gotErr, want.attempt, wantDecision, wantErr)
			}
			schedule, model = next, want
		}
	})
}

type address struct{ block, page int }

func smallAddresses(blocks, pages int) []address {
	result := make([]address, 0, (blocks+2)*(pages+2))
	for block := -1; block <= blocks; block++ {
		for page := -1; page <= pages; page++ {
			result = append(result, address{block: block, page: page})
		}
	}
	return result
}

func smallEventSchedules(blocks, pages int) [][]Event {
	addresses := make([]address, 0, blocks*pages)
	for block := 0; block < blocks; block++ {
		for page := 0; page < pages; page++ {
			addresses = append(addresses, address{block: block, page: page})
		}
	}
	result := [][]Event{nil}
	for attempt := uint64(1); attempt <= 3; attempt++ {
		for _, addr := range addresses {
			result = append(result, []Event{{Attempt: attempt, Block: addr.block, Page: addr.page}})
		}
		for later := attempt + 1; later <= 3; later++ {
			for _, first := range addresses {
				for _, second := range addresses {
					result = append(result, []Event{
						{Attempt: attempt, Block: first.block, Page: first.page},
						{Attempt: later, Block: second.block, Page: second.page},
					})
				}
			}
		}
	}
	return result
}

func newModelSchedule(blocks, pages int, events []Event) modelSchedule {
	byAttempt := make(map[uint64]Event, len(events))
	for _, event := range events {
		byAttempt[event.Attempt] = event
	}
	return modelSchedule{blocks: blocks, pagesPerBlock: pages, events: byAttempt, configured: true}
}

func oracleAdvance(before modelSchedule, block, page int) (modelSchedule, Decision, error) {
	if !before.configured {
		return before, PassThrough, ErrUnconfigured
	}
	if block < 0 || block >= before.blocks {
		return before, PassThrough, ErrBlock
	}
	if page < 0 || page >= before.pagesPerBlock {
		return before, PassThrough, ErrPage
	}
	if before.attempt == maxAttempt {
		return before, PassThrough, ErrAttemptLimit
	}
	next := before
	next.attempt++
	event, scheduled := before.events[next.attempt]
	if scheduled && event.Block == block && event.Page == page {
		return next, Retryable, nil
	}
	return next, PassThrough, nil
}

func sameFaultError(actual, expected error) bool {
	if actual == nil || expected == nil {
		return actual == nil && expected == nil
	}
	return errors.Is(actual, expected) && errors.Is(expected, actual)
}

func schedulesEqual(left, right Schedule) bool {
	return left.blocks == right.blocks && left.pagesPerBlock == right.pagesPerBlock &&
		left.attempt == right.attempt && left.nextEvent == right.nextEvent && left.configured == right.configured &&
		reflect.DeepEqual(left.events, right.events)
}
