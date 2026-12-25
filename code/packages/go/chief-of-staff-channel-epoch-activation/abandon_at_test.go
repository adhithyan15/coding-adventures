package epochactivation

// Sequence-scoped abandon. Recovery must give back only the reservation the
// caller made. These tests pin the three states a caller can find, and the
// race between finding one and writing it.

import (
	"testing"

	channelstore "github.com/adhithyan15/coding-adventures/code/packages/go/chief-of-staff-channel-store"
)

// reserveOne makes one publish reservation and returns its sequence.
func reserveOne(t *testing.T, h *harness, store *Store) uint64 {
	t.Helper()
	reservation, err := store.ReservePublishUsingActiveEpoch(h.definition, ActiveEpochAppendRequest{
		MessageID: testMessageID, TimestampNS: 1, OriginatorID: []byte("originator"),
		ContentType: "application/octet-stream",
	}, []byte("payload"))
	if err != nil {
		t.Fatal(err)
	}
	return reservation.Header.Sequence()
}

func abandonAt(t *testing.T, store *Store, sequence uint64) bool {
	t.Helper()
	abandoned, err := store.AbandonPendingAt(sequence)
	if err != nil {
		t.Fatal(err)
	}
	return abandoned
}

// requirePosition checks the pending sequence (nil for none) and NextSequence.
func requirePosition(t *testing.T, store *Store, pending *uint64, next uint64) {
	t.Helper()
	state, err := store.State()
	if err != nil {
		t.Fatal(err)
	}
	header := state.PendingHeader()
	switch {
	case pending == nil && header != nil:
		t.Fatalf("expected nothing pending, found sequence %d", header.Sequence())
	case pending != nil && (header == nil || header.Sequence() != *pending):
		t.Fatalf("expected sequence %d pending, found %v", *pending, header)
	}
	if state.NextSequence() != next {
		t.Fatalf("next sequence %d, want %d", state.NextSequence(), next)
	}
}

func TestAbandonPendingAtClearsThatSequence(t *testing.T) {
	h := newHarness(t, false)
	h.create()
	sequence := reserveOne(t, h, h.store)

	if !abandonAt(t, h.store, sequence) {
		t.Fatal("expected the pending reservation to be abandoned")
	}
	requirePosition(t, h.store, nil, 1)
}

func TestAbandonPendingAtStaleSequenceLeavesNewerReservation(t *testing.T) {
	h := newHarness(t, false)
	h.create()
	stale := reserveOne(t, h, h.store)
	if !abandonAt(t, h.store, stale) {
		t.Fatal("expected the first reservation to be abandoned")
	}
	newer := reserveOne(t, h, h.store)

	if abandonAt(t, h.store, stale) {
		t.Fatal("a stale sequence must abandon nothing")
	}
	requirePosition(t, h.store, &newer, 2)
}

func TestAbandonPendingAtWithNothingPending(t *testing.T) {
	h := newHarness(t, false)
	h.create()

	if abandonAt(t, h.store, 0) {
		t.Fatal("nothing was pending")
	}
	requirePosition(t, h.store, nil, 0)
}

// rivalBackend is an injected backend where, once armed, another writer gets in
// between the caller's read and its CAS: just before the next Put reaches
// storage, rival runs. The caller's CAS then carries a stale revision and loses
// for real.
type rivalBackend struct {
	*channelstore.MemoryChannelStorage
	rival func()
}

func (b *rivalBackend) Put(value channelstore.StoragePut) (channelstore.StorageRecord, error) {
	if rival := b.rival; rival != nil {
		b.rival = nil
		rival()
	}
	return b.MemoryChannelStorage.Put(value)
}

func TestAbandonPendingAtRechecksSequenceAfterLosingTheRace(t *testing.T) {
	h := newHarness(t, false)
	h.create()
	sequence := reserveOne(t, h, h.store)
	backend := &rivalBackend{MemoryChannelStorage: h.backend}
	store, err := NewStoreForTesting(backend, h.custody, testChannelID)
	if err != nil {
		t.Fatal(err)
	}
	backend.rival = func() {
		if abandoned, err := h.store.AbandonPending(); err != nil || abandoned == nil {
			t.Fatalf("rival abandon: %v %v", abandoned, err)
		}
		reserveOne(t, h, h.store)
	}

	if abandonAt(t, store, sequence) {
		t.Fatal("the rival's reservation must not be abandoned")
	}
	if backend.rival != nil {
		t.Fatal("the rival never ran")
	}
	newer := sequence + 1
	requirePosition(t, h.store, &newer, 2)
}

func TestAbandonPendingAtGivesUpAfterBoundedConflicts(t *testing.T) {
	h, faulty := newFaultyHarness(t)
	sequence := reserveOne(t, h, h.store)
	faulty.conflictPut = MaxEpochCASAttempts

	abandoned, err := h.store.AbandonPendingAt(sequence)
	requireCode(t, err, ErrConcurrentUpdate)
	if abandoned {
		t.Fatal("a failed abandon must not report success")
	}
	requirePosition(t, h.store, &sequence, 1)
}
