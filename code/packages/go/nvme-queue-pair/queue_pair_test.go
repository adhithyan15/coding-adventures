package nvmequeuepair

import (
	"errors"
	"testing"

	nvmecompletionring "github.com/adhithyan15/coding-adventures/code/packages/go/nvme-completion-ring"
	nvmesubmissionring "github.com/adhithyan15/coding-adventures/code/packages/go/nvme-submission-ring"
)

type absoluteQueue struct {
	subDepth uint64
	cqDepth  uint64
	hostSeq  uint64
	bellSeq  uint64
	fetchSeq uint64
	postSeq  uint64
	pollSeq  uint64
	submit   []nvmesubmissionring.Command
	complete []nvmecompletionring.Entry
	owned    map[uint16]Stage
	limit    int
}

func newAbsoluteQueue(subDepth, cqDepth, limit int) *absoluteQueue {
	return &absoluteQueue{
		subDepth: uint64(subDepth), cqDepth: uint64(cqDepth),
		submit:   make([]nvmesubmissionring.Command, subDepth),
		complete: make([]nvmecompletionring.Entry, cqDepth),
		owned:    make(map[uint16]Stage), limit: limit,
	}
}

func (m *absoluteQueue) hostWrite(command nvmesubmissionring.Command) error {
	if _, exists := m.owned[command.CommandID]; exists {
		return ErrDuplicateID
	}
	if len(m.owned) >= m.limit {
		return ErrOutstandingFull
	}
	if m.hostSeq-m.fetchSeq >= m.subDepth-1 {
		return nvmesubmissionring.ErrFull
	}
	m.submit[m.hostSeq%m.subDepth] = command
	m.hostSeq++
	m.owned[command.CommandID] = Submitted
	return nil
}

func (m *absoluteQueue) doorbell() { m.bellSeq = m.hostSeq }

func (m *absoluteQueue) fetch() (nvmesubmissionring.Command, bool) {
	if m.fetchSeq == m.bellSeq {
		return nvmesubmissionring.Command{}, false
	}
	command := m.submit[m.fetchSeq%m.subDepth]
	m.fetchSeq++
	m.owned[command.CommandID] = Fetched
	return command, true
}

func (m *absoluteQueue) deviceComplete(id, status uint16) error {
	stage, found := m.owned[id]
	if !found {
		return ErrUnknownID
	}
	if stage != Fetched {
		return ErrCommandStage
	}
	if m.postSeq-m.pollSeq >= m.cqDepth {
		return nvmecompletionring.ErrFull
	}
	phase := (m.postSeq/m.cqDepth)%2 == 0
	m.complete[m.postSeq%m.cqDepth] = nvmecompletionring.Entry{CommandID: id, Status: status, Phase: phase}
	m.postSeq++
	m.owned[id] = CompletionPosted
	return nil
}

func (m *absoluteQueue) poll() (nvmecompletionring.Entry, bool) {
	index := m.pollSeq % m.cqDepth
	entry := m.complete[index]
	expectedPhase := (m.pollSeq/m.cqDepth)%2 == 0
	if entry.Phase != expectedPhase {
		return nvmecompletionring.Entry{}, false
	}
	m.pollSeq++
	delete(m.owned, entry.CommandID)
	return entry, true
}

func (m *absoluteQueue) view() View {
	subSlots := append([]nvmesubmissionring.Command(nil), m.submit...)
	completionSlots := append([]nvmecompletionring.Entry(nil), m.complete...)
	owned := make([]Ownership, 0, len(m.owned))
	for id, stage := range m.owned {
		owned = append(owned, Ownership{CommandID: id, Stage: stage})
	}
	for i := 1; i < len(owned); i++ {
		for j := i; j > 0 && owned[j].CommandID < owned[j-1].CommandID; j-- {
			owned[j], owned[j-1] = owned[j-1], owned[j]
		}
	}
	return View{
		Submission: nvmesubmissionring.View{
			Slots:    subSlots,
			HostTail: int(m.hostSeq % m.subDepth), DoorbellTail: int(m.bellSeq % m.subDepth),
			DeviceHead: int(m.fetchSeq % m.subDepth), Pending: int(m.hostSeq - m.fetchSeq), Visible: int(m.bellSeq - m.fetchSeq),
		},
		Completion: nvmecompletionring.View{
			Slots:    completionSlots,
			Producer: int(m.postSeq % m.cqDepth), Consumer: int(m.pollSeq % m.cqDepth),
			ProducerPhase: (m.postSeq/m.cqDepth)%2 == 0, ConsumerPhase: (m.pollSeq/m.cqDepth)%2 == 0,
			Occupied: int(m.postSeq - m.pollSeq),
		},
		Owned: owned,
	}
}

