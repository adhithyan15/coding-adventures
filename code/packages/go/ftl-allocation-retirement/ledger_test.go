package ftlallocationretirement

import (
	"errors"
	"math"
	"reflect"
	"testing"

	ftlerasebudget "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-budget"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandfactorybadblocks "github.com/adhithyan15/coding-adventures/code/packages/go/nand-factory-bad-blocks"
)

func TestConstructorValidationOrderAndOwnedFactoryList(t *testing.T) {
	if _, err := New(1, 0, []int64{math.MaxInt64, math.MaxInt64}); !errors.Is(err, ErrGeometry) {
		t.Fatalf("geometry must precede bad-list length: %v", err)
	}
	if _, err := New(2, 1, []int64{0, 1, 2}); !errors.Is(err, ErrTooManyFactoryBad) {
		t.Fatalf("list length error = %v", err)
	}
	if _, err := New(4, 2, []int64{-1}); !errors.Is(err, ErrBlock) {
		t.Fatalf("negative bad block error = %v", err)
	}
	if _, err := New(4, 2, []int64{2}); !errors.Is(err, ErrBlock) {
		t.Fatalf("past-end bad block error = %v", err)
	}
	for _, invalid := range [][]int64{{1, 0}, {0, 0}} {
		if _, err := New(4, 2, invalid); !errors.Is(err, ErrFactoryBadOrder) {
			t.Errorf("unordered bad blocks %v error = %v", invalid, err)
		}
	}
	input := []int64{0, 1}
	ledger, err := New(4, 1, input)
	if err != nil {
		t.Fatal(err)
	}
	input[0] = 3
	for block, want := range []Status{FactoryBad, FactoryBad, Available, Available} {
		got, err := ledger.Status(int64(block))
		if err != nil || got != want {
			t.Errorf("owned block %d = %s, %v; want %s", block, got, err, want)
		}
	}
	allBad, err := New(4, 1, []int64{0, 1, 2, 3})
	if err != nil {
		t.Fatalf("all blocks may be factory bad: %v", err)
	}
	mask, err := allBad.ExcludedPages()
	if err != nil || !reflect.DeepEqual(mask, []bool{true, true, true, true}) {
		t.Fatalf("all-factory-bad mask = %v, %v", mask, err)
	}
}

func TestZeroLedgerAndRefusalPrecedence(t *testing.T) {
	var zero Ledger
	if _, err := zero.Status(math.MinInt64); !errors.Is(err, ErrUnconfigured) {
		t.Fatalf("zero Status precedence = %v", err)
	}
	if next, err := zero.BeginRetirement(math.MinInt64); !errors.Is(err, ErrUnconfigured) || !reflect.DeepEqual(next, zero) {
		t.Fatalf("zero BeginRetirement = %#v, %v", next, err)
	}
	if next, err := zero.CompleteRetirement(math.MinInt64, Occupancy{LivePages: math.MaxInt64}); !errors.Is(err, ErrUnconfigured) || !reflect.DeepEqual(next, zero) {
		t.Fatalf("zero CompleteRetirement = %#v, %v", next, err)
	}
	if mask, err := zero.ExcludedPages(); !errors.Is(err, ErrUnconfigured) || mask != nil {
		t.Fatalf("zero mask = %v, %v", mask, err)
	}
	if width, mask, err := zero.BlockFence(); !errors.Is(err, ErrUnconfigured) || width != 0 || mask != nil {
		t.Fatalf("zero block fence = width %d mask %v error %v", width, mask, err)
	}

	ledger, err := New(4, 2, []int64{0})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := ledger.Status(-1); !errors.Is(err, ErrBlock) {
		t.Fatalf("invalid status address = %v", err)
	}
	if next, err := ledger.BeginRetirement(0); !errors.Is(err, ErrFactoryBad) || !reflect.DeepEqual(next, ledger) {
		t.Fatalf("factory begin = %#v, %v", next, err)
	}
	if next, err := ledger.CompleteRetirement(0, Occupancy{LivePages: -1}); !errors.Is(err, ErrOccupancy) || !reflect.DeepEqual(next, ledger) {
		t.Fatalf("invalid occupancy should precede factory state: %#v, %v", next, err)
	}
	if next, err := ledger.CompleteRetirement(0, Occupancy{}); !errors.Is(err, ErrFactoryBad) || !reflect.DeepEqual(next, ledger) {
		t.Fatalf("factory completion = %#v, %v", next, err)
	}
	if next, err := ledger.CompleteRetirement(1, Occupancy{}); !errors.Is(err, ErrNotDraining) || !reflect.DeepEqual(next, ledger) {
		t.Fatalf("available completion = %#v, %v", next, err)
	}
	if next, err := ledger.CompleteRetirement(99, Occupancy{LivePages: -1}); !errors.Is(err, ErrBlock) || !reflect.DeepEqual(next, ledger) {
		t.Fatalf("block address should precede occupancy: %#v, %v", next, err)
	}
}

