package storageleveldbfilenumberreservation

import (
	"bufio"
	"errors"
	"math"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
)

func TestRecoveryFloorAndNamedFileNumbers(t *testing.T) {
	for _, test := range []struct {
		name         string
		manifestNext uint64
		named        []uint64
		want         uint64
	}{
		{name: "initial persisted zero", manifestNext: 0, want: 1},
		{name: "initial log is excluded", manifestNext: 2, named: []uint64{3}, want: 4},
		{name: "later rotation", manifestNext: 6, named: []uint64{5, 6}, want: 7},
		{name: "higher orphan is excluded", manifestNext: 6, named: []uint64{999}, want: 1000},
		{name: "lower names do not lower floor", manifestNext: 8, named: []uint64{1, 2, 7}, want: 9},
	} {
		t.Run(test.name, func(t *testing.T) {
			cursor, err := Recover(test.manifestNext, test.named)
			if err != nil {
				t.Fatal(err)
			}
			if got := cursor.Next(); got != test.want {
				t.Fatalf("Next() = %d, want %d", got, test.want)
			}
		})
	}
}

func TestLiveCursorIsAlreadyAdvanced(t *testing.T) {
	cursor, err := NewLive(6, []uint64{2, 4, 5})
	if err != nil {
		t.Fatal(err)
	}
	if got := cursor.Next(); got != 6 {
		t.Fatalf("Next() = %d, want 6", got)
	}
	number, successor, err := cursor.Reserve()
	if err != nil {
		t.Fatal(err)
	}
	if number != 6 || successor.Next() != 7 || cursor.Next() != 6 {
		t.Fatalf("Reserve() = (%d, %d), original cursor = %d", number, successor.Next(), cursor.Next())
	}
}

func TestCursorBoundaries(t *testing.T) {
	t.Run("zero live is invalid", func(t *testing.T) {
		_, err := NewLive(0, nil)
		if !errors.Is(err, ErrInvalidCursor) {
			t.Fatalf("NewLive(0) error = %v", err)
		}
	})
	t.Run("zero value reserve is stable", func(t *testing.T) {
		var cursor Cursor
		number, successor, err := cursor.Reserve()
		if !errors.Is(err, ErrInvalidCursor) || number != 0 || successor != cursor {
			t.Fatalf("Reserve() = (%d, %#v, %v)", number, successor, err)
		}
	})
	t.Run("maximum live cursor is exhausted", func(t *testing.T) {
		cursor, err := NewLive(math.MaxUint64, nil)
		if err != nil {
			t.Fatal(err)
		}
		number, successor, err := cursor.Reserve()
		if !errors.Is(err, ErrExhausted) || number != 0 || successor != cursor {
			t.Fatalf("Reserve() = (%d, %#v, %v)", number, successor, err)
		}
	})
	t.Run("maximum named number cannot advance", func(t *testing.T) {
		_, err := NewLive(1, []uint64{math.MaxUint64})
		if !errors.Is(err, ErrExhausted) {
			t.Fatalf("NewLive() error = %v", err)
		}
	})
	t.Run("recovery addition cannot wrap", func(t *testing.T) {
		_, err := Recover(math.MaxUint64, nil)
		if !errors.Is(err, ErrExhausted) {
			t.Fatalf("Recover() error = %v", err)
		}
	})
	t.Run("last allocatable number has representable successor", func(t *testing.T) {
		cursor, err := NewLive(math.MaxUint64-1, nil)
		if err != nil {
			t.Fatal(err)
		}
		number, successor, err := cursor.Reserve()
		if err != nil {
			t.Fatal(err)
		}
		if number != math.MaxUint64-1 || successor.Next() != math.MaxUint64 {
			t.Fatalf("Reserve() = (%d, %d), want (%d, %d)", number, successor.Next(), uint64(math.MaxUint64-1), uint64(math.MaxUint64))
		}
		if _, _, err := successor.Reserve(); !errors.Is(err, ErrExhausted) {
			t.Fatalf("successor Reserve() error = %v", err)
		}
	})
}

