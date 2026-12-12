package storagewalredoplan

import (
	"errors"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
)

func assertPositionRefusal(t *testing.T, records []storagewalrecord.Record, index int, cause error) {
	t.Helper()
	plan, err := PlanWithPosition(planLayout, records)
	if plan != nil || err == nil {
		t.Fatalf("PlanWithPosition=(%+v,%v), want nil record refusal", plan, err)
	}
	var positioned RecordError
	if !errors.As(err, &positioned) || positioned.Index != index || positioned.Cause != cause || !errors.Is(err, cause) {
		t.Fatalf("positioned error=%#v, want index %d cause %v", err, index, cause)
	}
}

func TestPlanWithPositionReturnsFirstRefusalAndExactCause(t *testing.T) {
	cases := []struct {
		name    string
		records []storagewalrecord.Record
		index   int
		cause   error
	}{
		{"duplicate begin", []storagewalrecord.Record{begin(1, 7), begin(2, 8), begin(3, 7), commit(4, 8)}, 2, ErrTransactionExists},
		{"inactive write", []storagewalrecord.Record{begin(1, 7), write(2, 8, 0, 1, 2, 3, 4), commit(3, 7)}, 1, ErrTransactionInactive},
		{"out of range page", []storagewalrecord.Record{begin(1, 7), write(2, 7, -1, 1, 2, 3, 4), commit(3, 7)}, 1, storagepagelayout.ErrInvalidPage},
		{"wrong image width", []storagewalrecord.Record{begin(1, 7), write(2, 7, 0, 1, 2, 3), commit(3, 7)}, 1, ErrImageWidth},
		{"inactive commit", []storagewalrecord.Record{begin(1, 7), commit(2, 7), commit(3, 7)}, 2, ErrTransactionInactive},
		{"unknown kind", []storagewalrecord.Record{begin(1, 7), commit(2, 7), {Kind: 99, LSN: 3}, begin(4, 8)}, 2, ErrRecordKind},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) { assertPositionRefusal(t, test.records, test.index, test.cause) })
	}
}

func TestPlanPositionRollsBackPriorCommittedWrites(t *testing.T) {
	input := []storagewalrecord.Record{
		begin(1, 10), write(2, 10, 0, 1, 2, 3, 4), commit(3, 10),
		begin(4, 20), write(5, 20, 1, 5, 6, 7, 8),
		write(6, 20, 2, 9, 10, 11), commit(7, 20),
	}
	assertPositionRefusal(t, input, 5, ErrImageWidth)
	plan, err := Plan(planLayout, input)
	if plan != nil || err != ErrImageWidth {
		t.Fatalf("legacy Plan=(%+v,%v), want exact lower ErrImageWidth", plan, err)
	}
}

func TestPlanKeepsExactLegacyCause(t *testing.T) {
	input := []storagewalrecord.Record{begin(1, 4), write(2, 4, -1, 1, 2, 3, 4)}
	legacy, legacyErr := Plan(planLayout, input)
	positionedPlan, positionErr := PlanWithPosition(planLayout, input)
	if legacy != nil || positionedPlan != nil || legacyErr != storagepagelayout.ErrInvalidPage {
		t.Fatalf("legacy=(%v,%v) positioned=(%v,%v)", legacy, legacyErr, positionedPlan, positionErr)
	}
	var positioned RecordError
	if !errors.As(positionErr, &positioned) || positioned.Index != 1 || positioned.Cause != legacyErr || !errors.Is(positionErr, legacyErr) {
		t.Fatalf("position=%#v legacy=%v", positionErr, legacyErr)
	}
	if _, ok := positionErr.(RecordError); !ok {
		t.Fatalf("PlanWithPosition error is %T; want RecordError value", positionErr)
	}
}

func TestPlanWithPositionLayoutRefusalIsUnwrapped(t *testing.T) {
	bad := storagepagelayout.Layout{Geometry: blockdevicecontract.Geometry{}, FirstBlock: -1}
	for _, call := range []struct {
		name string
		fn   func() ([]RedoWrite, error)
	}{
		{"legacy", func() ([]RedoWrite, error) { return Plan(bad, []storagewalrecord.Record{{Kind: 99}}) }},
		{"positioned", func() ([]RedoWrite, error) { return PlanWithPosition(bad, []storagewalrecord.Record{{Kind: 99}}) }},
	} {
		t.Run(call.name, func(t *testing.T) {
			plan, err := call.fn()
			if plan != nil || err != blockdevicecontract.ErrInvalidGeometry {
				t.Fatalf("got=(%v,%v)", plan, err)
			}
		})
	}
}