func TestBlockFenceWidthOrderAndDetachedNontrivialExpansion(t *testing.T) {
	ledger, err := New(15, 3, []int64{0, 4})
	if err != nil {
		t.Fatal(err)
	}
	draining, err := ledger.BeginRetirement(1)
	if err != nil {
		t.Fatal(err)
	}
	retired, err := draining.BeginRetirement(2)
	if err != nil {
		t.Fatal(err)
	}
	retired, err = retired.CompleteRetirement(2, Occupancy{})
	if err != nil {
		t.Fatal(err)
	}
	width, blocks, err := retired.BlockFence()
	wantBlocks := []bool{true, true, true, false, true}
	if err != nil || width != 3 || blocks == nil || !equalBools(blocks, wantBlocks) {
		t.Fatalf("block fence width=%d mask=%v error=%v; want width=3 mask=%v", width, blocks, err, wantBlocks)
	}
	if !blocks[0] || !blocks[len(blocks)-1] || blocks[len(blocks)-2] {
		t.Fatalf("first/last/available boundary blocks incorrect: %v", blocks)
	}
	pageMask, err := retired.ExcludedPages()
	wantPages := []bool{true, true, true, true, true, true, true, true, true, false, false, false, true, true, true}
	if err != nil || !equalBools(pageMask, wantPages) {
		t.Fatalf("page mask=%v error=%v; want %v", pageMask, err, wantPages)
	}
	expanded := make([]bool, len(pageMask))
	for block, excluded := range blocks {
		for page := block * int(width); excluded && page < (block+1)*int(width); page++ {
			expanded[page] = true
		}
	}
	if !equalBools(expanded, pageMask) {
		t.Fatalf("block mask expansion differs from page mask: blocks=%v expanded=%v pages=%v", blocks, expanded, pageMask)
	}
	blocks[0] = false
	blocks[1] = false
	widthAgain, nextBlocks, err := retired.BlockFence()
	if err != nil || widthAgain != 3 || !equalBools(nextBlocks, wantBlocks) {
		t.Fatalf("block fence output was retained: width=%d mask=%v error=%v", widthAgain, nextBlocks, err)
	}
	if nextBlocks[0] != true || ledger.blocks[0] != FactoryBad || draining.blocks[1] != Draining || retired.blocks[2] != Retired {
		t.Fatalf("block fence or transitions changed predecessor values: initial=%v draining=%v retired=%v", ledger.blocks, draining.blocks, retired.blocks)
	}

	oneBlock, err := New(3, 3, nil)
	if err != nil {
		t.Fatal(err)
	}
	oneWidth, oneMask, err := oneBlock.BlockFence()
	if err != nil || oneWidth != 3 || oneMask == nil || !reflect.DeepEqual(oneMask, []bool{false}) {
		t.Fatalf("valid one-block fence must be a non-nil one-entry mask: width=%d mask=%v error=%v", oneWidth, oneMask, err)
	}
}

