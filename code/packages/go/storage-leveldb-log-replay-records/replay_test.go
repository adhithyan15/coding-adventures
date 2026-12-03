package storageleveldblogreplayrecords

import (
	"bytes"
	"errors"
	"testing"

	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogreassembly "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-reassembly"
)

func TestReplacementReportsAndCompletedStartOffsets(t *testing.T) {
	replayer, err := New(64)
	if err != nil {
		t.Fatal(err)
	}
	if outcome, err := replayer.Feed(10, fragment(storageleveldblogfragment.First, "old")); err != nil || outcome.Complete || outcome.Offset != 0 || outcome.Drop.Reason != NoDrop {
		t.Fatalf("first=(%+v,%v)", outcome, err)
	}
	outcome, err := replayer.Feed(40, fragment(storageleveldblogfragment.Full, "full"))
	if err != nil || !outcome.Complete || outcome.Offset != 40 || !bytes.Equal(outcome.Bytes, []byte("full")) || outcome.Drop != (Drop{Reason: PartialBeforeFull, Bytes: 3}) {
		t.Fatalf("full replacement=(%+v,%v)", outcome, err)
	}

	_, err = replayer.Feed(50, fragment(storageleveldblogfragment.First, "older"))
	if err != nil {
		t.Fatal(err)
	}
	outcome, err = replayer.Feed(70, fragment(storageleveldblogfragment.First, "new"))
	if err != nil || outcome.Complete || outcome.Drop != (Drop{Reason: PartialBeforeFirst, Bytes: 5}) {
		t.Fatalf("first replacement=(%+v,%v)", outcome, err)
	}
	outcome, err = replayer.Feed(90, fragment(storageleveldblogfragment.Last, " tail"))
	if err != nil || !outcome.Complete || outcome.Offset != 70 || !bytes.Equal(outcome.Bytes, []byte("new tail")) {
		t.Fatalf("completed replacement=(%+v,%v)", outcome, err)
	}
}

func TestEmptyFirstReplacementOrphansAndUnknownReset(t *testing.T) {
	replayer, _ := New(64)
	_, err := replayer.Feed(3, fragment(storageleveldblogfragment.First, ""))
	if err != nil {
		t.Fatal(err)
	}
	outcome, err := replayer.Feed(4, fragment(storageleveldblogfragment.Full, "ok"))
	if err != nil || !outcome.Complete || outcome.Drop != (Drop{}) || !bytes.Equal(outcome.Bytes, []byte("ok")) {
		t.Fatalf("empty FIRST replacement=(%+v,%v)", outcome, err)
	}
	_, err = replayer.Feed(6, fragment(storageleveldblogfragment.First, ""))
	if err != nil {
		t.Fatal(err)
	}
	outcome, err = replayer.Feed(7, fragment(storageleveldblogfragment.First, "next"))
	if err != nil || outcome.Drop != (Drop{}) {
		t.Fatalf("empty FIRST replaced by FIRST=(%+v,%v)", outcome, err)
	}
	outcome, err = replayer.Feed(8, fragment(storageleveldblogfragment.Last, " record"))
	if err != nil || !outcome.Complete || outcome.Offset != 7 || !bytes.Equal(outcome.Bytes, []byte("next record")) {
		t.Fatalf("replacement FIRST completion=(%+v,%v)", outcome, err)
	}
	for _, test := range []struct {
		typ  storageleveldblogfragment.Type
		want Drop
	}{
		{storageleveldblogfragment.Middle, Drop{Reason: OrphanMiddle, Bytes: 2}},
		{storageleveldblogfragment.Last, Drop{Reason: OrphanLast, Bytes: 2}},
	} {
		outcome, err = replayer.Feed(5, fragment(test.typ, "xy"))
		if err != nil || !equalOutcome(outcome, Outcome{Drop: test.want}) {
			t.Fatalf("orphan type %d=(%+v,%v)", test.typ, outcome, err)
		}
	}
	_, err = replayer.Feed(10, fragment(storageleveldblogfragment.First, "pending"))
	if err != nil {
		t.Fatal(err)
	}
	outcome, err = replayer.Feed(20, fragment(storageleveldblogfragment.Type(255), "raw"))
	if err != nil || !equalOutcome(outcome, Outcome{Drop: Drop{Reason: UnknownType, Bytes: 10}}) {
		t.Fatalf("unknown reset=(%+v,%v)", outcome, err)
	}
	outcome, err = replayer.Feed(30, fragment(storageleveldblogfragment.Last, "x"))
	if err != nil || outcome.Drop != (Drop{Reason: OrphanLast, Bytes: 1}) {
		t.Fatalf("post-reset last=(%+v,%v)", outcome, err)
	}
}