func assertModel(t *testing.T, state State, model *absoluteQueue) {
	t.Helper()
	got, err := Snapshot(state)
	if err != nil {
		t.Fatalf("Snapshot: %v", err)
	}
	want := model.view()
	if got.Submission.HostTail != want.Submission.HostTail || got.Submission.DoorbellTail != want.Submission.DoorbellTail || got.Submission.DeviceHead != want.Submission.DeviceHead || got.Submission.Pending != want.Submission.Pending || got.Submission.Visible != want.Submission.Visible {
		t.Fatalf("submission view mismatch: got %#v want %#v", got.Submission, want.Submission)
	}
	for i := range want.Submission.Slots {
		if got.Submission.Slots[i] != want.Submission.Slots[i] {
			t.Fatalf("submission slot %d mismatch: got %#v want %#v", i, got.Submission.Slots[i], want.Submission.Slots[i])
		}
	}
	if got.Completion.Producer != want.Completion.Producer || got.Completion.Consumer != want.Completion.Consumer || got.Completion.ProducerPhase != want.Completion.ProducerPhase || got.Completion.ConsumerPhase != want.Completion.ConsumerPhase || got.Completion.Occupied != want.Completion.Occupied {
		t.Fatalf("completion view mismatch: got %#v want %#v", got.Completion, want.Completion)
	}
	for i := range want.Completion.Slots {
		if got.Completion.Slots[i] != want.Completion.Slots[i] {
			t.Fatalf("completion slot %d mismatch: got %#v want %#v", i, got.Completion.Slots[i], want.Completion.Slots[i])
		}
	}
	if len(got.Owned) != len(want.Owned) {
		t.Fatalf("ownership length: got %#v want %#v", got.Owned, want.Owned)
	}
	for i := range want.Owned {
		if got.Owned[i] != want.Owned[i] {
			t.Fatalf("ownership %d mismatch: got %#v want %#v", i, got.Owned[i], want.Owned[i])
		}
	}
}

func operationCommand(encoded, step int, id uint16) nvmesubmissionring.Command {
	return nvmesubmissionring.Command{
		CommandID: id,
		Opcode:    uint8(encoded*11 + step*7),
		LBA:       uint64(encoded)*0x100000001 + uint64(step)*0x123456789,
	}
}

func requireError(t *testing.T, got, want error) {
	t.Helper()
	if !errors.Is(got, want) {
		t.Fatalf("error = %v, want %v", got, want)
	}
}

func TestAbsoluteQueueHistories(t *testing.T) {
	configs := [][3]int{{2, 2, 2}, {3, 2, 3}, {3, 3, 2}}
	for _, config := range configs {
		subDepth, cqDepth, limit := config[0], config[1], config[2]
		for encoded := 0; encoded < 78125; encoded++ { // all 5^7 operation histories
			state, err := New(subDepth, cqDepth, limit)
			if err != nil {
				t.Fatal(err)
			}
			model := newAbsoluteQueue(subDepth, cqDepth, limit)
			word := encoded
			for step := 0; step < 7; step++ {
				op := word % 5
				word /= 5
				id := uint16(1 + ((encoded >> (step % 8)) & 1))
				switch op {
				case 0:
					command := operationCommand(encoded, step, id)
					prior := state
					next, hostErr := HostWrite(state, command)
					modelErr := model.hostWrite(command)
					if hostErr != nil || modelErr != nil {
						if !errors.Is(hostErr, modelErr) || next != prior {
							t.Fatalf("HostWrite error mismatch: got %v want %v", hostErr, modelErr)
						}
					} else {
						state = next
					}
				case 1:
					next, doorbellErr := RingTailDoorbell(state)
					if doorbellErr != nil {
						t.Fatal(doorbellErr)
					}
					state = next
					model.doorbell()
				case 2:
					prior := state
					next, command, ok, fetchErr := DeviceFetch(state)
					modelCommand, modelOK := model.fetch()
					if fetchErr != nil || command != modelCommand || ok != modelOK {
						t.Fatalf("DeviceFetch mismatch: got %#v/%v/%v want %#v/%v", command, ok, fetchErr, modelCommand, modelOK)
					}
					if modelOK {
						state = next
					} else if next != prior {
						t.Fatal("empty DeviceFetch changed state")
					}
				case 3:
					prior := state
					status := uint16(encoded*3 + step*0x101)
					next, completeErr := DeviceComplete(state, id, status)
					modelErr := model.deviceComplete(id, status)
					if completeErr != nil || modelErr != nil {
						if !errors.Is(completeErr, modelErr) || next != prior {
							t.Fatalf("DeviceComplete error mismatch: got %v want %v", completeErr, modelErr)
						}
					} else {
						state = next
					}
				case 4:
					prior := state
					next, entry, ok, pollErr := HostPoll(state)
					modelEntry, modelOK := model.poll()
					if pollErr != nil || entry != modelEntry || ok != modelOK {
						t.Fatalf("HostPoll mismatch: got %#v/%v/%v want %#v/%v", entry, ok, pollErr, modelEntry, modelOK)
					}
					if modelOK {
						state = next
					} else if next != prior {
						t.Fatal("empty HostPoll changed state")
					}
				}
				assertModel(t, state, model)
			}
		}
	}
}