func TestRetirementIsMonotoneOccupiedGatedAndDetached(t *testing.T) {
	initial, err := New(6, 2, []int64{1})
	if err != nil {
		t.Fatal(err)
	}
	mask0, err := initial.ExcludedPages()
	if err != nil || !reflect.DeepEqual(mask0, []bool{false, false, true, true, false, false}) {
		t.Fatalf("initial mask = %v, %v", mask0, err)
	}
	mask0[0] = true
	maskAgain, err := initial.ExcludedPages()
	if err != nil || !reflect.DeepEqual(maskAgain, []bool{false, false, true, true, false, false}) {
		t.Fatalf("mask output was retained: %v, %v", maskAgain, err)
	}

	draining, err := initial.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	if initial.blocks[0] != Available || draining.blocks[0] != Draining {
		t.Fatalf("begin changed predecessor or missed successor: %v -> %v", initial.blocks, draining.blocks)
	}
	retry, err := draining.BeginRetirement(0)
	if err != nil || !reflect.DeepEqual(retry, draining) {
		t.Fatalf("draining retry = %#v, %v", retry, err)
	}
	if next, err := draining.CompleteRetirement(0, Occupancy{LivePages: 2}); !errors.Is(err, ErrBlockOccupied) || !reflect.DeepEqual(next, draining) {
		t.Fatalf("live completion should refuse atomically: %#v, %v", next, err)
	}
	for _, occupancy := range []Occupancy{
		{LivePages: -1}, {LivePages: 3}, {ReservedPages: -1}, {ReservedPages: 2},
		{LivePages: 2, ReservedPages: 1}, {LivePages: math.MaxInt64, ReservedPages: math.MaxInt64},
	} {
		if next, err := draining.CompleteRetirement(0, occupancy); !errors.Is(err, ErrOccupancy) || !reflect.DeepEqual(next, draining) {
			t.Errorf("invalid occupancy %#v = %#v, %v", occupancy, next, err)
		}
	}
	retired, err := draining.CompleteRetirement(0, Occupancy{})
	if err != nil {
		t.Fatal(err)
	}
	if draining.blocks[0] != Draining || retired.blocks[0] != Retired || retired.blocks[1] != FactoryBad {
		t.Fatalf("completion did not preserve monotone neighboring states: %v -> %v", draining.blocks, retired.blocks)
	}
	completeRetry, err := retired.CompleteRetirement(0, Occupancy{})
	if err != nil || !reflect.DeepEqual(completeRetry, retired) {
		t.Fatalf("retired completion retry = %#v, %v", completeRetry, err)
	}
	beginRetry, err := retired.BeginRetirement(0)
	if err != nil || !reflect.DeepEqual(beginRetry, retired) {
		t.Fatalf("retired begin retry = %#v, %v", beginRetry, err)
	}
	mask1, err := retired.ExcludedPages()
	if err != nil || !reflect.DeepEqual(mask1, []bool{true, true, true, true, false, false}) {
		t.Fatalf("retired mask = %v, %v", mask1, err)
	}
}

func TestExcludedMaskCoversEveryPageInEachExcludedBlock(t *testing.T) {
	ledger, err := New(8, 2, []int64{1, 3})
	if err != nil {
		t.Fatal(err)
	}
	mask, err := ledger.ExcludedPages()
	want := []bool{false, false, true, true, false, false, true, true}
	if err != nil || !reflect.DeepEqual(mask, want) {
		t.Fatalf("factory exclusion mask = %v, %v; want %v", mask, err, want)
	}
}

func TestRetiredPagesStayExcluded(t *testing.T) {
	ledger, err := New(4, 2, nil)
	if err != nil {
		t.Fatal(err)
	}
	draining, err := ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	retired, err := draining.CompleteRetirement(0, Occupancy{})
	if err != nil {
		t.Fatal(err)
	}
	mask, err := retired.ExcludedPages()
	if err != nil || !reflect.DeepEqual(mask, []bool{true, true, false, false}) {
		t.Fatalf("retired pages reopened: mask=%v err=%v", mask, err)
	}
}

func TestCompletionRequiresEmptyBlock(t *testing.T) {
	ledger, err := New(4, 2, nil)
	if err != nil {
		t.Fatal(err)
	}
	draining, err := ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	for _, occupancy := range []Occupancy{{LivePages: 1}, {ReservedPages: 1}} {
		if next, err := draining.CompleteRetirement(0, occupancy); !errors.Is(err, ErrBlockOccupied) || !reflect.DeepEqual(next, draining) {
			t.Fatalf("live occupancy accepted or refusal changed state: %#v %v", next, err)
		}
	}
}

func TestRefusalLeavesPredecessorUnchanged(t *testing.T) {
	ledger, err := New(4, 2, nil)
	if err != nil {
		t.Fatal(err)
	}
	draining, err := ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	before := draining
	next, err := draining.CompleteRetirement(0, Occupancy{LivePages: 1})
	if !errors.Is(err, ErrBlockOccupied) || !reflect.DeepEqual(next, before) || !reflect.DeepEqual(draining, before) {
		t.Fatalf("occupied refusal changed predecessor: next=%#v before=%#v err=%v", next, before, err)
	}
}

