package storagewalfrontierbankselection

import (
	"bytes"
	"errors"
	"testing"

	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
)

func bankRecord(epoch, generation, rank uint64) storagewalfrontierrecord.Record {
	return storagewalfrontierrecord.Record{Epoch: epoch, Generation: generation, LastCommitLSN: rank}
}

func bankFrame(t testing.TB, record storagewalfrontierrecord.Record) []byte {
	t.Helper()
	frame, err := storagewalfrontierrecord.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func TestNewerBankWins(t *testing.T) {
	old := bankRecord(3, 4, 12)
	newer := bankRecord(3, 5, 19)
	for _, test := range []struct {
		name   string
		frames [4][]byte
		record storagewalfrontierrecord.Record
		bank   int
		mask   [4]bool
	}{
		{"bank one newer", [4][]byte{bankFrame(t, old), bankFrame(t, old), bankFrame(t, newer), bankFrame(t, newer)}, newer, 1, [4]bool{false, false, true, true}},
		{"bank zero newer", [4][]byte{bankFrame(t, newer), bankFrame(t, newer), bankFrame(t, old), bankFrame(t, old)}, newer, 0, [4]bool{true, true, false, false}},
		{"equal banks choose zero", [4][]byte{bankFrame(t, old), bankFrame(t, old), bankFrame(t, old), bankFrame(t, old)}, old, 0, [4]bool{true, true, true, true}},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Select(3, test.frames)
			want := Selection{Record: test.record, Bank: test.bank, Matching: test.mask}
			if err != nil || got != want {
				t.Fatalf("Select=(%+v,%v), want %+v", got, err, want)
			}
		})
	}
}

func TestSingleValidBankAndSingleCopyFault(t *testing.T) {
	old := bankRecord(3, 4, 12)
	newer := bankRecord(3, 5, 19)
	frames := [4][]byte{bankFrame(t, old), bankFrame(t, old), bankFrame(t, newer), []byte("torn")}
	got, err := Select(3, frames)
	if err != nil || got != (Selection{Record: old, Bank: 0, Matching: [4]bool{true, true, false, false}}) {
		t.Fatalf("single-bank selection=(%+v,%v)", got, err)
	}
	frames = [4][]byte{bankFrame(t, newer), bankFrame(t, newer), bankFrame(t, newer), bankFrame(t, newer)}
	for slot := range frames {
		faulted := frames
		faulted[slot] = nil
		got, err := Select(3, faulted)
		wantMask := [4]bool{true, true, true, true}
		wantMask[slot] = false
		wantBank := 0
		if slot < 2 {
			wantBank = 1
		}
		if err != nil || got != (Selection{Record: newer, Bank: wantBank, Matching: wantMask}) {
			t.Fatalf("slot %d single-copy fault=(%+v,%v)", slot, got, err)
		}
	}
}

func TestCrossBankVotesDoNotFormBank(t *testing.T) {
	old := bankRecord(3, 4, 12)
	frames := [4][]byte{[]byte("torn"), bankFrame(t, old), bankFrame(t, old), nil}
	got, err := Select(3, frames)
	if got != (Selection{}) || err != ErrNoBank {
		t.Fatalf("cross-bank votes formed bank=(%+v,%v)", got, err)
	}
}