func TestConstructorAndZeroStatePrecedence(t *testing.T) {
	if _, err := New(1, 2, 1); !errors.Is(err, nvmesubmissionring.ErrDepth) {
		t.Fatalf("submission depth precedence: %v", err)
	}
	if _, err := New(2, 0, 1); !errors.Is(err, nvmecompletionring.ErrDepth) {
		t.Fatalf("completion depth precedence: %v", err)
	}
	for _, limit := range []int{-1, 0, MaxOutstanding + 1} {
		if state, err := New(2, 2, limit); !errors.Is(err, ErrOutstandingLimit) || state != (State{}) {
			t.Fatalf("New limit %d = %#v, %v", limit, state, err)
		}
	}
	for _, limit := range []int{1, MaxOutstanding} {
		if _, err := New(2, 2, limit); err != nil {
			t.Fatalf("New limit %d: %v", limit, err)
		}
	}
	var zero State
	if next, err := HostWrite(zero, nvmesubmissionring.Command{CommandID: 1}); !errors.Is(err, ErrState) || next != zero {
		t.Fatalf("HostWrite zero state: %#v %v", next, err)
	}
	if next, err := RingTailDoorbell(zero); !errors.Is(err, ErrState) || next != zero {
		t.Fatalf("doorbell zero state: %#v %v", next, err)
	}
	if next, command, ok, err := DeviceFetch(zero); !errors.Is(err, ErrState) || next != zero || command != (nvmesubmissionring.Command{}) || ok {
		t.Fatalf("fetch zero state: %#v %#v %v %v", next, command, ok, err)
	}
	if next, err := DeviceComplete(zero, 1, 0); !errors.Is(err, ErrState) || next != zero {
		t.Fatalf("complete zero state: %#v %v", next, err)
	}
	if next, entry, ok, err := HostPoll(zero); !errors.Is(err, ErrState) || next != zero || entry != (nvmecompletionring.Entry{}) || ok {
		t.Fatalf("poll zero state: %#v %#v %v %v", next, entry, ok, err)
	}
	if view, err := Snapshot(zero); !errors.Is(err, ErrState) || view.Owned != nil {
		t.Fatalf("snapshot zero state: %#v %v", view, err)
	}
}

