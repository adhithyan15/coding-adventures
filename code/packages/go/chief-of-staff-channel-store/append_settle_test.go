package channelstore

import (
	"errors"
	"strings"
	"testing"

	channelcrypto "github.com/adhithyan15/coding-adventures/code/packages/go/chief-of-staff-channel-crypto"
)

// -----------------------------------------------------------------------------
// A failed commit inside Append (D18P, "One-call append"; issue 22547).
//
// Append owns its reservation: the caller never sees the header. The backend
// below is the real in-memory one, injected through ChannelStorageBackend,
// except that chosen calls fail. Each fault names a call by its operation and
// key, lets `skip` matching calls through, and then fires once. Nothing is
// patched: the store receives the faulty backend as any other collaborator.
// -----------------------------------------------------------------------------

type storageCall int

const (
	callGet storageCall = iota
	callPut
)

type faultEffect int

const (
	// Fail without touching storage.
	effectRefuse faultEffect = iota
	// Perform the write, then report failure: a lost acknowledgement.
	effectLandThenRefuse
	// Another writer takes over the channel first: ours is abandoned and
	// theirs is reserved. Then this call fails.
	effectSupersede
	// Another writer takes over the channel first, and then this write goes
	// through to storage, where its stale revision loses the compare-and-swap.
	effectRaced
)

const (
	stateKeyPart   = "/state/next-sequence"
	messageKeyPart = "/messages/"
)

type storageFault struct {
	call   storageCall
	key    string
	skip   int
	effect faultEffect
}

var errInjected = errors.New("injected fault")

type faultyStorage struct {
	ChannelStorageBackend
	faults []storageFault
	// supersede is the rival writer's action for effectSupersede and
	// effectRaced.
	supersede func()
}

func (f *faultyStorage) arm(faults ...storageFault) { f.faults = append(f.faults, faults...) }

// due returns the effect owed to this call, if any, and uses it up.
func (f *faultyStorage) due(call storageCall, key string) (faultEffect, bool) {
	for index := range f.faults {
		fault := &f.faults[index]
		if fault.call != call || !strings.Contains(key, fault.key) {
			continue
		}
		if fault.skip > 0 {
			fault.skip--
			return 0, false
		}
		effect := fault.effect
		f.faults = append(f.faults[:index], f.faults[index+1:]...)
		return effect, true
	}
	return 0, false
}

func (f *faultyStorage) Get(namespace, key string) (*StorageRecord, error) {
	if _, ok := f.due(callGet, key); ok {
		return nil, errInjected
	}
	return f.ChannelStorageBackend.Get(namespace, key)
}

func (f *faultyStorage) Put(value StoragePut) (StorageRecord, error) {
	effect, ok := f.due(callPut, value.Key)
	if !ok {
		return f.ChannelStorageBackend.Put(value)
	}
	switch effect {
	case effectLandThenRefuse:
		if _, err := f.ChannelStorageBackend.Put(value); err != nil {
			return StorageRecord{}, err
		}
	case effectSupersede:
		f.supersede()
	case effectRaced:
		f.supersede()
		return f.ChannelStorageBackend.Put(value)
	}
	return StorageRecord{}, errInjected
}

type settleHarness struct {
	t       *testing.T
	c       testContext
	backend *faultyStorage
	store   *ChannelStore
}

func newSettleHarness(t *testing.T) settleHarness {
	t.Helper()
	c := loadTestContext(t)
	backend := &faultyStorage{ChannelStorageBackend: NewMemoryChannelStorage()}
	store, err := NewChannelStore(backend, c.channelID)
	if err != nil {
		t.Fatal(err)
	}
	if _, err = store.Initialize(); err != nil {
		t.Fatal(err)
	}
	return settleHarness{t: t, c: c, backend: backend, store: store}
}

func (h settleHarness) append(value byte) (channelcrypto.D18Message, error) {
	return h.store.Append(request(h.c, value, uint64(value)), []byte{value}, h.c.masterKey, h.c.signingSecret)
}

// The channel is free: the next append takes sequence and commits.
func (h settleHarness) requireNextAppend(sequence uint64) {
	h.t.Helper()
	message, err := h.append(2)
	if err != nil {
		h.t.Fatalf("next append refused: %v", err)
	}
	if message.Sequence() != sequence {
		h.t.Fatalf("next append took sequence %d, want %d", message.Sequence(), sequence)
	}
	h.requireNothingPending()
}