func TestExhaustiveReachableTwoAndThreeBlockGraphs(t *testing.T) {
	visitedStates, checkedCommands := 0, 0
	for _, blockCount := range []int{2, 3} {
		for badMask := 0; badMask < 1<<blockCount; badMask++ {
			bad := make([]int64, 0, blockCount)
			initialModel := modelLedger{pagesPerBlock: 1, statuses: make([]modelStatus, blockCount)}
			for block := 0; block < blockCount; block++ {
				if badMask&(1<<block) != 0 {
					bad = append(bad, int64(block))
					initialModel.statuses[block] = modelFactoryBad
				}
			}
			initial, err := New(int64(blockCount), 1, bad)
			if err != nil {
				t.Fatal(err)
			}
			type graphNode struct {
				model  modelLedger
				actual Ledger
			}
			queue := []graphNode{{model: initialModel, actual: initial}}
			seen := map[string]bool{initialModel.key(): true}
			for len(queue) > 0 {
				node := queue[0]
				queue = queue[1:]
				visitedStates++
				current := node.model
				ledger := node.actual
				assertMatchesModel(t, ledger, current)
				for block := 0; block < blockCount; block++ {
					for _, command := range []modelCommand{
						{kind: "begin", block: int64(block)},
						{kind: "complete", block: int64(block), occupancy: Occupancy{}},
						{kind: "complete", block: int64(block), occupancy: Occupancy{LivePages: 1}},
						{kind: "complete", block: int64(block), occupancy: Occupancy{ReservedPages: 1}},
						{kind: "complete", block: int64(block), occupancy: Occupancy{LivePages: -1}},
						{kind: "complete", block: int64(block), occupancy: Occupancy{LivePages: 1, ReservedPages: 1}},
					} {
						checkedCommands++
						want, wantError := applyModel(current, command)
						got, gotError := applyRuntime(ledger, command)
						if errorName(gotError) != wantError {
							t.Fatalf("blocks=%d bad=%b state=%v command=%#v error=%s want=%s", blockCount, badMask, current.statuses, command, errorName(gotError), wantError)
						}
						assertMatchesModel(t, got, want)
						if wantError == "" && !seen[want.key()] {
							seen[want.key()] = true
							queue = append(queue, graphNode{model: want, actual: got})
						}
					}
				}
			}
		}
	}
	if visitedStates != 80 {
		t.Fatalf("exhaustive graph visited %d states; want 80", visitedStates)
	}
	if checkedCommands != 1344 {
		t.Fatalf("exhaustive graph checked %d transitions; want 1344", checkedCommands)
	}
	t.Logf("exhaustive graph: %d reachable status states, %d begin/completion transitions", visitedStates, checkedCommands)
}

func TestMaximumGeometryAndSignedBlockBounds(t *testing.T) {
	ledger, err := New(128, 1, []int64{0, 127})
	if err != nil {
		t.Fatal(err)
	}
	mask, err := ledger.ExcludedPages()
	if err != nil || len(mask) != 128 || !mask[0] || !mask[127] || mask[1] || mask[126] {
		t.Fatalf("maximum geometry mask endpoints = len %d, %v", len(mask), err)
	}
	width, blockMask, err := ledger.BlockFence()
	if err != nil || width != 1 || len(blockMask) != 128 || !blockMask[0] || !blockMask[127] || blockMask[1] || blockMask[126] {
		t.Fatalf("maximum block-fence boundaries = width %d len %d mask %v error %v", width, len(blockMask), blockMask, err)
	}
	for _, block := range []int64{math.MinInt64, -1, 128, math.MaxInt64} {
		if _, err := ledger.Status(block); !errors.Is(err, ErrBlock) {
			t.Errorf("Status(%d) error = %v", block, err)
		}
		if next, err := ledger.BeginRetirement(block); !errors.Is(err, ErrBlock) || !reflect.DeepEqual(next, ledger) {
			t.Errorf("BeginRetirement(%d) = %#v, %v", block, next, err)
		}
	}
}

