package storagewalfrontierquorum

import (
	"bytes"
	"encoding/binary"
	"testing"

	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
)

func modelCRC32C(data []byte) uint32 {
	crc := ^uint32(0)
	for _, b := range data {
		crc ^= uint32(b)
		for bit := 0; bit < 8; bit++ {
			mask := uint32(0) - (crc & 1)
			crc = (crc >> 1) ^ (0x82f63b78 & mask)
		}
	}
	return ^crc
}

func modelFrame(record storagewalfrontierrecord.Record) []byte {
	payload := make([]byte, 32)
	copy(payload[:4], "DBWF")
	payload[4] = 1
	binary.LittleEndian.PutUint64(payload[8:16], record.Epoch)
	binary.LittleEndian.PutUint64(payload[16:24], record.Generation)
	binary.LittleEndian.PutUint64(payload[24:32], record.LastCommitLSN)
	frame := make([]byte, 48)
	copy(frame[:4], "DBRF")
	frame[4] = 1
	binary.LittleEndian.PutUint32(frame[8:12], uint32(len(payload)))
	copy(frame[12:44], payload)
	binary.LittleEndian.PutUint32(frame[44:], modelCRC32C(frame[:44]))
	return frame
}

func modelDecode(frame []byte) (storagewalfrontierrecord.Record, bool) {
	if len(frame) != 48 || string(frame[:4]) != "DBRF" || frame[4] != 1 || frame[5] != 0 || frame[6] != 0 || frame[7] != 0 || binary.LittleEndian.Uint32(frame[8:12]) != 32 || binary.LittleEndian.Uint32(frame[44:]) != modelCRC32C(frame[:44]) {
		return storagewalfrontierrecord.Record{}, false
	}
	p := frame[12:44]
	if string(p[:4]) != "DBWF" || p[4] != 1 || p[5] != 0 || p[6] != 0 || p[7] != 0 {
		return storagewalfrontierrecord.Record{}, false
	}
	r := storagewalfrontierrecord.Record{Epoch: binary.LittleEndian.Uint64(p[8:16]), Generation: binary.LittleEndian.Uint64(p[16:24]), LastCommitLSN: binary.LittleEndian.Uint64(p[24:32])}
	if r.Epoch == 0 || r.Epoch > 9_007_199_254_740_991 || r.Generation == 0 || r.Generation > 9_007_199_254_740_991 {
		return storagewalfrontierrecord.Record{}, false
	}
	if (r.Generation == 1 && r.LastCommitLSN != 0) || (r.Generation > 1 && (r.LastCommitLSN < 2 || r.LastCommitLSN > 9_007_199_254_740_991)) {
		return storagewalfrontierrecord.Record{}, false
	}
	return r, true
}

func modelSelect(epoch uint64, frames [3][]byte) (Selection, error) {
	if epoch == 0 || epoch > 9_007_199_254_740_991 {
		return Selection{}, ErrEpoch
	}
	var records [3]storagewalfrontierrecord.Record
	var valid [3]bool
	for i := range frames {
		r, ok := modelDecode(frames[i])
		if !ok {
			continue
		}
		if r.Epoch != epoch {
			return Selection{}, ErrEpochMismatch
		}
		records[i], valid[i] = r, true
	}
	var chosen storagewalfrontierrecord.Record
	found := false
	for i := 0; i < 3; i++ {
		if !valid[i] {
			continue
		}
		count := 0
		for j := 0; j < 3; j++ {
			if valid[j] && records[j] == records[i] {
				count++
			}
		}
		if count >= 2 {
			chosen, found = records[i], true
			break
		}
	}
	if !found {
		return Selection{}, ErrNoQuorum
	}
	out := Selection{Record: chosen}
	for i := 0; i < 3; i++ {
		if !valid[i] {
			continue
		}
		if records[i] == chosen {
			out.Matching[i] = true
			continue
		}
		other := records[i]
		ordered := false
		if other.Generation < chosen.Generation {
			ordered = chosen.Generation-other.Generation == 1 && other.LastCommitLSN < chosen.LastCommitLSN
		} else if other.Generation > chosen.Generation {
			ordered = other.Generation-chosen.Generation == 1 && other.LastCommitLSN > chosen.LastCommitLSN
		}
		if !ordered {
			return Selection{}, ErrConflict
		}
	}
	return out, nil
}