func (h settleHarness) pending() *MessageHeader {
	h.t.Helper()
	state, err := h.store.State()
	if err != nil {
		h.t.Fatal(err)
	}
	return state.PendingHeader
}

func (h settleHarness) requireNothingPending() {
	h.t.Helper()
	if pending := h.pending(); pending != nil {
		h.t.Fatalf("sequence %d is still pending", pending.Sequence())
	}
}

func (h settleHarness) requirePending(sequence uint64) {
	h.t.Helper()
	if pending := h.pending(); pending == nil || pending.Sequence() != sequence {
		h.t.Fatalf("pending header %v, want sequence %d", pending, sequence)
	}
}

func (h settleHarness) stored() []channelcrypto.D18Message {
	h.t.Helper()
	page, err := h.store.ReadMessages(0, 10)
	if err != nil {
		h.t.Fatal(err)
	}
	return page.Messages
}

// The only stored message is the one Append returned.
func (h settleHarness) requireStored(message channelcrypto.D18Message) {
	h.t.Helper()
	stored := h.stored()
	if len(stored) != 1 {
		h.t.Fatalf("stored %d messages, want 1", len(stored))
	}
	want, _ := channelcrypto.MessageSerialize(message)
	got, _ := channelcrypto.MessageSerialize(stored[0])
	if string(want) != string(got) {
		h.t.Fatal("returned message differs from the stored one")
	}
}

func TestAppendFailedMessageWriteGivesReservationBack(t *testing.T) {
	h := newSettleHarness(t)
	h.backend.arm(storageFault{callPut, messageKeyPart, 0, effectRefuse})
	_, err := h.append(1)
	requireCode(t, err, ErrStorage)
	if count := len(h.stored()); count != 0 {
		t.Fatalf("stored %d messages", count)
	}
	// The failed sequence stays consumed.
	h.requireNextAppend(1)
}

func TestAppendUnreadableStateDuringCommitGivesReservationBack(t *testing.T) {
	h := newSettleHarness(t)
	// State read 0 is the reservation's; read 1 is the commit's.
	h.backend.arm(storageFault{callGet, stateKeyPart, 1, effectRefuse})
	_, err := h.append(1)
	requireCode(t, err, ErrStorage)
	h.requireNextAppend(1)
}

// Row "holds exactly this message": the clear of the pending mark fails, either
// before or after taking effect.
func TestAppendStoredMessageIsFinishedNotAbandonedWhenClearingFails(t *testing.T) {
	for name, effect := range map[string]faultEffect{"refused": effectRefuse, "landed": effectLandThenRefuse} {
		t.Run(name, func(t *testing.T) {
			h := newSettleHarness(t)
			// State put 0 reserves; put 1 clears the pending header.
			h.backend.arm(storageFault{callPut, stateKeyPart, 1, effect})
			message, err := h.append(1)
			if err != nil {
				t.Fatal(err)
			}
			h.requireStored(message)
			h.requireNothingPending()
			if _, err = h.store.Acknowledge(h.c.binaryReceiverID, 0); err != nil {
				t.Fatal(err)
			}
			h.requireNextAppend(1)
		})
	}
}

func TestAppendMessageWriteThatLandsButReportsFailureIsFinished(t *testing.T) {
	h := newSettleHarness(t)
	h.backend.arm(storageFault{callPut, messageKeyPart, 0, effectLandThenRefuse})
	message, err := h.append(1)
	if err != nil {
		t.Fatal(err)
	}
	h.requireStored(message)
	h.requireNextAppend(1)
}

// The retry finds another writer's reservation: ours is already cleared, so the
// stored message is still a success and theirs is left alone.
func TestAppendStoredMessageSucceedsWhenAnotherHeaderIsPending(t *testing.T) {
	h := newSettleHarness(t)
	h.backend.supersede = h.rivalTakesOver
	h.backend.arm(storageFault{callPut, stateKeyPart, 1, effectSupersede})
	message, err := h.append(1)
	if err != nil {
		t.Fatal(err)
	}
	h.requireStored(message)
	h.requirePending(1)
}