func TestBadPhysicalReportsEmptyAndNonemptyPendingAndEndIsSilent(t *testing.T) {
	replayer, _ := New(64)
	if drop := replayer.BadPhysical(); drop != (Drop{}) {
		t.Fatalf("idle bad physical drop=%+v", drop)
	}
	_, err := replayer.Feed(1, fragment(storageleveldblogfragment.First, ""))
	if err != nil {
		t.Fatal(err)
	}
	if drop := replayer.BadPhysical(); drop != (Drop{Reason: BadPhysicalRecord}) {
		t.Fatalf("empty bad physical drop=%+v", drop)
	}
	if outcome, err := replayer.Feed(2, fragment(storageleveldblogfragment.Last, "tail")); err != nil || outcome.Drop != (Drop{Reason: OrphanLast, Bytes: 4}) {
		t.Fatalf("after empty reset=(%+v,%v)", outcome, err)
	}
	_, err = replayer.Feed(4, fragment(storageleveldblogfragment.First, "discard"))
	if err != nil {
		t.Fatal(err)
	}
	if drop := replayer.BadPhysical(); drop != (Drop{Reason: BadPhysicalRecord, Bytes: 7}) {
		t.Fatalf("nonempty bad physical drop=%+v", drop)
	}
	_, err = replayer.Feed(8, fragment(storageleveldblogfragment.First, "eof"))
	if err != nil {
		t.Fatal(err)
	}
	replayer.End()
	if outcome, err := replayer.Feed(9, fragment(storageleveldblogfragment.Last, "x")); err != nil || outcome.Drop != (Drop{Reason: OrphanLast, Bytes: 1}) {
		t.Fatalf("after EOF reset=(%+v,%v)", outcome, err)
	}
}

func TestOversizeAndNegativeOffsetRefuseWithoutLeakingState(t *testing.T) {
	replayer, _ := New(3)
	_, err := replayer.Feed(11, fragment(storageleveldblogfragment.First, "ab"))
	if err != nil {
		t.Fatal(err)
	}
	if outcome, err := replayer.Feed(-1, fragment(storageleveldblogfragment.Last, "x")); !equalOutcome(outcome, Outcome{}) || err != ErrNegativeOffset {
		t.Fatalf("negative offset=(%+v,%v)", outcome, err)
	}
	outcome, err := replayer.Feed(12, fragment(storageleveldblogfragment.Last, "cd"))
	if !equalOutcome(outcome, Outcome{}) || err != storageleveldblogreassembly.ErrRecordTooLarge {
		t.Fatalf("oversize continuation=(%+v,%v)", outcome, err)
	}
	outcome, err = replayer.Feed(13, fragment(storageleveldblogfragment.Full, "new"))
	if err != nil || !outcome.Complete || outcome.Drop != (Drop{}) {
		t.Fatalf("state after continuation refusal=(%+v,%v)", outcome, err)
	}
	outcome, err = replayer.Feed(20, fragment(storageleveldblogfragment.Full, "four"))
	if !equalOutcome(outcome, Outcome{}) || err != storageleveldblogreassembly.ErrRecordTooLarge {
		t.Fatalf("oversize full=(%+v,%v)", outcome, err)
	}
	_, err = replayer.Feed(21, fragment(storageleveldblogfragment.First, "four"))
	if err != storageleveldblogreassembly.ErrRecordTooLarge {
		t.Fatalf("oversize first error=%v", err)
	}
	outcome, err = replayer.Feed(30, fragment(storageleveldblogfragment.Full, "new"))
	if err != nil || !outcome.Complete || outcome.Offset != 30 || !bytes.Equal(outcome.Bytes, []byte("new")) || outcome.Drop != (Drop{}) {
		t.Fatalf("state after refusal=(%+v,%v)", outcome, err)
	}
}

