package storageleveldbwalrotationplan

import (
	"errors"
	"math"
	"testing"

	storageleveldbfilenumberreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
)

func TestFirstThreeObservedRotations(t *testing.T) {
	for _, test := range []struct {
		name       string
		state      State
		next       uint64
		wantWAL    uint64
		wantOld    string
		wantNew    string
		wantCutoff uint64
	}{
		{
			name:  "phase zero to one",
			state: State{ActiveWAL: 3, LastSequence: 1}, next: 4,
			wantWAL: 4, wantOld: "000003.log", wantNew: "000004.log", wantCutoff: 1,
		},
		{
			name:  "phase one to two",
			state: State{ActiveWAL: 4, LastSequence: 2}, next: 6,
			wantWAL: 6, wantOld: "000004.log", wantNew: "000006.log", wantCutoff: 2,
		},
		{
			name:  "phase two to three",
			state: State{ActiveWAL: 6, LastSequence: 3}, next: 8,
			wantWAL: 8, wantOld: "000006.log", wantNew: "000008.log", wantCutoff: 3,
		},
	} {
		t.Run(test.name, func(t *testing.T) {
			cursor, err := storageleveldbfilenumberreservation.NewLive(test.next, []uint64{test.state.ActiveWAL})
			if err != nil {
				t.Fatal(err)
			}
			plan, err := PlanRotation(test.state, cursor)
			if err != nil {
				t.Fatal(err)
			}
			if plan.Candidate.ActiveWAL != test.wantWAL || plan.OldWALName != test.wantOld || plan.NewWALName != test.wantNew {
				t.Fatalf("plan WAL=%d names=(%q,%q)", plan.Candidate.ActiveWAL, plan.OldWALName, plan.NewWALName)
			}
			if plan.Candidate.ActiveWAL != test.wantWAL || plan.Candidate.LastSequence != test.wantCutoff ||
				!plan.Candidate.HasPending || plan.Candidate.Pending != (ImmutableRun{WAL: test.state.ActiveWAL, SequenceCutoff: test.wantCutoff}) {
				t.Fatalf("candidate state = %#v", plan.Candidate)
			}
			if plan.Previous != test.state || cursor.Next() != test.next || plan.NextCursor.Next() != test.wantWAL+1 {
				t.Fatalf("input or cursor changed: previous=%#v cursor=%d next=%d", plan.Previous, cursor.Next(), plan.NextCursor.Next())
			}
		})
	}
}

func TestCandidatePendingRunMustDrainBeforeNextRotation(t *testing.T) {
	cursor, _ := storageleveldbfilenumberreservation.NewLive(4, []uint64{3})
	plan, err := PlanRotation(State{ActiveWAL: 3, LastSequence: 1}, cursor)
	if err != nil {
		t.Fatal(err)
	}
	_, err = PlanRotation(plan.Candidate, plan.NextCursor)
	if !errors.Is(err, ErrImmutablePending) {
		t.Fatalf("second rotation error = %v", err)
	}
}

func TestReleaseTicketRestoresOnlyUnpublishedCandidate(t *testing.T) {
	cursor, _ := storageleveldbfilenumberreservation.NewLive(4, []uint64{3})
	plan, err := PlanRotation(State{ActiveWAL: 3, LastSequence: 1}, cursor)
	if err != nil {
		t.Fatal(err)
	}
	released, err := plan.NextCursor.Release(plan.Ticket, storageleveldbfilenumberreservation.EffectsConfirmedAbsent)
	if err != nil {
		t.Fatal(err)
	}
	if released.Next() != 4 || cursor.Next() != 4 || plan.NextCursor.Next() != 5 {
		t.Fatalf("release=%d input=%d successor=%d", released.Next(), cursor.Next(), plan.NextCursor.Next())
	}
}