func TestBankErrorOrderAndConflict(t *testing.T) {
	old := bankRecord(3, 4, 12)
	newer := bankRecord(3, 5, 19)
	cases := []struct {
		name   string
		epoch  uint64
		frames [4][]byte
		err    error
	}{
		{"zero request epoch", 0, [4][]byte{}, ErrEpoch},
		{"portable request ceiling", 9_007_199_254_740_992, [4][]byte{}, ErrEpoch},
		{"valid foreign epoch", 3, [4][]byte{nil, bankFrame(t, bankRecord(2, 1, 0))}, ErrEpochMismatch},
		{"no complete bank", 3, [4][]byte{bankFrame(t, old), nil, bankFrame(t, newer), nil}, ErrNoBank},
		{"equal generation disagreement", 3, [4][]byte{bankFrame(t, old), bankFrame(t, old), bankFrame(t, bankRecord(3, 4, 13)), bankFrame(t, bankRecord(3, 4, 13))}, ErrConflict},
		{"single-copy equal generation disagreement", 3, [4][]byte{bankFrame(t, old), bankFrame(t, old), bankFrame(t, bankRecord(3, 4, 13)), nil}, ErrConflict},
		{"generation gap", 3, [4][]byte{bankFrame(t, old), bankFrame(t, old), bankFrame(t, bankRecord(3, 6, 30)), bankFrame(t, bankRecord(3, 6, 30))}, ErrConflict},
		{"rank reversal", 3, [4][]byte{bankFrame(t, old), bankFrame(t, old), bankFrame(t, bankRecord(3, 5, 11)), bankFrame(t, bankRecord(3, 5, 11))}, ErrConflict},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			before := cloneFrames(test.frames)
			got, err := Select(test.epoch, test.frames)
			if got != (Selection{}) || !errors.Is(err, test.err) {
				t.Fatalf("Select=(%+v,%v), want zero and %v", got, err, test.err)
			}
			for i := range test.frames {
				if !bytes.Equal(test.frames[i], before[i]) {
					t.Fatalf("input frame %d changed", i)
				}
			}
		})
	}
}

func TestPortableEpochAndGenerationCeilings(t *testing.T) {
	const maxPortable = uint64(9_007_199_254_740_991)
	maximum := bankRecord(maxPortable, maxPortable, maxPortable)
	frame := bankFrame(t, maximum)
	frames := [4][]byte{frame, bytes.Clone(frame), bytes.Clone(frame), bytes.Clone(frame)}
	got, err := Select(maxPortable, frames)
	want := Selection{Record: maximum, Bank: 0, Matching: [4]bool{true, true, true, true}}
	if err != nil || got != want {
		t.Fatalf("portable maximum=(%+v,%v), want %+v", got, err, want)
	}
	first := bankRecord(1, 1, 0)
	firstFrame := bankFrame(t, first)
	got, err = Select(1, [4][]byte{firstFrame, bytes.Clone(firstFrame), nil, nil})
	if err != nil || got != (Selection{Record: first, Bank: 0, Matching: [4]bool{true, true, false, false}}) {
		t.Fatalf("generation-one boundary=(%+v,%v)", got, err)
	}
}

func TestOrderedBankReplacementRetainsDurableFrontier(t *testing.T) {
	old := bankRecord(3, 4, 12)
	newer := bankRecord(3, 5, 19)
	for _, order := range [][2]int{{0, 1}, {1, 0}} {
		frames := [4][]byte{bankFrame(t, old), bankFrame(t, old), bankFrame(t, old), bankFrame(t, old)}
		for _, bank := range order {
			first := bank * 2
			for _, slot := range []int{first, first + 1} {
				frames[slot] = []byte("torn")
				got, err := Select(3, frames)
				want := expectedCut(frames, old, newer)
				if err != nil || got != want {
					t.Fatalf("order %v slot %d torn update=(%+v,%v), want %+v", order, slot, got, err, want)
				}
				frames[slot] = bankFrame(t, newer)
				got, err = Select(3, frames)
				want = expectedCut(frames, old, newer)
				if err != nil || got != want {
					t.Fatalf("order %v slot %d completed update=(%+v,%v), want %+v", order, slot, got, err, want)
				}
			}
		}
		got, err := Select(3, frames)
		if err != nil || got.Record != newer || got.Bank != 0 {
			t.Fatalf("order %v complete banks=(%+v,%v)", order, got, err)
		}
	}
}

