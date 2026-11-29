package nvmecompletionring

import (
	"errors"
	"testing"
)

type absoluteRing struct {
	depth    uint64
	producer uint64
	consumer uint64
	slots    []Entry
}

func newAbsoluteRing(depth int) *absoluteRing {
	return &absoluteRing{depth: uint64(depth), slots: make([]Entry, depth)}
}

func (m *absoluteRing) phase(sequence uint64) bool { return (sequence/m.depth)%2 == 0 }

func (m *absoluteRing) post(id, status uint16) bool {
	if m.producer-m.consumer == m.depth {
		return false
	}
	index := m.producer % m.depth
	m.slots[index] = Entry{CommandID: id, Status: status, Phase: m.phase(m.producer)}
	m.producer++
	return true
}

func (m *absoluteRing) poll() (Entry, bool) {
	index := m.consumer % m.depth
	entry := m.slots[index]
	if entry.Phase != m.phase(m.consumer) {
		return Entry{}, false
	}
	m.consumer++
	return entry, true
}

func (m *absoluteRing) view() View {
	slots := append([]Entry(nil), m.slots...)
	return View{
		Slots: slots, Producer: int(m.producer % m.depth), Consumer: int(m.consumer % m.depth),
		ProducerPhase: m.phase(m.producer), ConsumerPhase: m.phase(m.consumer),
		Occupied: int(m.producer - m.consumer),
	}
}

func sameView(t *testing.T, state State, want View) {
	t.Helper()
	got, err := Snapshot(state)
	if err != nil {
		t.Fatalf("Snapshot: %v", err)
	}
	if got.Producer != want.Producer || got.Consumer != want.Consumer || got.ProducerPhase != want.ProducerPhase || got.ConsumerPhase != want.ConsumerPhase || got.Occupied != want.Occupied || len(got.Slots) != len(want.Slots) {
		t.Fatalf("view mismatch: got %#v want %#v", got, want)
	}
	for i := range got.Slots {
		if got.Slots[i] != want.Slots[i] {
			t.Fatalf("slot %d mismatch: got %#v want %#v", i, got.Slots[i], want.Slots[i])
		}
	}
}

func TestAbsoluteSequenceHistories(t *testing.T) {
	for depth := 1; depth <= 3; depth++ {
		for encoded := 0; encoded < 6561; encoded++ { // all 3^8 operation histories
			state, err := New(depth)
			if err != nil {
				t.Fatal(err)
			}
			model := newAbsoluteRing(depth)
			word := encoded
			for step := 0; step < 8; step++ {
				op := word % 3
				word /= 3
				switch op {
				case 0:
					id, status := uint16(encoded*19+step), uint16(encoded*7+step*257)
					prior := state
					next, postErr := Post(state, id, status)
					modelAccepted := model.post(id, status)
					if modelAccepted {
						if postErr != nil {
							t.Fatalf("depth %d history %d step %d: Post: %v", depth, encoded, step, postErr)
						}
						state = next
					} else {
						if !errors.Is(postErr, ErrFull) || next != prior {
							t.Fatalf("full refusal changed state: depth=%d history=%d step=%d err=%v", depth, encoded, step, postErr)
						}
					}
				case 1, 2:
					prior := state
					next, entry, ok, pollErr := Poll(state)
					modelEntry, modelOK := model.poll()
					if pollErr != nil || ok != modelOK || entry != modelEntry {
						t.Fatalf("depth %d history %d step %d: Poll=(%#v,%v,%v), model=(%#v,%v)", depth, encoded, step, entry, ok, pollErr, modelEntry, modelOK)
					}
					if modelOK {
						state = next
					} else if next != prior {
						t.Fatalf("empty poll changed state: depth=%d history=%d step=%d", depth, encoded, step)
					}
				}
				sameView(t, state, model.view())
			}
		}
	}
}

func TestDepthAndZeroStatePrecedence(t *testing.T) {
	for _, depth := range []int{-1, 0, MaxDepth + 1} {
		if state, err := New(depth); !errors.Is(err, ErrDepth) || state != (State{}) {
			t.Fatalf("New(%d) = %#v, %v", depth, state, err)
		}
	}
	for _, depth := range []int{1, MaxDepth} {
		if _, err := New(depth); err != nil {
			t.Fatalf("New(%d): %v", depth, err)
		}
	}
	var zero State
	if next, err := Post(zero, 0, 0); !errors.Is(err, ErrState) || next != zero {
		t.Fatalf("Post zero state: %#v, %v", next, err)
	}
	if next, entry, ok, err := Poll(zero); !errors.Is(err, ErrState) || next != zero || entry != (Entry{}) || ok {
		t.Fatalf("Poll zero state: %#v %#v %v %v", next, entry, ok, err)
	}
	if view, err := Snapshot(zero); !errors.Is(err, ErrState) || view.Slots != nil {
		t.Fatalf("Snapshot zero state: %#v, %v", view, err)
	}
}