func TestAppendStoredMessageThatCannotBeFinishedStaysReadableAndPending(t *testing.T) {
	h := newSettleHarness(t)
	h.backend.arm(
		storageFault{callPut, stateKeyPart, 1, effectRefuse},
		storageFault{callPut, stateKeyPart, 0, effectRefuse},
	)
	_, err := h.append(1)
	requireNotReleased(t, err, 0, ErrStorage, ErrStorage)
	h.requirePending(0)
	if count := len(h.stored()); count != 1 {
		t.Fatalf("stored %d messages", count)
	}
	// Recovery: clearing the marker loses nothing.
	h.requireAbandonAt(0, true)
	if count := len(h.stored()); count != 1 {
		t.Fatalf("stored %d messages", count)
	}
	h.requireNextAppend(1)
}

// The rival abandons our reservation and takes one of its own.
func (h settleHarness) rivalTakesOver() {
	h.t.Helper()
	rival, err := NewChannelStore(h.backend.ChannelStorageBackend, h.c.channelID)
	if err != nil {
		h.t.Fatal(err)
	}
	if _, err = rival.AbandonPending(); err != nil {
		h.t.Fatal(err)
	}
	if _, err = rival.ReserveAppend(request(h.c, 99, 99), []byte("rival")); err != nil {
		h.t.Fatal(err)
	}
}

func TestAppendLeavesAnotherWritersReservationAlone(t *testing.T) {
	h := newSettleHarness(t)
	h.backend.supersede = h.rivalTakesOver
	h.backend.arm(storageFault{callPut, messageKeyPart, 0, effectSupersede})
	_, err := h.append(1)
	requireCode(t, err, ErrStorage)
	rival := h.pending()
	if rival == nil || string(rival.MessageID()) != string(uuid7(99)) {
		t.Fatal("rival reservation was disturbed")
	}
	// And an append that never got a reservation touches nothing.
	_, err = h.append(3)
	requireCode(t, err, ErrPendingAppend)
	if pending := h.pending(); pending == nil || !pending.Equal(*rival) {
		t.Fatal("rival reservation was disturbed")
	}
}

// requireNotReleased checks the whole report: the sequence, both failures, and
// that the portable code is the commit's.
func requireNotReleased(t *testing.T, err error, sequence uint64, cause, release ErrorCode) {
	t.Helper()
	var report *ReservationNotReleasedError
	if !errors.As(err, &report) {
		t.Fatalf("got %v, want a reservation-not-released report", err)
	}
	if report.Sequence != sequence || !ErrorIs(report.Cause, cause) || !ErrorIs(report.Release, release) || !ErrorIs(err, cause) {
		t.Fatalf("wrong report: %v", err)
	}
}

func TestAppendRefusedAbandonReportsBothFailuresAndCanBeRecovered(t *testing.T) {
	h := newSettleHarness(t)
	h.backend.arm(
		storageFault{callPut, messageKeyPart, 0, effectRefuse},
		storageFault{callPut, stateKeyPart, 1, effectRefuse},
	)
	_, err := h.append(1)
	requireNotReleased(t, err, 0, ErrStorage, ErrStorage)
	if want := "storage_error; the reservation at sequence 0 was not released: storage_error"; err.Error() != want {
		t.Fatalf("got %q", err)
	}
	h.requirePending(0)
	h.requireAbandonAt(0, true)
	h.requireNextAppend(1)
}

// Row "cannot be read". The message did land, but Append cannot know that.
func TestAppendDoesNotAbandonAnUnreadableMessageSlot(t *testing.T) {
	h := newSettleHarness(t)
	h.backend.arm(
		storageFault{callPut, messageKeyPart, 0, effectLandThenRefuse},
		storageFault{callGet, messageKeyPart, 0, effectRefuse},
	)
	_, err := h.append(1)
	requireNotReleased(t, err, 0, ErrStorage, ErrStorage)
	h.requirePending(0)
	if count := len(h.stored()); count != 1 {
		t.Fatalf("stored %d messages", count)
	}
}

// Row "holds anything else".
func TestAppendDoesNotAbandonASlotHoldingOtherBytes(t *testing.T) {
	h := newSettleHarness(t)
	key, _ := MessageRecordKey(h.c.channelID, 0)
	if _, err := h.backend.Put(storagePut(key, ChannelMessageContentType, []byte("someone else's"), true, "")); err != nil {
		t.Fatal(err)
	}
	_, err := h.append(1)
	requireNotReleased(t, err, 0, ErrConflictingRecord, ErrConflictingRecord)
	h.requirePending(0)
}

