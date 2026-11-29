package nvmesubmissionring

import (
	"errors"
	"testing"
)

type absoluteRing struct {
	depth     uint64
	hostSeq   uint64
	bellSeq   uint64
	deviceSeq uint64
	slots     []Command
}

func newAbsoluteRing(depth int) *absoluteRing {
	return &absoluteRing{depth: uint64(depth), slots: make([]Command, depth)}
}

func (m *absoluteRing) hostWrite(command Command) bool {
	if m.hostSeq-m.deviceSeq >= m.depth-1 {
		return false
	}
	m.slots[m.hostSeq%m.depth] = command
	m.hostSeq++
	return true
}

func (m *absoluteRing) ringDoorbell() { m.bellSeq = m.hostSeq }

func (m *absoluteRing) deviceFetch() (Command, bool) {
	if m.deviceSeq == m.bellSeq {
		return Command{}, false
	}
	command := m.slots[m.deviceSeq%m.depth]
	m.deviceSeq++
	return command, true
}

func (m *absoluteRing) view() View {
	return View{
		Slots:    append([]Command(nil), m.slots...),
		HostTail: int(m.hostSeq % m.depth), DoorbellTail: int(m.bellSeq % m.depth),
		DeviceHead: int(m.deviceSeq % m.depth), Pending: int(m.hostSeq - m.deviceSeq),
		Visible: int(m.bellSeq - m.deviceSeq),
	}
}

func assertView(t *testing.T, state State, want View) {
	t.Helper()
	got, err := Snapshot(state)
	if err != nil {
		t.Fatalf("Snapshot: %v", err)
	}
	if got.HostTail != want.HostTail || got.DoorbellTail != want.DoorbellTail || got.DeviceHead != want.DeviceHead || got.Pending != want.Pending || got.Visible != want.Visible || len(got.Slots) != len(want.Slots) {
		t.Fatalf("view mismatch: got %#v want %#v", got, want)
	}
	for i := range got.Slots {
		if got.Slots[i] != want.Slots[i] {
			t.Fatalf("slot %d mismatch: got %#v want %#v", i, got.Slots[i], want.Slots[i])
		}
	}
}

func commandFor(history, step int) Command {
	return Command{
		CommandID: uint16(history*37 + step),
		Opcode:    uint8(history ^ (step * 13)),
		LBA:       uint64(history)*0x100000001 + uint64(step)*0x10001,
	}
}

func TestAbsoluteSequenceHistories(t *testing.T) {
	for depth := 2; depth <= 4; depth++ {
		for encoded := 0; encoded < 6561; encoded++ { // all 3^8 host/doorbell/fetch histories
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
					command := commandFor(encoded, step)
					prior := state
					next, hostErr := HostWrite(state, command)
					accepted := model.hostWrite(command)
					if accepted {
						if hostErr != nil {
							t.Fatalf("depth %d history %d step %d HostWrite: %v", depth, encoded, step, hostErr)
						}
						state = next
					} else if !errors.Is(hostErr, ErrFull) || next != prior {
						t.Fatalf("reserved-slot refusal changed state: depth=%d history=%d step=%d err=%v", depth, encoded, step, hostErr)
					}
				case 1:
					next, bellErr := RingTailDoorbell(state)
					if bellErr != nil {
						t.Fatalf("depth %d history %d step %d doorbell: %v", depth, encoded, step, bellErr)
					}
					state = next
					model.ringDoorbell()
				case 2:
					prior := state
					next, command, ok, fetchErr := DeviceFetch(state)
					modelCommand, modelOK := model.deviceFetch()
					if fetchErr != nil || command != modelCommand || ok != modelOK {
						t.Fatalf("depth %d history %d step %d fetch=(%#v,%v,%v), model=(%#v,%v)", depth, encoded, step, command, ok, fetchErr, modelCommand, modelOK)
					}
					if modelOK {
						state = next
					} else if next != prior {
						t.Fatalf("empty fetch changed state: depth=%d history=%d step=%d", depth, encoded, step)
					}
				}
				assertView(t, state, model.view())
			}
		}
	}
}