// TestOriginalCursorCorpus replays the original LevelDB VersionSet probe's
// observed MarkFileNumberUsed, AllocateFileNumber, and latest-only reuse order.
func TestOriginalCursorCorpus(t *testing.T) {
	path := filepath.Join("testdata", "original-cursor.tsv")
	file, err := os.Open(path)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()

	scanner := bufio.NewScanner(file)
	rows := 0
	for scanner.Scan() {
		fields := strings.Fields(scanner.Text())
		if len(fields) != 7 {
			t.Fatalf("row %d has %d fields", rows+1, len(fields))
		}
		values := make([]uint64, len(fields))
		for i, field := range fields {
			values[i], err = strconv.ParseUint(field, 10, 64)
			if err != nil {
				t.Fatalf("row %d field %d: %v", rows+1, i+1, err)
			}
		}
		prior, used := values[0], values[1]
		cursor, err := NewLive(2, []uint64{prior})
		if err != nil {
			t.Fatalf("row %d initial cursor: %v", rows+1, err)
		}
		old, cursor, err := cursor.Reserve()
		if err != nil {
			t.Fatal(err)
		}
		newer, cursor, err := cursor.Reserve()
		if err != nil {
			t.Fatal(err)
		}
		// Reusing the older of two outstanding allocations does not lower
		// the live cursor; the later allocation remains reserved.
		afterOlder, cursor, err := cursor.Reserve()
		if err != nil {
			t.Fatal(err)
		}
		// Reusing the latest allocation permits its number to be reissued.
		cursor = Cursor{next: afterOlder}
		afterLatest, cursor, err := cursor.Reserve()
		if err != nil {
			t.Fatal(err)
		}
		cursor, err = NewLive(cursor.Next(), []uint64{used})
		if err != nil {
			t.Fatalf("row %d mark used %d: %v", rows+1, used, err)
		}
		afterUsed, _, err := cursor.Reserve()
		if err != nil {
			t.Fatal(err)
		}
		got := []uint64{old, newer, afterOlder, afterLatest, afterUsed}
		for i, want := range values[2:] {
			if got[i] != want {
				t.Fatalf("row %d result %d = %d, want %d", rows+1, i+1, got[i], want)
			}
		}
		rows++
	}
	if err := scanner.Err(); err != nil {
		t.Fatal(err)
	}
	if rows != 90 {
		t.Fatalf("read %d observations, want 90", rows)
	}
}

func FuzzReserveIsMonotonic(f *testing.F) {
	f.Add(uint64(1), uint64(0))
	f.Add(uint64(2), uint64(3))
	f.Add(uint64(math.MaxUint64-2), uint64(0))
	f.Add(uint64(0), uint64(math.MaxUint64))
	f.Fuzz(func(t *testing.T, start, named uint64) {
		if start == 0 || named == math.MaxUint64 {
			return
		}
		cursor, err := NewLive(start, []uint64{named})
		if err != nil {
			if errors.Is(err, ErrExhausted) {
				return
			}
			t.Fatal(err)
		}
		initial := cursor.Next()
		if initial == 0 || initial <= named {
			t.Fatalf("cursor %d does not exclude named number %d", initial, named)
		}
		number, successor, err := cursor.Reserve()
		if initial == math.MaxUint64 {
			if !errors.Is(err, ErrExhausted) || number != 0 || successor != cursor {
				t.Fatalf("exhausted Reserve() = (%d, %d, %v)", number, successor.Next(), err)
			}
			return
		}
		if err != nil || number != initial || successor.Next() != initial+1 {
			t.Fatalf("Reserve() = (%d, %d, %v) from %d", number, successor.Next(), err, initial)
		}
		if cursor.Next() != initial {
			t.Fatalf("Reserve mutated input cursor: %d became %d", initial, cursor.Next())
		}
	})
}

func TestTicketReleaseRequiresLatestConfirmedNoEffect(t *testing.T) {
	base, err := NewLive(11, nil)
	if err != nil {
		t.Fatal(err)
	}
	number, after, ticket, err := base.ReserveTicket()
	if err != nil {
		t.Fatal(err)
	}
	if number != 11 || ticket.Number() != number || after.Next() != 12 {
		t.Fatalf("ReserveTicket() = (%d, %d, %d)", number, after.Next(), ticket.Number())
	}
	rolledBack, err := after.Release(ticket, EffectsConfirmedAbsent)
	if err != nil {
		t.Fatal(err)
	}
	if rolledBack.Next() != 11 || after.Next() != 12 || after.latest != ticket.identity {
		t.Fatalf("release changed receiver or failed to restore candidate: rolled=%d receiver=%d", rolledBack.Next(), after.Next())
	}
}