func assertMatchesModel(t *testing.T, epoch uint64, frames [3][]byte) {
	t.Helper()
	before := [3][]byte{bytes.Clone(frames[0]), bytes.Clone(frames[1]), bytes.Clone(frames[2])}
	want, wantErr := modelSelect(epoch, frames)
	got, gotErr := Select(epoch, frames)
	if gotErr != wantErr || got != want {
		t.Fatalf("Select(%d)=(%+v,%v), model=(%+v,%v)", epoch, got, gotErr, want, wantErr)
	}
	for i := range frames {
		if !bytes.Equal(frames[i], before[i]) {
			t.Fatalf("Select mutated frame %d", i)
		}
	}
	if gotErr != nil && got != (Selection{}) {
		t.Fatalf("refusal returned nonzero selection: %+v %v", got, gotErr)
	}
}

func frame(t *testing.T, record storagewalfrontierrecord.Record) []byte {
	t.Helper()
	result, err := storagewalfrontierrecord.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	return result
}

func TestVoteMaskAndPositionPermutations(t *testing.T) {
	old := storagewalfrontierrecord.Record{Epoch: 7, Generation: 4, LastCommitLSN: 12}
	newer := storagewalfrontierrecord.Record{Epoch: 7, Generation: 5, LastCommitLSN: 18}
	bad := []byte("corrupt")
	cases := []struct {
		frames [3][]byte
		record storagewalfrontierrecord.Record
		mask   [3]bool
	}{
		{[3][]byte{frame(t, old), frame(t, old), frame(t, old)}, old, [3]bool{true, true, true}},
		{[3][]byte{frame(t, newer), frame(t, old), frame(t, newer)}, newer, [3]bool{true, false, true}},
		{[3][]byte{frame(t, old), frame(t, old), frame(t, newer)}, old, [3]bool{true, true, false}},
		{[3][]byte{frame(t, old), bad, frame(t, old)}, old, [3]bool{true, false, true}},
		{[3][]byte{bad, frame(t, newer), frame(t, newer)}, newer, [3]bool{false, true, true}},
	}
	for i, tc := range cases {
		t.Run(string(rune('a'+i)), func(t *testing.T) {
			got, err := Select(7, tc.frames)
			if err != nil || got.Record != tc.record || got.Matching != tc.mask {
				t.Fatalf("selection=(%+v,%v), want %+v %v", got, err, tc.record, tc.mask)
			}
			assertMatchesModel(t, 7, tc.frames)
		})
	}
	// A durable quorum on the new frontier wins even if the caller did not
	// observe acknowledgement; replacing one copy cannot make rank retreat.
	// The three publication cut positions are old/old/old, new/old/old,
	// new/new/old, and finally new/new/new. The first two votes decide.
	cutCases := []struct {
		frames [3][]byte
		want   storagewalfrontierrecord.Record
	}{
		{[3][]byte{frame(t, old), frame(t, old), frame(t, old)}, old},
		{[3][]byte{frame(t, newer), frame(t, old), frame(t, old)}, old},
		{[3][]byte{frame(t, newer), frame(t, newer), frame(t, old)}, newer},
		{[3][]byte{frame(t, newer), frame(t, newer), frame(t, newer)}, newer},
	}
	for i, tc := range cutCases {
		t.Run("publication-cut-"+string(rune('0'+i)), func(t *testing.T) {
			got, err := Select(7, tc.frames)
			if err != nil || got.Record != tc.want {
				t.Fatalf("cut selected (%+v,%v), want %+v", got, err, tc.want)
			}
			assertMatchesModel(t, 7, tc.frames)
		})
	}
	for _, order := range [][3]int{{0, 1, 2}, {0, 2, 1}, {1, 0, 2}, {1, 2, 0}, {2, 0, 1}, {2, 1, 0}} {
		frames := [3][]byte{nil, nil, nil}
		frames[order[0]] = frame(t, newer)
		frames[order[1]] = frame(t, newer)
		frames[order[2]] = frame(t, old)
		got, err := Select(7, frames)
		if err != nil || got.Record != newer {
			t.Fatalf("permutation %v selected (%+v,%v)", order, got, err)
		}
		assertMatchesModel(t, 7, frames)
	}
}

func TestSingleCopyByteCorruptionIsNonvote(t *testing.T) {
	record := storagewalfrontierrecord.Record{Epoch: 3, Generation: 8, LastCommitLSN: 29}
	good := modelFrame(record)
	for offset := range good {
		frames := [3][]byte{bytes.Clone(good), bytes.Clone(good), bytes.Clone(good)}
		frames[2][offset] ^= 1
		got, err := Select(3, frames)
		if err != nil || got.Record != record || got.Matching != ([3]bool{true, true, false}) {
			t.Fatalf("byte %d selection=(%+v,%v)", offset, got, err)
		}
		assertMatchesModel(t, 3, frames)
	}
}