func TestFullCreditsStaleSlotsAndPhaseWrap(t *testing.T) {
	state, _ := New(1)
	state, err := Post(state, 0, 0xffff)
	if err != nil {
		t.Fatal(err)
	}
	full := state
	if got, err := Post(state, 0xffff, 0); !errors.Is(err, ErrFull) || got != full {
		t.Fatalf("full post changed state: %#v %v", got, err)
	}
	state, entry, ok, err := Poll(state)
	if err != nil || !ok || entry != (Entry{CommandID: 0, Status: 0xffff, Phase: true}) {
		t.Fatalf("first poll: %#v %v %v", entry, ok, err)
	}
	prior := state
	if next, stale, ok, err := Poll(state); err != nil || ok || stale != (Entry{}) || next != prior {
		t.Fatalf("stale slot accepted: %#v %v %v", stale, ok, err)
	}
	state, err = Post(state, 0xffff, 0x8000)
	if err != nil {
		t.Fatal(err)
	}
	stateView, _ := Snapshot(state)
	if stateView.Slots[0].Phase || !stateView.ProducerPhase || stateView.ConsumerPhase {
		t.Fatalf("producer phase did not toggle independently after wrap: %#v", stateView)
	}
	state, entry, ok, err = Poll(state)
	if err != nil || !ok || entry != (Entry{CommandID: 0xffff, Status: 0x8000, Phase: false}) {
		t.Fatalf("second-phase poll: %#v %v %v", entry, ok, err)
	}
	stateView, _ = Snapshot(state)
	if !stateView.ProducerPhase || !stateView.ConsumerPhase {
		t.Fatalf("consumer/producer phase mismatch after wrap: %#v", stateView)
	}
}

func TestSnapshotOwnsPhysicalSlots(t *testing.T) {
	state, _ := New(2)
	state, _ = Post(state, 0x1234, 0xabcd)
	view, err := Snapshot(state)
	if err != nil {
		t.Fatal(err)
	}
	view.Slots[0] = Entry{CommandID: 0xffff, Status: 0xffff}
	view.Slots[1] = Entry{CommandID: 0xffff, Status: 0xffff, Phase: true}
	again, err := Snapshot(state)
	if err != nil {
		t.Fatal(err)
	}
	if again.Slots[0] != (Entry{CommandID: 0x1234, Status: 0xabcd, Phase: true}) || again.Slots[1] != (Entry{}) {
		t.Fatalf("snapshot aliased physical slots: %#v", again.Slots)
	}
}

func TestPollRejectsStaleSlotPhaseControl(t *testing.T) {
	state, _ := New(2)
	next, entry, ok, err := Poll(state)
	if err != nil || ok || entry != (Entry{}) || next != state {
		t.Fatalf("empty phase-mismatch slot was consumed: %#v %v %v", entry, ok, err)
	}
}

func TestProducerPhaseTogglesOnWrapControl(t *testing.T) {
	state, _ := New(1)
	state, _ = Post(state, 7, 8)
	state, _, _, _ = Poll(state)
	state, err := Post(state, 9, 10)
	if err != nil {
		t.Fatal(err)
	}
	view, _ := Snapshot(state)
	if !view.ProducerPhase || view.Slots[0].Phase || view.Slots[0].CommandID != 9 {
		t.Fatalf("producer did not toggle phase after wrap: %#v", view)
	}
}

func FuzzCompletionRingAbsoluteSequenceModel(f *testing.F) {
	for _, seed := range [][]byte{{1, 1, 1}, {2, 0, 255, 1, 3, 4}, {3, 1, 2, 0, 0, 2}, {8, 2, 255, 255, 1, 255, 255}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) == 0 {
			return
		}
		depth := int(data[0]%8) + 1
		state, err := New(depth)
		if err != nil {
			t.Fatal(err)
		}
		model := newAbsoluteRing(depth)
		for offset, step := 1, 0; offset+2 < len(data) && step < 256; offset, step = offset+3, step+1 {
			switch data[offset] % 2 {
			case 0:
				id := uint16(data[offset+1])<<8 | uint16(data[offset+2])
				status := uint16(step*257) ^ id
				next, postErr := Post(state, id, status)
				accepted := model.post(id, status)
				if accepted != (postErr == nil) || (!accepted && (!errors.Is(postErr, ErrFull) || next != state)) {
					t.Fatalf("post mismatch at step %d: err=%v", step, postErr)
				}
				if accepted {
					state = next
				}
			case 1:
				next, entry, ok, pollErr := Poll(state)
				modelEntry, modelOK := model.poll()
				if pollErr != nil || ok != modelOK || entry != modelEntry {
					t.Fatalf("poll mismatch at step %d: got %#v/%v/%v, model %#v/%v", step, entry, ok, pollErr, modelEntry, modelOK)
				}
				if modelOK {
					state = next
				} else if next != state {
					t.Fatalf("empty poll changed state at step %d", step)
				}
			}
			sameView(t, state, model.view())
		}
	})
}