func TestTicketRejectsUncertainAndCompletedOutcomesTerminally(t *testing.T) {
	for _, test := range []struct {
		name    string
		effects Effects
	}{
		{name: "uncertain", effects: EffectsUncertain},
		{name: "completed", effects: EffectsOccurred},
	} {
		t.Run(test.name, func(t *testing.T) {
			cursor, _ := NewLive(20, nil)
			_, after, ticket, err := cursor.ReserveTicket()
			if err != nil {
				t.Fatal(err)
			}
			unchanged, err := after.Release(ticket, test.effects)
			if !errors.Is(err, ErrReleaseNotConfirmed) || unchanged != after {
				t.Fatalf("terminal Release() = (%#v, %v)", unchanged, err)
			}
			unchanged, err = after.Release(ticket, EffectsConfirmedAbsent)
			if !errors.Is(err, ErrTicketConsumed) || unchanged != after {
				t.Fatalf("second Release() = (%#v, %v), want consumed unchanged", unchanged, err)
			}
		})
	}
}

func TestTicketRejectsABAAndSiblingBranches(t *testing.T) {
	base, _ := NewLive(30, nil)
	_, branchA, ticketA, err := base.ReserveTicket()
	if err != nil {
		t.Fatal(err)
	}
	_, branchB, ticketB, err := base.ReserveTicket()
	if err != nil {
		t.Fatal(err)
	}
	if ticketA.identity == ticketB.identity {
		t.Fatal("sibling reservations share identity")
	}
	unchanged, err := branchB.Release(ticketA, EffectsConfirmedAbsent)
	if !errors.Is(err, ErrNotLatestTicket) || unchanged != branchB {
		t.Fatalf("sibling Release() = (%#v, %v)", unchanged, err)
	}

	released, err := branchA.Release(ticketA, EffectsConfirmedAbsent)
	if err != nil {
		t.Fatal(err)
	}
	_, second, ticketSecond, err := released.ReserveTicket()
	if err != nil {
		t.Fatal(err)
	}
	if ticketSecond.Number() != ticketA.Number() || ticketSecond.identity == ticketA.identity {
		t.Fatal("same-number reallocation did not receive a fresh identity")
	}
	unchanged, err = second.Release(ticketA, EffectsConfirmedAbsent)
	if !errors.Is(err, ErrNotLatestTicket) || unchanged != second {
		t.Fatalf("ABA Release() = (%#v, %v)", unchanged, err)
	}
	if _, err := second.Release(ticketSecond, EffectsConfirmedAbsent); err != nil {
		t.Fatalf("current ticket was affected by stale release: %v", err)
	}
}

func TestTicketCopiesShareOneDisposition(t *testing.T) {
	base, _ := NewLive(40, nil)
	_, after, ticket, err := base.ReserveTicket()
	if err != nil {
		t.Fatal(err)
	}
	copiedCursor := after
	copiedTicket := ticket
	released, err := after.Release(ticket, EffectsConfirmedAbsent)
	if err != nil || released.Next() != 40 {
		t.Fatalf("first release = (%d, %v)", released.Next(), err)
	}
	unchanged, err := copiedCursor.Release(copiedTicket, EffectsConfirmedAbsent)
	if !errors.Is(err, ErrTicketConsumed) || unchanged != copiedCursor {
		t.Fatalf("copied release = (%#v, %v)", unchanged, err)
	}
}

func TestInvalidEffectsLeaveTicketAvailable(t *testing.T) {
	base, _ := NewLive(50, nil)
	_, after, ticket, err := base.ReserveTicket()
	if err != nil {
		t.Fatal(err)
	}
	unchanged, err := after.Release(ticket, Effects(255))
	if !errors.Is(err, ErrInvalidEffects) || unchanged != after {
		t.Fatalf("invalid outcome Release() = (%#v, %v)", unchanged, err)
	}
	if _, err := after.Release(ticket, EffectsConfirmedAbsent); err != nil {
		t.Fatalf("invalid outcome consumed ticket: %v", err)
	}
}