func TestSelectRequiresTwoVotes(t *testing.T) {
	frames := [3][]byte{frame(t, storagewalfrontierrecord.Record{Epoch: 1, Generation: 2, LastCommitLSN: 3}), nil, nil}
	got, err := Select(1, frames)
	if err != ErrNoQuorum || got != (Selection{}) {
		t.Fatalf("single vote=(%+v,%v), want zero and ErrNoQuorum", got, err)
	}
	assertMatchesModel(t, 1, frames)
}

func TestSelectRequiresMonotoneRank(t *testing.T) {
	base := storagewalfrontierrecord.Record{Epoch: 1, Generation: 4, LastCommitLSN: 12}
	minorities := []storagewalfrontierrecord.Record{
		{Epoch: 1, Generation: 3, LastCommitLSN: 12}, // rank did not retreat
		{Epoch: 1, Generation: 5, LastCommitLSN: 12}, // rank did not advance
		{Epoch: 1, Generation: 3, LastCommitLSN: 13}, // rank reversal
		{Epoch: 1, Generation: 2, LastCommitLSN: 4},  // generation gap
		{Epoch: 1, Generation: 4, LastCommitLSN: 11}, // same-generation disagreement
	}
	for i, minority := range minorities {
		frames := [3][]byte{frame(t, base), frame(t, base), frame(t, minority)}
		t.Run(string(rune('a'+i)), func(t *testing.T) {
			got, err := Select(1, frames)
			if err != ErrConflict || got != (Selection{}) {
				t.Fatalf("nonmonotone minority=(%+v,%v)", got, err)
			}
			assertMatchesModel(t, 1, frames)
		})
	}
}

func TestEpochAndNoQuorumPrecedence(t *testing.T) {
	valid := frame(t, storagewalfrontierrecord.Record{Epoch: 2, Generation: 1})
	badCRC := bytes.Clone(valid)
	badCRC[47] ^= 1
	for _, tc := range []struct {
		name   string
		epoch  uint64
		frames [3][]byte
		want   error
	}{
		{"zero-request-epoch", 0, [3][]byte{valid, valid, valid}, ErrEpoch},
		{"request-overflow", 9_007_199_254_740_992, [3][]byte{valid, valid, valid}, ErrEpoch},
		{"valid-other-epoch", 1, [3][]byte{valid, badCRC, nil}, ErrEpochMismatch},
		{"two-damaged", 2, [3][]byte{badCRC, nil, valid}, ErrNoQuorum},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Select(tc.epoch, tc.frames)
			if err != tc.want || got != (Selection{}) {
				t.Fatalf("selection=(%+v,%v), want zero and %v", got, err, tc.want)
			}
			assertMatchesModel(t, tc.epoch, tc.frames)
		})
	}
}

func TestBoundedOrderedPublicationHistories(t *testing.T) {
	b := []storagewalfrontierrecord.Record{
		{Epoch: 1, Generation: 1},
		{Epoch: 1, Generation: 2, LastCommitLSN: 2},
		{Epoch: 1, Generation: 3, LastCommitLSN: 5},
		{Epoch: 1, Generation: 4, LastCommitLSN: 9},
	}
	frames := make([][]byte, len(b)+2)
	frames[0] = nil
	for i := range b {
		frames[i+1] = modelFrame(b[i])
	}
	frames[len(frames)-1] = []byte{0, 1, 2}
	checks := 0
	for _, a := range frames {
		for _, c := range frames {
			for _, d := range frames {
				triplet := [3][]byte{a, c, d}
				assertMatchesModel(t, 1, triplet)
				checks++
			}
		}
	}
	if checks != len(frames)*len(frames)*len(frames) {
		t.Fatalf("modeled %d triplets", checks)
	}
}

func FuzzFrontierQuorum(f *testing.F) {
	old := storagewalfrontierrecord.Record{Epoch: 1, Generation: 4, LastCommitLSN: 12}
	newer := storagewalfrontierrecord.Record{Epoch: 1, Generation: 5, LastCommitLSN: 18}
	otherEpoch := storagewalfrontierrecord.Record{Epoch: 2, Generation: 1}
	for _, triplet := range [][3][]byte{
		{modelFrame(old), modelFrame(old), modelFrame(old)},
		{modelFrame(newer), modelFrame(old), modelFrame(newer)},
		{modelFrame(old), modelFrame(old), []byte("damaged")},
		{modelFrame(old), modelFrame(otherEpoch), modelFrame(old)},
		{nil, {}, make([]byte, 48)},
	} {
		f.Add(uint64(1), triplet[0], triplet[1], triplet[2])
	}
	f.Fuzz(func(t *testing.T, epoch uint64, a, b, c []byte) {
		if len(a) > 256 || len(b) > 256 || len(c) > 256 {
			t.Skip()
		}
		assertMatchesModel(t, epoch, [3][]byte{a, b, c})
	})
}