func TestOutOfOrderCompletionAndOwnershipLifetime(t *testing.T) {
	state, err := New(4, 2, 4)
	if err != nil {
		t.Fatal(err)
	}
	first := nvmesubmissionring.Command{CommandID: 0xffff, Opcode: 0xff, LBA: ^uint64(0)}
	second := nvmesubmissionring.Command{CommandID: 0, Opcode: 0, LBA: 0}
	state, err = HostWrite(state, first)
	if err != nil {
		t.Fatal(err)
	}
	state, err = HostWrite(state, second)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := DeviceComplete(state, first.CommandID, 1); !errors.Is(err, ErrCommandStage) {
		t.Fatalf("unfetched completion: %v", err)
	}
	state, _ = RingTailDoorbell(state)
	state, fetchedFirst, ok, err := DeviceFetch(state)
	if err != nil || !ok || fetchedFirst != first {
		t.Fatalf("first fetch: %#v %v %v", fetchedFirst, ok, err)
	}
	state, fetchedSecond, ok, err := DeviceFetch(state)
	if err != nil || !ok || fetchedSecond != second {
		t.Fatalf("second fetch: %#v %v %v", fetchedSecond, ok, err)
	}
	if _, err := DeviceComplete(state, 7, 0); !errors.Is(err, ErrUnknownID) {
		t.Fatalf("unknown ID: %v", err)
	}
	state, err = DeviceComplete(state, second.CommandID, 0x8000)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := HostWrite(state, second); !errors.Is(err, ErrDuplicateID) {
		t.Fatalf("ID released at completion post: %v", err)
	}
	state, err = DeviceComplete(state, first.CommandID, 0xffff)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := DeviceComplete(state, first.CommandID, 0); !errors.Is(err, ErrCommandStage) {
		t.Fatalf("completion-posted command accepted again: %v", err)
	}
	state, entry, ok, err := HostPoll(state)
	if err != nil || !ok || entry != (nvmecompletionring.Entry{CommandID: second.CommandID, Status: 0x8000, Phase: true}) {
		t.Fatalf("out-of-order completion poll: %#v %v %v", entry, ok, err)
	}
	state, err = HostWrite(state, second)
	if err != nil {
		t.Fatalf("ID not reusable after host poll: %v", err)
	}
	view, err := Snapshot(state)
	if err != nil || len(view.Owned) != 2 || view.Owned[0] != (Ownership{CommandID: 0, Stage: Submitted}) || view.Owned[1] != (Ownership{CommandID: 0xffff, Stage: CompletionPosted}) {
		t.Fatalf("sorted ownership after reuse: %#v %v", view.Owned, err)
	}
}

func TestCompletionFullRetainsFetchedIDUntilRetry(t *testing.T) {
	state, _ := New(4, 2, 4)
	commands := []nvmesubmissionring.Command{{CommandID: 1}, {CommandID: 2}, {CommandID: 3}}
	for _, command := range commands {
		var err error
		state, err = HostWrite(state, command)
		if err != nil {
			t.Fatal(err)
		}
	}
	state, _ = RingTailDoorbell(state)
	for range commands {
		var command nvmesubmissionring.Command
		var ok bool
		var err error
		state, command, ok, err = DeviceFetch(state)
		if err != nil || !ok {
			t.Fatalf("fetch %#v: %v %v", command, ok, err)
		}
	}
	for _, id := range []uint16{1, 2} {
		var err error
		state, err = DeviceComplete(state, id, id+100)
		if err != nil {
			t.Fatal(err)
		}
	}
	full := state
	if next, err := DeviceComplete(state, 3, 103); !errors.Is(err, nvmecompletionring.ErrFull) || next != full {
		t.Fatalf("full completion ring changed ownership: %v", err)
	}
	view, _ := Snapshot(state)
	if view.Owned[2] != (Ownership{CommandID: 3, Stage: Fetched}) {
		t.Fatalf("CQ-full ID stage not retained: %#v", view.Owned)
	}
	state, _, ok, err := HostPoll(state)
	if err != nil || !ok {
		t.Fatalf("host poll: %v %v", ok, err)
	}
	state, err = DeviceComplete(state, 3, 103)
	if err != nil {
		t.Fatalf("retry completion after host poll: %v", err)
	}
	view, _ = Snapshot(state)
	if len(view.Owned) != 2 || view.Owned[1] != (Ownership{CommandID: 3, Stage: CompletionPosted}) {
		t.Fatalf("retry did not post completion: %#v", view.Owned)
	}
}

func TestOutstandingLimitAndDuplicatePrecedence(t *testing.T) {
	state, err := New(2, 2, 1)
	if err != nil {
		t.Fatal(err)
	}
	first := nvmesubmissionring.Command{CommandID: 9}
	state, err = HostWrite(state, first)
	if err != nil {
		t.Fatal(err)
	}
	prior := state
	if next, err := HostWrite(state, nvmesubmissionring.Command{CommandID: 10}); !errors.Is(err, ErrOutstandingFull) || next != prior {
		t.Fatalf("limit did not precede submission full: next=%#v err=%v", next, err)
	}
	if next, err := HostWrite(state, first); !errors.Is(err, ErrDuplicateID) || next != prior {
		t.Fatalf("duplicate did not precede outstanding full: next=%#v err=%v", next, err)
	}
}