func TestOutputDetachesFromFragmentsAndFutureCalls(t *testing.T) {
	replayer, _ := New(64)
	payload := []byte("original")
	outcome, err := replayer.Feed(100, storageleveldblogfragment.Fragment{Type: storageleveldblogfragment.Full, Payload: payload})
	if err != nil || !outcome.Complete {
		t.Fatalf("full=(%+v,%v)", outcome, err)
	}
	payload[0] = 'X'
	outcome.Bytes[1] = 'Y'
	later, err := replayer.Feed(110, fragment(storageleveldblogfragment.Full, "later"))
	if err != nil || !later.Complete || !bytes.Equal(later.Bytes, []byte("later")) || !bytes.Equal(outcome.Bytes, []byte("oYiginal")) {
		t.Fatalf("detached outputs old=%q new=(%+v,%v)", outcome.Bytes, later, err)
	}
}

func TestNegativeLimitAndNilReceiver(t *testing.T) {
	state, err := New(-1)
	pendingBytes, pending := state.assembler.Pending()
	if err != storageleveldblogreassembly.ErrNegativeLimit || state.pendingStart != 0 || pendingBytes != 0 || pending {
		t.Fatalf("negative limit=(%+v,%v)", state, err)
	}
	var nilReplayer *Replayer
	if outcome, err := nilReplayer.Feed(-1, fragment(storageleveldblogfragment.Full, "x")); !equalOutcome(outcome, Outcome{}) || err != ErrNegativeOffset {
		t.Fatalf("nil negative precedence=(%+v,%v)", outcome, err)
	}
	if outcome, err := nilReplayer.Feed(0, fragment(storageleveldblogfragment.Full, "x")); !equalOutcome(outcome, Outcome{}) || err != ErrNilReplayer {
		t.Fatalf("nil receiver=(%+v,%v)", outcome, err)
	}
}

func FuzzReplayRecords(f *testing.F) {
	f.Add([]byte{1, 2, 3, 4}, []byte("abcd"), int32(4))
	f.Add([]byte{255, 1, 4, 2}, []byte("hello"), int32(8))
	f.Add([]byte{}, []byte{}, int32(0))
	f.Fuzz(func(t *testing.T, kinds, payload []byte, limit int32) {
		if len(kinds) > 512 || len(payload) > 4096 {
			t.Skip()
		}
		if limit < 0 {
			limit = 0
		}
		state, err := New(int(limit))
		if err != nil {
			t.Fatal(err)
		}
		for i, kind := range kinds {
			chunk := []byte(nil)
			if len(payload) != 0 {
				start := (i * 31) % len(payload)
				end := start + i%17
				if end > len(payload) {
					end = len(payload)
				}
				chunk = payload[start:end]
			}
			_, err := state.Feed(int64(i), storageleveldblogfragment.Fragment{Type: storageleveldblogfragment.Type(kind), Payload: chunk})
			if err != nil && !errors.Is(err, storageleveldblogreassembly.ErrRecordTooLarge) {
				t.Fatalf("Feed(%d) error=%v", i, err)
			}
		}
		state.End()
	})
}

func fragment(typ storageleveldblogfragment.Type, value string) storageleveldblogfragment.Fragment {
	return storageleveldblogfragment.Fragment{Type: typ, Payload: []byte(value)}
}

func equalOutcome(left, right Outcome) bool {
	return left.Offset == right.Offset && left.Complete == right.Complete && left.Drop == right.Drop && bytes.Equal(left.Bytes, right.Bytes)
}