// A commit can also fail before writing anything, here on an unusable signing
// key. The slot is empty, so the reservation is given back.
func TestAppendFailedEncryptionGivesReservationBack(t *testing.T) {
	h := newSettleHarness(t)
	_, err := h.store.Append(request(h.c, 1, 1), []byte{1}, []byte{1}, h.c.signingSecret)
	requireCode(t, err, ErrCrypto)
	h.requireNothingPending()
	h.requireNextAppend(1)
}

// -----------------------------------------------------------------------------
// The sequence-scoped abandon (issue 22729). A recovering caller knows the
// sequence it was told about, and must not disturb any other reservation.
// -----------------------------------------------------------------------------

// requireAbandonAt calls AbandonPendingAt and checks whether it abandoned.
func (h settleHarness) requireAbandonAt(sequence uint64, want bool) {
	h.t.Helper()
	abandoned, err := h.store.AbandonPendingAt(sequence)
	if err != nil {
		h.t.Fatal(err)
	}
	if abandoned != want {
		h.t.Fatalf("AbandonPendingAt(%d) = %v, want %v", sequence, abandoned, want)
	}
}

func (h settleHarness) reserve(value byte) MessageHeader {
	h.t.Helper()
	header, err := h.store.ReserveAppend(request(h.c, value, uint64(value)), []byte{value})
	if err != nil {
		h.t.Fatal(err)
	}
	return header
}

func (h settleHarness) requireNextSequence(want uint64) {
	h.t.Helper()
	state, err := h.store.State()
	if err != nil {
		h.t.Fatal(err)
	}
	if state.NextSequence != want {
		h.t.Fatalf("next sequence %d, want %d", state.NextSequence, want)
	}
}

func TestAbandonPendingAtClearsTheReservationAtThatSequence(t *testing.T) {
	h := newSettleHarness(t)
	h.reserve(1)
	h.requireAbandonAt(0, true)
	h.requireNothingPending()
	// The abandoned sequence stays consumed.
	h.requireNextSequence(1)
	h.requireNextAppend(1)
}

func TestAbandonPendingAtLeavesANewerReservationAlone(t *testing.T) {
	h := newSettleHarness(t)
	h.reserve(1)
	h.requireAbandonAt(0, true)
	newer := h.reserve(3)
	// A late or repeated recovery of sequence 0 must not consume sequence 1.
	h.requireAbandonAt(0, false)
	// Nor does a sequence that has not been reserved yet match it.
	h.requireAbandonAt(2, false)
	if pending := h.pending(); pending == nil || !pending.Equal(newer) {
		t.Fatal("newer reservation was disturbed")
	}
	h.requireNextSequence(2)
}

func TestAbandonPendingAtWithNothingPendingAbandonsNothing(t *testing.T) {
	h := newSettleHarness(t)
	h.requireAbandonAt(0, false)
	h.requireNextAppend(0)
}

// The rival replaces the reservation between the read and the write. The write
// loses the compare-and-swap, and the retry sees a sequence that is not ours.
func TestAbandonPendingAtLosingARaceLeavesTheRivalReservationPending(t *testing.T) {
	h := newSettleHarness(t)
	h.reserve(1)
	h.backend.supersede = h.rivalTakesOver
	h.backend.arm(storageFault{callPut, stateKeyPart, 0, effectRaced})
	h.requireAbandonAt(0, false)
	if pending := h.pending(); pending == nil || string(pending.MessageID()) != string(uuid7(99)) {
		t.Fatal("rival reservation was disturbed")
	}
	h.requireNextSequence(2)
}

func TestAbandonPendingAtReportsStorageFailure(t *testing.T) {
	h := newSettleHarness(t)
	h.reserve(1)
	h.backend.arm(storageFault{callPut, stateKeyPart, 0, effectRefuse})
	abandoned, err := h.store.AbandonPendingAt(0)
	requireCode(t, err, ErrStorage)
	if abandoned {
		t.Fatal("reported an abandon that failed")
	}
	h.requirePending(0)
}