func expectedCut(frames [4][]byte, old, newer storagewalfrontierrecord.Record) Selection {
	oldFrame, _ := storagewalfrontierrecord.Encode(old)
	newFrame, _ := storagewalfrontierrecord.Encode(newer)
	bank0Old := bytes.Equal(frames[0], oldFrame) && bytes.Equal(frames[1], oldFrame)
	bank1Old := bytes.Equal(frames[2], oldFrame) && bytes.Equal(frames[3], oldFrame)
	bank0New := bytes.Equal(frames[0], newFrame) && bytes.Equal(frames[1], newFrame)
	bank1New := bytes.Equal(frames[2], newFrame) && bytes.Equal(frames[3], newFrame)
	selected, bank := old, 0
	if bank0New || bank1New {
		selected, bank = newer, 1
		if bank0New {
			bank = 0
		}
	} else if !bank0Old && bank1Old {
		bank = 1
	}
	var matching [4]bool
	for i := range frames {
		matching[i] = bytes.Equal(frames[i], oldFrame) && selected == old || bytes.Equal(frames[i], newFrame) && selected == newer
	}
	return Selection{Record: selected, Bank: bank, Matching: matching}
}

func cloneFrames(source [4][]byte) [4][]byte {
	var result [4][]byte
	for i := range source {
		result[i] = bytes.Clone(source[i])
	}
	return result
}

func FuzzBankSelection(f *testing.F) {
	old := bankRecord(3, 4, 12)
	newer := bankRecord(3, 5, 19)
	f.Add(uint64(3), bankFrame(f, old), bankFrame(f, old), bankFrame(f, newer), bankFrame(f, newer))
	f.Add(uint64(3), bankFrame(f, old), []byte("torn"), bankFrame(f, old), bankFrame(f, old))
	f.Add(uint64(3), []byte{}, []byte{}, []byte{}, []byte{})
	f.Fuzz(func(t *testing.T, epoch uint64, a, b, c, d []byte) {
		frames := [4][]byte{a, b, c, d}
		for _, frame := range frames {
			if len(frame) > 64 {
				t.Skip()
			}
		}
		before := cloneFrames(frames)
		got, err := Select(epoch, frames)
		want, wantErr := modelSelect(epoch, frames)
		if got != want || !sameError(err, wantErr) {
			t.Fatalf("Select=(%+v,%v), model=(%+v,%v)", got, err, want, wantErr)
		}
		for i := range frames {
			if !bytes.Equal(frames[i], before[i]) {
				t.Fatalf("input frame %d changed", i)
			}
		}
	})
}

func modelSelect(epoch uint64, frames [4][]byte) (Selection, error) {
	if epoch == 0 || epoch > 9_007_199_254_740_991 {
		return Selection{}, ErrEpoch
	}
	var decoded [4]storagewalfrontierrecord.Record
	var valid [4]bool
	for i, frame := range frames {
		record, err := storagewalfrontierrecord.Decode(frame)
		if err != nil {
			continue
		}
		if record.Epoch != epoch {
			return Selection{}, ErrEpochMismatch
		}
		decoded[i], valid[i] = record, true
	}
	var banks [2]storagewalfrontierrecord.Record
	var agrees [2]bool
	for bank := 0; bank < 2; bank++ {
		first := bank * 2
		if valid[first] && valid[first+1] && decoded[first] == decoded[first+1] {
			banks[bank], agrees[bank] = decoded[first], true
		}
	}
	if !agrees[0] && !agrees[1] {
		return Selection{}, ErrNoBank
	}
	choice := 0
	if !agrees[0] {
		choice = 1
	} else if agrees[1] && banks[0] != banks[1] {
		if banks[0].Generation == banks[1].Generation {
			return Selection{}, ErrConflict
		}
		if banks[1].Generation > banks[0].Generation {
			choice = 1
		}
	}
	selected := banks[choice]
	result := Selection{Record: selected, Bank: choice}
	for i, record := range decoded {
		if !valid[i] {
			continue
		}
		if record == selected {
			result.Matching[i] = true
			continue
		}
		if !modelAdjacent(selected, record) {
			return Selection{}, ErrConflict
		}
	}
	return result, nil
}

func modelAdjacent(selected, other storagewalfrontierrecord.Record) bool {
	if selected.Generation > other.Generation {
		return selected.Generation-other.Generation == 1 && other.LastCommitLSN < selected.LastCommitLSN
	}
	if selected.Generation < other.Generation {
		return other.Generation-selected.Generation == 1 && other.LastCommitLSN > selected.LastCommitLSN
	}
	return false
}

func sameError(got, want error) bool {
	return got == want
}
