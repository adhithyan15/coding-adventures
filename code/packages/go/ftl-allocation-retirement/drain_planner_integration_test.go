package ftlallocationretirement_test

import (
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlerasebudget "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-budget"
	ftlevacuationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-evacuation-plan"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
)

func TestDrainPlanRetiresReadableBlockWithLedgerFencesAndZeroBudget(t *testing.T) {
	ledger, err := ftlallocationretirement.New(15, 3, []int64{3})
	if err != nil {
		t.Fatal(err)
	}
	ledger, err = ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	ledger, err = ledger.BeginRetirement(1)
	if err != nil {
		t.Fatal(err)
	}
	ledger, err = ledger.BeginRetirement(2)
	if err != nil {
		t.Fatal(err)
	}
	ledger, err = ledger.CompleteRetirement(2, ftlallocationretirement.Occupancy{})
	if err != nil {
		t.Fatal(err)
	}
	excludedPages, err := ledger.ExcludedPages()
	if err != nil {
		t.Fatal(err)
	}
	width, excludedBlocks, err := ledger.BlockFence()
	if err != nil || width != 3 || !reflect.DeepEqual(excludedBlocks, []bool{true, true, true, true, false}) {
		t.Fatalf("device-facing block fence = width %d mask %v error %v", width, excludedBlocks, err)
	}
	expandedPages := make([]bool, len(excludedPages))
	for block, excluded := range excludedBlocks {
		for page := block * int(width); excluded && page < (block+1)*int(width); page++ {
			expandedPages[page] = true
		}
	}
	if !reflect.DeepEqual(expandedPages, excludedPages) {
		t.Fatalf("block mask expansion differs from existing page fence: blocks=%v expanded=%v pages=%v", excludedBlocks, expandedPages, excludedPages)
	}
	if int64(len(excludedBlocks))*width != int64(len(excludedPages)) {
		t.Fatalf("block fence extent=%d; page fence extent=%d", int64(len(excludedBlocks))*width, len(excludedPages))
	}
	for block, want := range []ftlallocationretirement.Status{
		ftlallocationretirement.Draining,
		ftlallocationretirement.Draining,
		ftlallocationretirement.Retired,
		ftlallocationretirement.FactoryBad,
		ftlallocationretirement.Available,
	} {
		got, err := ledger.Status(int64(block))
		if err != nil || got != want {
			t.Fatalf("block %d status=%v/%v want=%v", block, got, err, want)
		}
	}

	budget, err := ftlerasebudget.Assess([]ftlerasebudget.State{{}, {}, {}, {}, {}}, 0)
	if err != nil {
		t.Fatal(err)
	}
	for block, item := range budget {
		if item.Eligibility != ftlerasebudget.Exhausted {
			t.Fatalf("block %d should have no erase budget: %+v", block, item)
		}
	}

	table, err := ftlpagemap.New(4, 15)
	if err != nil {
		t.Fatal(err)
	}
	for _, logical := range []int64{0, 1, 2} {
		table, _, err = table.Begin(logical)
		if err != nil {
			t.Fatal(err)
		}
		table, err = table.Finish(ftlpagemap.MediaReady)
		if err != nil {
			t.Fatal(err)
		}
	}
	before := table.Snapshot()
	plan, err := ftlevacuationplan.PlanDrain(table, 3, 0, excludedBlocks)
	want := []ftlevacuationplan.Copy{
		{Logical: 0, SourcePhysical: 0, DestinationPhysical: 12},
		{Logical: 1, SourcePhysical: 1, DestinationPhysical: 13},
		{Logical: 2, SourcePhysical: 2, DestinationPhysical: 14},
	}
	if err != nil || !reflect.DeepEqual(plan.Copies, want) {
		t.Fatalf("draining all-live target with zero erase budget: %+v %v", plan, err)
	}
	if !reflect.DeepEqual(table.Snapshot(), before) || before.LogicalToPhysical[0] != 0 || before.LogicalToPhysical[1] != 1 || before.LogicalToPhysical[2] != 2 {
		t.Fatal("planning changed the readable source map")
	}
}