func TestLowerRingRefusalsArePreserved(t *testing.T) {
	command := nvmesubmissionring.Command{CommandID: 17}
	base, err := New(2, 2, 2)
	if err != nil {
		t.Fatal(err)
	}
	invalidSubmission := State{completion: base.completion, limit: base.limit}
	if next, err := HostWrite(invalidSubmission, command); !errors.Is(err, nvmesubmissionring.ErrState) || next != invalidSubmission {
		t.Fatalf("HostWrite lower error: %#v %v", next, err)
	}
	if next, err := RingTailDoorbell(invalidSubmission); !errors.Is(err, nvmesubmissionring.ErrState) || next != invalidSubmission {
		t.Fatalf("doorbell lower error: %#v %v", next, err)
	}
	if next, got, ok, err := DeviceFetch(invalidSubmission); !errors.Is(err, nvmesubmissionring.ErrState) || next != invalidSubmission || got != (nvmesubmissionring.Command{}) || ok {
		t.Fatalf("fetch lower error: %#v %#v %v %v", next, got, ok, err)
	}
	if view, err := Snapshot(invalidSubmission); !errors.Is(err, nvmesubmissionring.ErrState) || view.Submission.Slots != nil {
		t.Fatalf("submission snapshot lower error: %#v %v", view, err)
	}

	invalidCompletion := State{submission: base.submission, limit: base.limit}
	if next, entry, ok, err := HostPoll(invalidCompletion); !errors.Is(err, nvmecompletionring.ErrState) || next != invalidCompletion || entry != (nvmecompletionring.Entry{}) || ok {
		t.Fatalf("host poll lower error: %#v %#v %v %v", next, entry, ok, err)
	}
	if view, err := Snapshot(invalidCompletion); !errors.Is(err, nvmecompletionring.ErrState) || view.Completion.Slots != nil {
		t.Fatalf("completion snapshot lower error: %#v %v", view, err)
	}
	fetchedOwner := State{limit: 1, ownedCount: 1, owned: [MaxOutstanding]Ownership{{CommandID: 17, Stage: Fetched}}}
	if next, err := DeviceComplete(fetchedOwner, 17, 0); !errors.Is(err, nvmecompletionring.ErrState) || next != fetchedOwner {
		t.Fatalf("completion post lower error: %#v %v", next, err)
	}
}

func TestLowerConsumptionWithoutMatchingOwnershipIsAtomic(t *testing.T) {
	submission, _ := nvmesubmissionring.New(2)
	submission, _ = nvmesubmissionring.HostWrite(submission, nvmesubmissionring.Command{CommandID: 77})
	submission, _ = nvmesubmissionring.RingTailDoorbell(submission)
	state := State{submission: submission, limit: 1}
	if next, command, ok, err := DeviceFetch(state); !errors.Is(err, ErrState) || next != state || command != (nvmesubmissionring.Command{}) || ok {
		t.Fatalf("fetch without owner changed pair: %#v %#v %v %v", next, command, ok, err)
	}
	completion, _ := nvmecompletionring.New(2)
	completion, _ = nvmecompletionring.Post(completion, 77, 88)
	state = State{completion: completion, limit: 1}
	if next, entry, ok, err := HostPoll(state); !errors.Is(err, ErrState) || next != state || entry != (nvmecompletionring.Entry{}) || ok {
		t.Fatalf("poll without owner changed pair: %#v %#v %v %v", next, entry, ok, err)
	}
}

func TestSnapshotOwnsAllViews(t *testing.T) {
	state, _ := New(3, 3, 3)
	command := nvmesubmissionring.Command{CommandID: 42, Opcode: 7, LBA: 99}
	state, _ = HostWrite(state, command)
	state, _ = RingTailDoorbell(state)
	state, _, _, _ = DeviceFetch(state)
	state, _ = DeviceComplete(state, command.CommandID, 123)
	view, err := Snapshot(state)
	if err != nil {
		t.Fatal(err)
	}
	view.Submission.Slots[0] = nvmesubmissionring.Command{}
	view.Completion.Slots[0] = nvmecompletionring.Entry{}
	view.Owned[0] = Ownership{}
	again, err := Snapshot(state)
	if err != nil {
		t.Fatal(err)
	}
	if again.Submission.Slots[0] != command || again.Completion.Slots[0] != (nvmecompletionring.Entry{CommandID: 42, Status: 123, Phase: true}) || again.Owned[0] != (Ownership{CommandID: 42, Stage: CompletionPosted}) {
		t.Fatalf("snapshot aliases queue-pair state: %#v", again)
	}
}