func TestFactoryProfilePageMapAndEraseBudgetComposition(t *testing.T) {
	profile, err := factoryProfileFromCanonicalVector(t)
	if err != nil {
		t.Fatal(err)
	}
	badBlocks := profile.BadBlocks()
	ledger, err := New(4, 2, []int64{int64(badBlocks[0])})
	if err != nil {
		t.Fatal(err)
	}
	for page := 0; page < 4; page++ {
		wantBad := page/2 == badBlocks[0]
		gotMask, err := ledger.ExcludedPages()
		if err != nil {
			t.Fatal(err)
		}
		if gotMask[page] != wantBad {
			t.Fatalf("factory profile page %d mask=%t; want %t", page, gotMask[page], wantBad)
		}
	}
	if err := profile.CheckRead(badBlocks[0], 0); !errors.Is(err, nandfactorybadblocks.ErrFactoryBadBlock) {
		t.Fatalf("factory profile did not retain its exact defect: %v", err)
	}
	allocationTable, err := ftlpagemap.New(1, 4)
	if err != nil {
		t.Fatal(err)
	}
	factoryMask, err := ledger.ExcludedPages()
	if err != nil {
		t.Fatal(err)
	}
	reserved, reservation, err := allocationTable.BeginExcluding(0, factoryMask)
	if err != nil || reservation.Physical != 0 {
		t.Fatalf("lowest available page under factory mask = %#v, %v", reservation, err)
	}
	reserved, err = reserved.Finish(ftlpagemap.AbortFresh)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(reserved.Snapshot().PhysicalStatus, []ftlpagemap.PhysicalStatus{ftlpagemap.Free, ftlpagemap.Free, ftlpagemap.Free, ftlpagemap.Free}) {
		t.Fatalf("fresh abort changed free page map state: %#v", reserved.Snapshot())
	}

	// Existing mappings remain readable by address while their whole block is
	// fenced for evacuation. The ledger does not erase or rewrite page-map data.
	table, err := ftlpagemap.New(2, 4)
	if err != nil {
		t.Fatal(err)
	}
	for logical := int64(0); logical < 2; logical++ {
		table, _, err = table.Begin(logical)
		if err != nil {
			t.Fatal(err)
		}
		table, err = table.Finish(ftlpagemap.MediaReady)
		if err != nil {
			t.Fatal(err)
		}
	}
	for logical := int64(0); logical < 2; logical++ {
		physical, present, err := table.Lookup(logical)
		if err != nil || !present || physical != logical {
			t.Fatalf("pre-retirement lookup(%d) = %d, %t, %v", logical, physical, present, err)
		}
	}
	draining, err := ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := draining.CompleteRetirement(0, Occupancy{LivePages: 2}); !errors.Is(err, ErrBlockOccupied) {
		t.Fatalf("all-live victim completion = %v", err)
	}
	for logical := int64(0); logical < 2; logical++ {
		physical, present, err := table.Lookup(logical)
		if err != nil || !present || physical != logical {
			t.Fatalf("draining block mapping changed for logical %d: %d %t %v", logical, physical, present, err)
		}
	}

	// A completed page-map release has no authority to reopen a draining block.
	freeTable, err := ftlpagemap.New(1, 4)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := freeTable.ReleaseErased(0, 2); err != nil {
		t.Fatal(err)
	}
	maskAfterErase, err := draining.ExcludedPages()
	if err != nil || !reflect.DeepEqual(maskAfterErase, []bool{true, true, true, true}) {
		t.Fatalf("erase extent reopened draining/factory blocks: %v, %v", maskAfterErase, err)
	}

	// Exhausted erase eligibility does not prevent beginning retirement.
	assessment, err := ftlerasebudget.Assess([]ftlerasebudget.State{{CompletedErases: 1}}, 1)
	if err != nil || len(assessment) != 1 || assessment[0].Eligibility != ftlerasebudget.Exhausted {
		t.Fatalf("zero remaining erase budget assessment = %#v, %v", assessment, err)
	}
	zeroBudget, err := New(2, 2, nil)
	if err != nil {
		t.Fatal(err)
	}
	if next, err := zeroBudget.BeginRetirement(0); err != nil {
		t.Fatalf("exhausted readable block could not begin draining: %v", err)
	} else if state, statusErr := next.Status(0); statusErr != nil || state != Draining {
		t.Fatalf("zero-budget block state = %s, %v", state, statusErr)
	}

	allBad, err := New(4, 1, []int64{0, 1, 2, 3})
	if err != nil {
		t.Fatal(err)
	}
	allMask, err := allBad.ExcludedPages()
	if err != nil {
		t.Fatal(err)
	}
	emptyTable, err := ftlpagemap.New(1, 4)
	if err != nil {
		t.Fatal(err)
	}
	if next, reservation, err := emptyTable.BeginExcluding(0, allMask); !errors.Is(err, ftlpagemap.ErrNoFreePage) || reservation != (ftlpagemap.Reservation{}) || !reflect.DeepEqual(next.Snapshot(), emptyTable.Snapshot()) {
		t.Fatalf("all-excluded allocator refusal = %#v, %#v, %v", next.Snapshot(), reservation, err)
	}
}

func factoryProfileFromCanonicalVector(t *testing.T) (nandfactorybadblocks.Profile, error) {
	t.Helper()
	caseFromVector, err := readFactoryProfileCase(t)
	if err != nil {
		return nandfactorybadblocks.Profile{}, err
	}
	return nandfactorybadblocks.New(caseFromVector.Blocks, caseFromVector.PagesPerBlock, caseFromVector.BadBlocks)
}