func TestPlanWithPositionParityAndDetachedReceipts(t *testing.T) {
	input := []storagewalrecord.Record{
		begin(1, 10), begin(2, 20), write(3, 10, 1, 1, 2, 3, 4),
		write(4, 20, 2, 5, 6, 7, 8), commit(5, 10), commit(6, 20),
	}
	legacy, legacyErr := Plan(planLayout, input)
	positioned, positionErr := PlanWithPosition(planLayout, input)
	if legacyErr != nil || positionErr != nil || !samePlan(legacy, positioned) {
		t.Fatalf("Plan=(%+v,%v) PlanWithPosition=(%+v,%v)", legacy, legacyErr, positioned, positionErr)
	}
	positioned[0].Record.Image[0] = 99
	if input[2].Image[0] != 1 || legacy[0].Record.Image[0] != 1 {
		t.Fatal("positioned plan aliases caller or legacy plan")
	}
	for _, records := range [][]storagewalrecord.Record{nil, {begin(1, 5)}, {begin(1, 5), commit(2, 5)}} {
		old, oldErr := Plan(planLayout, records)
		got, gotErr := PlanWithPosition(planLayout, records)
		if oldErr != nil || gotErr != nil || old != nil || got != nil {
			t.Fatalf("empty-prefix parity=(%+v,%v)/(%+v,%v)", old, oldErr, got, gotErr)
		}
	}
}

func TestPlanWithPositionMatchesIndependentFinitePrefixes(t *testing.T) {
	choices := [][]storagewalrecord.Record{
		{begin(1, 1)}, {begin(1, 2)},
		{write(1, 1, 0, 1, 2, 3, 4)}, {write(1, 2, 1, 5, 6, 7, 8)},
		{commit(1, 1)}, {commit(1, 2)}, {{Kind: 255, LSN: 1}},
		{write(1, 1, -1, 9)}, {write(1, 1, 1, 9)},
	}
	for code := 0; code < len(choices)*len(choices)*len(choices)*len(choices); code++ {
		value := code
		input := make([]storagewalrecord.Record, 4)
		for index := range input {
			choice := choices[value%len(choices)][0]
			value /= len(choices)
			choice.LSN = uint64(index + 1)
			input[index] = choice
		}
		want, wantErr := modelPlan(planLayout, input)
		wantIndex := -1
		for end := 1; end <= len(input); end++ {
			_, prefixErr := modelPlan(planLayout, input[:end])
			if prefixErr != nil {
				wantIndex, wantErr = end-1, prefixErr
				break
			}
		}
		got, err := PlanWithPosition(planLayout, input)
		if wantErr == nil {
			if err != nil || !samePlan(got, want) {
				t.Fatalf("history=%+v got=(%+v,%v), model=(%+v,nil)", input, got, err, want)
			}
			continue
		}
		var position RecordError
		if got != nil || !errors.As(err, &position) || position.Index != wantIndex || !errors.Is(err, wantErr) {
			t.Fatalf("history=%+v got=(%+v,%#v), want nil/index=%d/cause=%v", input, got, err, wantIndex, wantErr)
		}
	}
}

func FuzzPlanWithPositionHistory(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 4, 5, 6, 7, 8, 9})
	f.Add([]byte{0xff, 1, 1, 3, 0, 2, 2, 1, 5, 4, 4, 0})
	f.Add([]byte{2, 2, 0, 4, 4, 1, 0, 2, 1, 3, 5})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 64 {
			t.Skip()
		}
		records := make([]storagewalrecord.Record, len(input))
		for index, value := range input {
			lsn := uint64(index + 1)
			tx := uint64((value>>3)%4 + 1)
			switch value % 7 {
			case 0:
				records[index] = begin(lsn, tx)
			case 1:
				records[index] = commit(lsn, tx)
			case 2, 3, 4:
				records[index] = write(lsn, tx, int64((value>>5)%5)-1, value, value^0x5a, value+1, value-1)
			case 5:
				records[index] = storagewalrecord.Record{Kind: 255, LSN: lsn, TxID: tx}
			case 6:
				records[index] = write(lsn, tx, int64((value>>4)%4), value)
			}
		}
		want, wantErr := modelPlan(planLayout, records)
		got, err := PlanWithPosition(planLayout, records)
		if wantErr == nil {
			if err != nil || !samePlan(got, want) {
				t.Fatalf("history=%v got=(%+v,%v) want=(%+v,nil)", input, got, err, want)
			}
			return
		}
		wantIndex := -1
		for end := 1; end <= len(records); end++ {
			_, prefixErr := modelPlan(planLayout, records[:end])
			if prefixErr != nil {
				wantIndex = end - 1
				break
			}
		}
		var position RecordError
		if got != nil || !errors.As(err, &position) || position.Index != wantIndex || !errors.Is(err, wantErr) {
			t.Fatalf("history=%v got=(%+v,%#v) want index=%d cause=%v", input, got, err, wantIndex, wantErr)
		}
		legacy, legacyErr := Plan(planLayout, records)
		if legacy != nil || legacyErr != wantErr || position.Cause != legacyErr {
			t.Fatalf("legacy=(%+v,%v), positioned cause=%v, expected exact %v", legacy, legacyErr, position.Cause, wantErr)
		}
	})
}