func TestTicketedLatestOnlyReuseMatchesVersionSet(t *testing.T) {
	base, _ := NewLive(2, nil)
	olderNumber, afterOlder, older, err := base.ReserveTicket()
	if err != nil {
		t.Fatal(err)
	}
	latestNumber, afterLatest, latest, err := afterOlder.ReserveTicket()
	if err != nil {
		t.Fatal(err)
	}
	unchanged, err := afterLatest.Release(older, EffectsConfirmedAbsent)
	if !errors.Is(err, ErrNotLatestTicket) || unchanged != afterLatest {
		t.Fatalf("older reuse = (%#v, %v)", unchanged, err)
	}
	released, err := afterLatest.Release(latest, EffectsConfirmedAbsent)
	if err != nil {
		t.Fatal(err)
	}
	reused, afterReuse, replacement, err := released.ReserveTicket()
	if err != nil {
		t.Fatal(err)
	}
	if olderNumber != 2 || latestNumber != 3 || reused != latestNumber || replacement.Number() != latestNumber || afterReuse.Next() != latestNumber+1 {
		t.Fatalf("allocations older=%d latest=%d reused=%d successor=%d", olderNumber, latestNumber, reused, afterReuse.Next())
	}
}

func TestTicketCopiedAliasesRaceToOneDisposition(t *testing.T) {
	base, _ := NewLive(60, nil)
	_, after, ticket, err := base.ReserveTicket()
	if err != nil {
		t.Fatal(err)
	}
	const contenders = 16
	start := make(chan struct{})
	results := make(chan error, contenders)
	for i := 0; i < contenders; i++ {
		go func(cursor Cursor, copyOfTicket Ticket) {
			<-start
			_, releaseErr := cursor.Release(copyOfTicket, EffectsConfirmedAbsent)
			results <- releaseErr
		}(after, ticket)
	}
	close(start)
	var successes, consumed int
	for i := 0; i < contenders; i++ {
		switch err := <-results; {
		case err == nil:
			successes++
		case errors.Is(err, ErrTicketConsumed):
			consumed++
		default:
			t.Fatalf("Release() error = %v", err)
		}
	}
	if successes != 1 || consumed != contenders-1 {
		t.Fatalf("release outcomes success=%d consumed=%d", successes, consumed)
	}
}

func FuzzTicketEffectHistories(f *testing.F) {
	f.Add(uint64(3), uint8(EffectsConfirmedAbsent))
	f.Add(uint64(12), uint8(EffectsUncertain))
	f.Add(uint64(99), uint8(EffectsOccurred))
	f.Add(uint64(math.MaxUint64-1), uint8(255))
	f.Fuzz(func(t *testing.T, start uint64, rawEffects uint8) {
		if start == 0 || start == math.MaxUint64 {
			return
		}
		base, err := NewLive(start, nil)
		if err != nil {
			t.Fatal(err)
		}
		number, after, ticket, err := base.ReserveTicket()
		if err != nil {
			if errors.Is(err, ErrExhausted) {
				return
			}
			t.Fatal(err)
		}
		if number != start || ticket.Number() != start || after.Next() != start+1 {
			t.Fatalf("ReserveTicket() = (%d, %d, %d), start %d", number, after.Next(), ticket.Number(), start)
		}

		effects := Effects(rawEffects % 4)
		unchanged, err := after.Release(ticket, effects)
		if effects > EffectsOccurred {
			if !errors.Is(err, ErrInvalidEffects) || unchanged != after {
				t.Fatalf("invalid outcome Release() = (%d, %v)", unchanged.Next(), err)
			}
			return
		}
		if effects == EffectsConfirmedAbsent {
			if err != nil || unchanged.Next() != start {
				t.Fatalf("confirmed release = (%d, %v)", unchanged.Next(), err)
			}
			return
		}
		if !errors.Is(err, ErrReleaseNotConfirmed) || unchanged != after {
			t.Fatalf("nonrelease outcome = (%d, %v)", unchanged.Next(), err)
		}
		unchanged, err = after.Release(ticket, EffectsConfirmedAbsent)
		if !errors.Is(err, ErrTicketConsumed) || unchanged != after {
			t.Fatalf("terminal ticket retry = (%d, %v)", unchanged.Next(), err)
		}
	})
}