func TestDepthAndZeroStatePrecedence(t *testing.T) {
	for _, depth := range []int{-1, 0, 1, MaxDepth + 1} {
		if state, err := New(depth); !errors.Is(err, ErrDepth) || state != (State{}) {
			t.Fatalf("New(%d) = %#v, %v", depth, state, err)
		}
	}
	for _, depth := range []int{2, MaxDepth} {
		if _, err := New(depth); err != nil {
			t.Fatalf("New(%d): %v", depth, err)
		}
	}
	var zero State
	if next, err := HostWrite(zero, Command{}); !errors.Is(err, ErrState) || next != zero {
		t.Fatalf("HostWrite zero state: %#v, %v", next, err)
	}
	if next, err := RingTailDoorbell(zero); !errors.Is(err, ErrState) || next != zero {
		t.Fatalf("RingTailDoorbell zero state: %#v, %v", next, err)
	}
	if next, command, ok, err := DeviceFetch(zero); !errors.Is(err, ErrState) || next != zero || command != (Command{}) || ok {
		t.Fatalf("DeviceFetch zero state: %#v %#v %v %v", next, command, ok, err)
	}
	if view, err := Snapshot(zero); !errors.Is(err, ErrState) || view.Slots != nil {
		t.Fatalf("Snapshot zero state: %#v, %v", view, err)
	}
}

func TestHostWriteReservesOneSlotControl(t *testing.T) {
	state, _ := New(2)
	state, err := HostWrite(state, Command{CommandID: 0xffff, Opcode: 0xff, LBA: ^uint64(0)})
	if err != nil {
		t.Fatal(err)
	}
	prior := state
	if next, err := HostWrite(state, Command{CommandID: 1}); !errors.Is(err, ErrFull) || next != prior {
		t.Fatalf("reserved slot was overbooked: %#v %v", next, err)
	}
}

func TestDeviceCannotFetchStagedWorkControl(t *testing.T) {
	state, _ := New(4)
	state, err := HostWrite(state, Command{CommandID: 0xffff, Opcode: 0xfe, LBA: 0xfedcba9876543210})
	if err != nil {
		t.Fatal(err)
	}
	prior := state
	next, command, ok, err := DeviceFetch(state)
	if err != nil || ok || command != (Command{}) || next != prior {
		t.Fatalf("device fetched staged work: %#v %v %v", command, ok, err)
	}
}

func TestDoorbellPublishesBatchAndIsIdempotent(t *testing.T) {
	state, _ := New(5)
	for _, command := range []Command{
		{CommandID: 0, Opcode: 0, LBA: 0},
		{CommandID: 0xffff, Opcode: 0xff, LBA: ^uint64(0)},
		{CommandID: 0x8000, Opcode: 0x80, LBA: 0x8000000000000000},
	} {
		var err error
		state, err = HostWrite(state, command)
		if err != nil {
			t.Fatal(err)
		}
	}
	staged, _ := Snapshot(state)
	if staged.Visible != 0 || staged.Pending != 3 {
		t.Fatalf("staged commands became visible before doorbell: %#v", staged)
	}
	state, _ = RingTailDoorbell(state)
	published, _ := Snapshot(state)
	if published.Visible != 3 || published.Pending != 3 {
		t.Fatalf("doorbell did not publish entire batch: %#v", published)
	}
	state, _ = RingTailDoorbell(state)
	repeated, _ := Snapshot(state)
	if repeated.Visible != 3 || repeated.Pending != 3 || repeated.DoorbellTail != published.DoorbellTail {
		t.Fatalf("repeated doorbell changed publication: %#v", repeated)
	}
	for i := 0; i < 3; i++ {
		next, _, ok, err := DeviceFetch(state)
		if err != nil || !ok {
			t.Fatalf("fetch %d: ok=%v err=%v", i, ok, err)
		}
		state = next
	}
	finished, _ := Snapshot(state)
	if finished.Pending != 0 || finished.Visible != 0 {
		t.Fatalf("fetches did not drain ring: %#v", finished)
	}
}