func TestRetainIDUntilPollControl(t *testing.T) {
	state, _ := New(3, 3, 3)
	command := nvmesubmissionring.Command{CommandID: 9}
	state, _ = HostWrite(state, command)
	state, _ = RingTailDoorbell(state)
	state, _, _, _ = DeviceFetch(state)
	state, err := DeviceComplete(state, command.CommandID, 4)
	if err != nil {
		t.Fatal(err)
	}
	prior := state
	if next, err := HostWrite(state, command); !errors.Is(err, ErrDuplicateID) || next != prior {
		t.Fatalf("completion-posted ID released before host poll: %v", err)
	}
}

func TestRejectCompletionBeforeFetchControl(t *testing.T) {
	state, _ := New(3, 3, 3)
	command := nvmesubmissionring.Command{CommandID: 9}
	state, _ = HostWrite(state, command)
	state, _ = RingTailDoorbell(state)
	prior := state
	if next, err := DeviceComplete(state, command.CommandID, 4); !errors.Is(err, ErrCommandStage) || next != prior {
		t.Fatalf("unfetched command completed: %v", err)
	}
}

func FuzzQueuePairAbsoluteLifecycle(f *testing.F) {
	for _, seed := range [][]byte{{2, 2, 2, 0, 1, 2}, {3, 2, 3, 0, 1, 2, 3, 4}, {2, 3, 4, 0xff, 1, 2, 0, 4}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) < 3 {
			return
		}
		subDepth := int(data[0]%7) + 2
		cqDepth := int(data[1]%7) + 2
		limit := int(data[2]%MaxOutstanding) + 1
		state, err := New(subDepth, cqDepth, limit)
		if err != nil {
			t.Fatal(err)
		}
		model := newAbsoluteQueue(subDepth, cqDepth, limit)
		for offset, step := 3, 0; offset+5 < len(data) && step < 128; offset, step = offset+6, step+1 {
			id := uint16(data[offset+1])<<8 | uint16(data[offset+2])
			command := nvmesubmissionring.Command{CommandID: id, Opcode: data[offset+3], LBA: uint64(data[offset+4])<<32 | uint64(data[offset+5])}
			switch data[offset] % 5 {
			case 0:
				prior := state
				next, hostErr := HostWrite(state, command)
				modelErr := model.hostWrite(command)
				if hostErr != nil || modelErr != nil {
					if !errors.Is(hostErr, modelErr) || next != prior {
						t.Fatalf("HostWrite mismatch: got %v want %v", hostErr, modelErr)
					}
				} else {
					state = next
				}
			case 1:
				state, err = RingTailDoorbell(state)
				if err != nil {
					t.Fatal(err)
				}
				model.doorbell()
			case 2:
				prior := state
				next, fetched, ok, fetchErr := DeviceFetch(state)
				modelCommand, modelOK := model.fetch()
				if fetchErr != nil || fetched != modelCommand || ok != modelOK {
					t.Fatalf("fetch mismatch: got %#v/%v/%v want %#v/%v", fetched, ok, fetchErr, modelCommand, modelOK)
				}
				if modelOK {
					state = next
				} else if next != prior {
					t.Fatal("empty fetch changed state")
				}
			case 3:
				status := uint16(data[offset+5])<<8 | uint16(step)
				prior := state
				next, completeErr := DeviceComplete(state, id, status)
				modelErr := model.deviceComplete(id, status)
				if completeErr != nil || modelErr != nil {
					if !errors.Is(completeErr, modelErr) || next != prior {
						t.Fatalf("complete mismatch: got %v want %v", completeErr, modelErr)
					}
				} else {
					state = next
				}
			case 4:
				prior := state
				next, entry, ok, pollErr := HostPoll(state)
				modelEntry, modelOK := model.poll()
				if pollErr != nil || entry != modelEntry || ok != modelOK {
					t.Fatalf("poll mismatch: got %#v/%v/%v want %#v/%v", entry, ok, pollErr, modelEntry, modelOK)
				}
				if modelOK {
					state = next
				} else if next != prior {
					t.Fatal("empty poll changed state")
				}
			}
			assertModel(t, state, model)
		}
	})
}
