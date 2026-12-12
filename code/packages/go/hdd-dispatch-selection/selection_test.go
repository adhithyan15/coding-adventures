package hdddispatchselection

import (
	"errors"
	"fmt"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddgeometry "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry"
	hddseektiming "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-seek-timing"
)

const (
	oracleMaxTick       uint64 = 9_007_199_254_740_991
	oracleMaxBlockCount int64  = 9_007_199_254_740_991
)

type modelChoice struct {
	decision Decision
	err      error
}

func TestExhaustiveSelectionAgainstIndependentTimingModel(t *testing.T) {
	geometry := hddgeometry.Geometry{Cylinders: 2, Surfaces: 1, SectorsPerTrack: 4}
	for head := int64(0); head < geometry.Cylinders; head++ {
		for tick := uint64(0); tick < 8; tick++ {
			for count := 1; count <= 3; count++ {
				blocks := make([]int64, count)
				var enumerate func(int)
				enumerate = func(index int) {
					if index == count {
						for _, policy := range []Policy{FIFO, ShortestService} {
							compareOracle(t, geometry, hddseektiming.State{HeadCylinder: head, Tick: tick}, policy, blocks)
						}
						return
					}
					for block := int64(0); block < geometry.Cylinders*geometry.SectorsPerTrack; block++ {
						blocks[index] = block
						enumerate(index + 1)
					}
				}
				enumerate(0)
			}
		}
	}
}

func TestValidationOrderAndTypedCandidateError(t *testing.T) {
	invalidGeometry := hddgeometry.Geometry{}
	if decision, err := Choose(invalidGeometry, hddseektiming.State{}, Policy(99), nil); err != ErrPolicy || decision != (Decision{}) {
		t.Fatalf("unknown policy precedence=(%+v,%v)", decision, err)
	}
	if decision, err := Choose(invalidGeometry, hddseektiming.State{}, FIFO, nil); err != ErrPending || decision != (Decision{}) {
		t.Fatalf("pending count precedence=(%+v,%v)", decision, err)
	}
	if decision, err := Choose(invalidGeometry, hddseektiming.State{}, FIFO, []int64{-1}); err != blockdevicecontract.ErrInvalidGeometry || decision != (Decision{}) {
		t.Fatalf("geometry admission=(%+v,%v)", decision, err)
	}
	geometry := hddgeometry.Geometry{Cylinders: 2, Surfaces: 1, SectorsPerTrack: 4}
	blocks := []int64{0, -1, 8}
	before := append([]int64(nil), blocks...)
	decision, err := Choose(geometry, hddseektiming.State{}, FIFO, blocks)
	var candidate *CandidateError
	if decision != (Decision{}) || !errors.As(err, &candidate) || candidate.Index != 1 || candidate.Cause != blockdevicecontract.ErrInvalidBlock || !errors.Is(err, blockdevicecontract.ErrInvalidBlock) {
		t.Fatalf("candidate refusal=(%+v,%#v), want index1 exact invalid-block cause", decision, err)
	}
	if !reflect.DeepEqual(blocks, before) {
		t.Fatal("Choose mutated the pending input slice")
	}
	if decision, err := Choose(geometry, hddseektiming.State{HeadCylinder: -1}, FIFO, []int64{0, 8}); decision != (Decision{}) {
		t.Fatalf("candidate preflight did not return zero decision: %+v", decision)
	} else {
		var later *CandidateError
		if !errors.As(err, &later) || later.Index != 1 || later.Cause != blockdevicecontract.ErrInvalidBlock {
			t.Fatalf("candidate preflight should precede timing, got %v", err)
		}
	}
}