func TestFirstRefusalOrderAndLimits(t *testing.T) {
	t.Run("active WAL precedes other refusals", func(t *testing.T) {
		state := State{LastSequence: storageleveldbinternalkey.MaxSequence + 1, HasPending: true}
		_, err := PlanRotation(state, storageleveldbfilenumberreservation.Cursor{})
		if !errors.Is(err, ErrNoActiveWAL) {
			t.Fatalf("error = %v", err)
		}
	})
	t.Run("pending precedes sequence validation", func(t *testing.T) {
		state := State{ActiveWAL: 2, LastSequence: storageleveldbinternalkey.MaxSequence + 1, HasPending: true}
		_, err := PlanRotation(state, storageleveldbfilenumberreservation.Cursor{})
		if !errors.Is(err, ErrImmutablePending) {
			t.Fatalf("error = %v", err)
		}
	})
	t.Run("sequence limit is inclusive", func(t *testing.T) {
		cursor, _ := storageleveldbfilenumberreservation.NewLive(4, []uint64{3})
		plan, err := PlanRotation(State{ActiveWAL: 3, LastSequence: storageleveldbinternalkey.MaxSequence}, cursor)
		if err != nil {
			t.Fatal(err)
		}
		if plan.Candidate.Pending.SequenceCutoff != storageleveldbinternalkey.MaxSequence {
			t.Fatalf("cutoff = %d", plan.Candidate.Pending.SequenceCutoff)
		}
	})
	t.Run("sequence above limit is rejected", func(t *testing.T) {
		_, err := PlanRotation(State{ActiveWAL: 3, LastSequence: storageleveldbinternalkey.MaxSequence + 1}, storageleveldbfilenumberreservation.Cursor{})
		if !errors.Is(err, ErrSequenceOutOfRange) {
			t.Fatalf("error = %v", err)
		}
	})
	t.Run("nonadvancing candidate is rejected", func(t *testing.T) {
		cursor, _ := storageleveldbfilenumberreservation.NewLive(4, nil)
		_, err := PlanRotation(State{ActiveWAL: 4}, cursor)
		if !errors.Is(err, ErrCursorNotAdvanced) {
			t.Fatalf("error = %v", err)
		}
	})
	t.Run("exhaustion preserves lower error", func(t *testing.T) {
		cursor, _ := storageleveldbfilenumberreservation.NewLive(math.MaxUint64, nil)
		_, err := PlanRotation(State{ActiveWAL: math.MaxUint64 - 1}, cursor)
		if !errors.Is(err, storageleveldbfilenumberreservation.ErrExhausted) {
			t.Fatalf("error = %v", err)
		}
	})
	t.Run("zero active WAL rejected", func(t *testing.T) {
		_, err := PlanRotation(State{}, storageleveldbfilenumberreservation.Cursor{})
		if !errors.Is(err, ErrNoActiveWAL) {
			t.Fatalf("error = %v", err)
		}
	})
}

func FuzzPlanPreservesRotationCutoff(f *testing.F) {
	f.Add(uint64(3), uint64(1), uint64(4))
	f.Add(uint64(4), uint64(2), uint64(6))
	f.Add(uint64(6), uint64(3), uint64(8))
	f.Add(uint64(math.MaxUint64-1), uint64(0), uint64(math.MaxUint64))
	f.Fuzz(func(t *testing.T, activeWAL, lastSequence, next uint64) {
		if activeWAL == 0 || lastSequence > storageleveldbinternalkey.MaxSequence || next <= activeWAL || next == math.MaxUint64 {
			return
		}
		cursor, err := storageleveldbfilenumberreservation.NewLive(next, []uint64{activeWAL})
		if err != nil {
			if errors.Is(err, storageleveldbfilenumberreservation.ErrExhausted) {
				return
			}
			t.Fatal(err)
		}
		plan, err := PlanRotation(State{ActiveWAL: activeWAL, LastSequence: lastSequence}, cursor)
		if err != nil {
			if errors.Is(err, ErrCursorNotAdvanced) || errors.Is(err, storageleveldbfilenumberreservation.ErrExhausted) {
				return
			}
			t.Fatal(err)
		}
		if plan.Candidate.LastSequence != lastSequence || plan.Candidate.Pending.SequenceCutoff != lastSequence ||
			plan.Candidate.ActiveWAL <= activeWAL || plan.NextCursor.Next() != plan.Candidate.ActiveWAL+1 {
			t.Fatalf("bad plan: %#v", plan)
		}
	})
}