func TestMaximumDepthCapacityAndWrap(t *testing.T) {
	state, err := New(MaxDepth)
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < MaxDepth-1; i++ {
		command := Command{CommandID: uint16(i), Opcode: uint8(255 - i), LBA: uint64(i) * 0x100000001}
		state, err = HostWrite(state, command)
		if err != nil {
			t.Fatalf("HostWrite %d: %v", i, err)
		}
	}
	full := state
	if next, err := HostWrite(state, Command{CommandID: 0xffff, Opcode: 0xff, LBA: ^uint64(0)}); !errors.Is(err, ErrFull) || next != full {
		t.Fatalf("maximum ring used reserved slot: %v", err)
	}
	state, err = RingTailDoorbell(state)
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < MaxDepth-1; i++ {
		var command Command
		var ok bool
		state, command, ok, err = DeviceFetch(state)
		if err != nil || !ok || command.CommandID != uint16(i) {
			t.Fatalf("DeviceFetch %d: %#v %v %v", i, command, ok, err)
		}
	}
	wrapped := Command{CommandID: 0xffff, Opcode: 0xff, LBA: ^uint64(0)}
	state, err = HostWrite(state, wrapped)
	if err != nil {
		t.Fatal(err)
	}
	state, err = RingTailDoorbell(state)
	if err != nil {
		t.Fatal(err)
	}
	state, got, ok, err := DeviceFetch(state)
	if err != nil || !ok || got != wrapped {
		t.Fatalf("wrapped command: %#v %v %v", got, ok, err)
	}
	view, err := Snapshot(state)
	if err != nil || view.HostTail != 0 || view.DeviceHead != 0 || view.Pending != 0 || view.Visible != 0 {
		t.Fatalf("maximum ring wrap state: %#v %v", view, err)
	}
}

func TestSnapshotOwnsPhysicalSlots(t *testing.T) {
	state, _ := New(3)
	command := Command{CommandID: 17, Opcode: 0x80, LBA: 0x1234567890abcdef}
	state, _ = HostWrite(state, command)
	state, _ = RingTailDoorbell(state)
	state, _, _, _ = DeviceFetch(state)
	view, err := Snapshot(state)
	if err != nil {
		t.Fatal(err)
	}
	if view.Slots[0] != command {
		t.Fatalf("consumed slot bytes were not retained: %#v", view.Slots[0])
	}
	view.Slots[0] = Command{}
	view.Slots[1] = Command{CommandID: 1}
	again, err := Snapshot(state)
	if err != nil {
		t.Fatal(err)
	}
	if again.Slots[0] != command || again.Slots[1] != (Command{}) {
		t.Fatalf("snapshot aliased physical slots: %#v", again.Slots)
	}
}

func FuzzSubmissionRingAbsoluteSequenceModel(f *testing.F) {
	for _, seed := range [][]byte{{2, 0, 1, 2}, {3, 1, 0, 2, 1, 0}, {4, 0xff, 0xff, 0xff, 1, 2}, {8, 2, 0, 0, 0, 0, 1}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) == 0 {
			return
		}
		depth := int(data[0]%63) + 2
		state, err := New(depth)
		if err != nil {
			t.Fatal(err)
		}
		model := newAbsoluteRing(depth)
		for offset, step := 1, 0; offset+4 < len(data) && step < 256; offset, step = offset+5, step+1 {
			switch data[offset] % 3 {
			case 0:
				command := Command{
					CommandID: uint16(data[offset+1])<<8 | uint16(data[offset+2]),
					Opcode:    data[offset+3],
					LBA:       uint64(data[offset+4])<<56 | uint64(step)<<24 | uint64(data[offset+2])<<8 | uint64(data[offset+1]),
				}
				next, hostErr := HostWrite(state, command)
				accepted := model.hostWrite(command)
				if accepted != (hostErr == nil) || (!accepted && (!errors.Is(hostErr, ErrFull) || next != state)) {
					t.Fatalf("host write mismatch at step %d: err=%v", step, hostErr)
				}
				if accepted {
					state = next
				}
			case 1:
				state, err = RingTailDoorbell(state)
				if err != nil {
					t.Fatalf("doorbell at step %d: %v", step, err)
				}
				model.ringDoorbell()
			case 2:
				prior := state
				next, command, ok, fetchErr := DeviceFetch(state)
				modelCommand, modelOK := model.deviceFetch()
				if fetchErr != nil || command != modelCommand || ok != modelOK {
					t.Fatalf("fetch mismatch at step %d: got %#v/%v/%v, model %#v/%v", step, command, ok, fetchErr, modelCommand, modelOK)
				}
				if modelOK {
					state = next
				} else if next != prior {
					t.Fatalf("empty fetch changed state at step %d", step)
				}
			}
			assertView(t, state, model.view())
		}
	})
}