func TestPendingCountLimits(t *testing.T) {
	geometry := hddgeometry.Geometry{Cylinders: 1, Surfaces: 1, SectorsPerTrack: 8}
	blocks := make([]int64, 64)
	decision, err := Choose(geometry, hddseektiming.State{HeadCylinder: 0}, FIFO, blocks)
	if err != nil || decision.Index != 0 || decision.Block != 0 {
		t.Fatalf("maximum pending count refused: %+v %v", decision, err)
	}
	blocks = append(blocks, 0)
	if decision, err := Choose(geometry, hddseektiming.State{HeadCylinder: 0}, FIFO, blocks); err != ErrPending || decision != (Decision{}) {
		t.Fatalf("over-capacity pending set=(%+v,%v)", decision, err)
	}
}

func TestFIFOReturnsExactFirstTimingAndError(t *testing.T) {
	geometry := hddgeometry.Geometry{Cylinders: 2, Surfaces: 1, SectorsPerTrack: 4}
	state := hddseektiming.State{HeadCylinder: 0, Tick: 3}
	blocks := []int64{1, 4, 0}
	wantTiming, err := hddseektiming.Plan(geometry, state, blocks[0])
	if err != nil {
		t.Fatal(err)
	}
	want := Decision{Index: 0, Block: blocks[0], Timing: wantTiming}
	got, err := Choose(geometry, state, FIFO, blocks)
	if err != nil || got != want {
		t.Fatalf("FIFO=(%+v,%v), want %+v", got, err, want)
	}
	got, err = Choose(geometry, hddseektiming.State{HeadCylinder: -1}, FIFO, blocks)
	if err != hddseektiming.ErrHeadCylinder || got != (Decision{}) {
		t.Fatalf("FIFO head refusal=(%+v,%v)", got, err)
	}
}

func TestShortestUsesFullRotationalCostAndStableTies(t *testing.T) {
	geometry := hddgeometry.Geometry{Cylinders: 2, Surfaces: 1, SectorsPerTrack: 8}
	blocks := []int64{7, 11}
	decision, err := Choose(geometry, hddseektiming.State{HeadCylinder: 0, Tick: 0}, ShortestService, blocks)
	if err != nil || decision.Index != 1 || decision.Block != 11 || decision.Timing.TotalTicks != 4 {
		t.Fatalf("full-service choice=(%+v,%v), want block 11 after 4 ticks", decision, err)
	}
	geometry = hddgeometry.Geometry{Cylinders: 2, Surfaces: 1, SectorsPerTrack: 4}
	decision, err = Choose(geometry, hddseektiming.State{HeadCylinder: 0}, ShortestService, []int64{0, 0, 0})
	if err != nil || decision.Index != 0 || decision.Block != 0 {
		t.Fatalf("equal-cost tie chose newest request: %+v %v", decision, err)
	}
}

func TestShortestSkipsOnlyOverflowAndReportsNoneFeasible(t *testing.T) {
	geometry := hddgeometry.Geometry{Cylinders: 2, Surfaces: 1, SectorsPerTrack: 8}
	state := hddseektiming.State{HeadCylinder: 0, Tick: oracleMaxTick - 1}
	blocks := []int64{7, 6}
	decision, err := Choose(geometry, state, ShortestService, blocks)
	if err != nil || decision.Index != 1 || decision.Block != 6 || decision.Timing.End.Tick != oracleMaxTick {
		t.Fatalf("mixed feasible/infeasible selection=(%+v,%v)", decision, err)
	}
	decision, err = Choose(geometry, hddseektiming.State{HeadCylinder: 0, Tick: oracleMaxTick}, ShortestService, []int64{0, 7})
	if err != ErrClockOverflow || decision != (Decision{}) {
		t.Fatalf("no-feasible refusal=(%+v,%v)", decision, err)
	}
	decision, err = Choose(geometry, hddseektiming.State{HeadCylinder: -1}, ShortestService, []int64{0, 1})
	if err != hddseektiming.ErrHeadCylinder || decision != (Decision{}) {
		t.Fatalf("non-clock timing error must pass through=(%+v,%v)", decision, err)
	}
}

func compareOracle(t *testing.T, geometry hddgeometry.Geometry, current hddseektiming.State, policy Policy, blocks []int64) {
	t.Helper()
	input := append([]int64(nil), blocks...)
	want := oracleChoose(geometry, current, policy, blocks)
	got, err := Choose(geometry, current, policy, blocks)
	if !reflect.DeepEqual(blocks, input) {
		t.Fatalf("Choose mutated blocks %v", input)
	}
	if want.err == nil {
		if err != nil || got != want.decision {
			t.Fatalf("Choose(%v,%+v,%d)=(%+v,%v), oracle=%+v", blocks, current, policy, got, err, want)
		}
		return
	}
	var wantCandidate *CandidateError
	var gotCandidate *CandidateError
	if errors.As(want.err, &wantCandidate) {
		if got != (Decision{}) || !errors.As(err, &gotCandidate) || gotCandidate.Index != wantCandidate.Index || gotCandidate.Cause != wantCandidate.Cause {
			t.Fatalf("candidate error mismatch: got=%#v want=%#v", gotCandidate, wantCandidate)
		}
		return
	}
	if got != (Decision{}) || !errors.Is(err, want.err) {
		t.Fatalf("Choose(%v,%+v,%d) refusal=(%+v,%v), oracle=%v", blocks, current, policy, got, err, want.err)
	}
	if errors.As(err, &gotCandidate) {
		t.Fatalf("unexpected CandidateError: %#v", gotCandidate)
	}
}

func oracleChoose(geometry hddgeometry.Geometry, current hddseektiming.State, policy Policy, blocks []int64) modelChoice {
	if policy != FIFO && policy != ShortestService {
		return modelChoice{err: ErrPolicy}
	}
	if len(blocks) == 0 || len(blocks) > 64 {
		return modelChoice{err: ErrPending}
	}
	count, ok := oracleBlockCount(geometry)
	if !ok {
		return modelChoice{err: blockdevicecontract.ErrInvalidGeometry}
	}
	for index, block := range blocks {
		if block < 0 || block >= count {
			return modelChoice{err: &CandidateError{Index: index, Cause: blockdevicecontract.ErrInvalidBlock}}
		}
	}
	if policy == FIFO {
		plan, err := oraclePlan(geometry, current, blocks[0])
		if err != nil {
			return modelChoice{err: err}
		}
		return modelChoice{decision: Decision{Index: 0, Block: blocks[0], Timing: plan}}
	}
	var selected Decision
	found := false
	for index, block := range blocks {
		plan, err := oraclePlan(geometry, current, block)
		if err == hddseektiming.ErrClockOverflow {
			continue
		}
		if err != nil {
			return modelChoice{err: err}
		}
		if !found || plan.TotalTicks < selected.Timing.TotalTicks {
			selected = Decision{Index: index, Block: block, Timing: plan}
			found = true
		}
	}
	if !found {
		return modelChoice{err: ErrClockOverflow}
	}
	return modelChoice{decision: selected}
}

func oracleBlockCount(geometry hddgeometry.Geometry) (int64, bool) {
	if geometry.Cylinders <= 0 || geometry.Surfaces <= 0 || geometry.SectorsPerTrack <= 0 {
		return 0, false
	}
	if geometry.Cylinders > oracleMaxBlockCount/geometry.Surfaces {
		return 0, false
	}
	tracks := geometry.Cylinders * geometry.Surfaces
	if tracks > oracleMaxBlockCount/geometry.SectorsPerTrack {
		return 0, false
	}
	return tracks * geometry.SectorsPerTrack, true
}

func oraclePlan(geometry hddgeometry.Geometry, current hddseektiming.State, block int64) (hddseektiming.Result, error) {
	count, ok := oracleBlockCount(geometry)
	if !ok {
		return hddseektiming.Result{}, blockdevicecontract.ErrInvalidGeometry
	}
	if block < 0 || block >= count {
		return hddseektiming.Result{}, blockdevicecontract.ErrInvalidBlock
	}
	if current.HeadCylinder < 0 || current.HeadCylinder >= geometry.Cylinders {
		return hddseektiming.Result{}, hddseektiming.ErrHeadCylinder
	}
	if current.Tick > oracleMaxTick {
		return hddseektiming.Result{}, hddseektiming.ErrClockOverflow
	}
	track := block / geometry.SectorsPerTrack
	address := hddgeometry.Address{Cylinder: track / geometry.Surfaces, Surface: track % geometry.Surfaces, Sector: block % geometry.SectorsPerTrack}
	distance := address.Cylinder - current.HeadCylinder
	if distance < 0 {
		distance = -distance
	}
	remaining := oracleMaxTick - current.Tick
	if uint64(distance) > remaining/3 {
		return hddseektiming.Result{}, hddseektiming.ErrClockOverflow
	}
	seek := uint64(distance) * 3
	period := uint64(geometry.SectorsPerTrack)
	phase := (current.Tick%period + seek%period) % period
	rotation := (uint64(address.Sector) + period - phase) % period
	remaining -= seek
	if rotation >= remaining {
		return hddseektiming.Result{}, hddseektiming.ErrClockOverflow
	}
	total := seek + rotation + 1
	return hddseektiming.Result{
		Target: address, End: hddseektiming.State{HeadCylinder: address.Cylinder, Tick: current.Tick + total},
		SeekTicks: seek, RotationTicks: rotation, TransferTicks: 1, TotalTicks: total,
	}, nil
}

func FuzzSelectionAgainstTimingModel(f *testing.F) {
	f.Add([]byte{2, 2, 1, 4, 0, 0, 3, 1, 2, 6})
	f.Add([]byte{1, 1, 1, 8, 7, 11, 0, 0})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 256 {
			input = input[:256]
		}
		if len(input) < 8 {
			input = append(append([]byte(nil), input...), make([]byte, 8-len(input))...)
		}
		geometry := hddgeometry.Geometry{
			Cylinders: int64(input[0]%4 + 1), Surfaces: int64(input[1]%3 + 1), SectorsPerTrack: int64(input[2]%8 + 1),
		}
		blockCount := geometry.Cylinders * geometry.Surfaces * geometry.SectorsPerTrack
		current := hddseektiming.State{HeadCylinder: int64(input[3] % byte(geometry.Cylinders)), Tick: uint64(input[4])}
		policy := Policy(input[5]%2 + 1)
		count := int(input[6]%6 + 1)
		blocks := make([]int64, count)
		for index := range blocks {
			blocks[index] = int64(input[(7+index)%len(input)]) % blockCount
		}
		compareOracle(t, geometry, current, policy, blocks)
	})
}

func TestShortestTieKeepsOldestCandidateControl(t *testing.T) {
	geometry := hddgeometry.Geometry{Cylinders: 1, Surfaces: 1, SectorsPerTrack: 8}
	decision, err := Choose(geometry, hddseektiming.State{HeadCylinder: 0}, ShortestService, []int64{3, 3})
	if err != nil || decision.Index != 0 {
		t.Fatalf("equal-service tie selected index %d, err=%v; want oldest index 0", decision.Index, err)
	}
}

func TestShortestServiceIncludesRotationalCostControl(t *testing.T) {
	geometry := hddgeometry.Geometry{Cylinders: 2, Surfaces: 1, SectorsPerTrack: 8}
	decision, err := Choose(geometry, hddseektiming.State{HeadCylinder: 0, Tick: 0}, ShortestService, []int64{7, 11})
	if err != nil || decision.Index != 1 || decision.Timing.TotalTicks != 4 {
		t.Fatalf("selection omitted rotational service cost: %+v err=%v", decision, err)
	}
}

func ExampleChoose() {
	geometry := hddgeometry.Geometry{Cylinders: 2, Surfaces: 1, SectorsPerTrack: 8}
	decision, _ := Choose(geometry, hddseektiming.State{HeadCylinder: 0}, ShortestService, []int64{7, 11})
	fmt.Println(decision.Index, decision.Block, decision.Timing.TotalTicks)
	// Output: 1 11 4
}
