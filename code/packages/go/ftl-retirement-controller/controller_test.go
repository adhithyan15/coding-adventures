package ftlretirementcontroller_test

import (
	"bytes"
	"errors"
	"fmt"
	"math/rand"
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlevacuationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-evacuation-plan"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	ftlretirementcontroller "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-retirement-controller"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

type oraclePage struct {
	bytes      []byte
	programmed bool
	status     oraclePhysical
}

type oraclePhysical uint8

const (
	oracleFree oraclePhysical = iota
	oracleLive
	oracleStale
)

type controllerModel struct {
	pageSize      int
	pagesPerBlock int64
	mapping       []int64
	pages         []oraclePage
	ledger        []ftlallocationretirement.Status
	completed     []uint64
	incomplete    []bool
	active        bool
	activeBlock   int64
}

func newModel(logicalCount, physicalCount int, pageSize int, pagesPerBlock int64, badBlocks []int64) controllerModel {
	model := controllerModel{
		pageSize:      pageSize,
		pagesPerBlock: pagesPerBlock,
		mapping:       make([]int64, logicalCount),
		pages:         make([]oraclePage, physicalCount),
		ledger:        make([]ftlallocationretirement.Status, physicalCount/int(pagesPerBlock)),
		completed:     make([]uint64, physicalCount/int(pagesPerBlock)),
		incomplete:    make([]bool, physicalCount/int(pagesPerBlock)),
	}
	for logical := range model.mapping {
		model.mapping[logical] = -1
	}
	for page := range model.pages {
		model.pages[page] = oraclePage{bytes: erased(pageSize), status: oracleFree}
	}
	for _, block := range badBlocks {
		model.ledger[int(block)] = ftlallocationretirement.FactoryBad
	}
	return model
}

func erased(width int) []byte {
	result := make([]byte, width)
	for index := range result {
		result[index] = 0xff
	}
	return result
}

func (model controllerModel) clone() controllerModel {
	model.mapping = append([]int64(nil), model.mapping...)
	model.ledger = append([]ftlallocationretirement.Status(nil), model.ledger...)
	model.completed = append([]uint64(nil), model.completed...)
	model.incomplete = append([]bool(nil), model.incomplete...)
	model.pages = append([]oraclePage(nil), model.pages...)
	for index := range model.pages {
		model.pages[index].bytes = append([]byte(nil), model.pages[index].bytes...)
	}
	return model
}

func (model *controllerModel) writeComplete(logical int64, payload []byte) int64 {
	physical := -1
	for index, page := range model.pages {
		if page.status == oracleFree {
			physical = index
			break
		}
	}
	if physical < 0 {
		panic("test oracle has no free page")
	}
	if previous := model.mapping[int(logical)]; previous >= 0 {
		model.pages[int(previous)].status = oracleStale
	}
	model.pages[physical] = oraclePage{
		bytes:      append([]byte(nil), payload...),
		programmed: true,
		status:     oracleLive,
	}
	model.mapping[int(logical)] = int64(physical)
	return int64(physical)
}

func (model controllerModel) expectedCopy(block int64, cut ftlnandrelocation.Cut) (controllerModel, ftlnandrelocation.EvacuationCopyReceipt, error) {
	return model.expectedCopyWithFence(block, cut, nil)
}

func (model controllerModel) expectedCopyWithFence(block int64, cut ftlnandrelocation.Cut, externalFence []bool) (controllerModel, ftlnandrelocation.EvacuationCopyReceipt, error) {
	if block < 0 || block >= int64(len(model.ledger)) {
		return model, ftlnandrelocation.EvacuationCopyReceipt{}, ftlallocationretirement.ErrBlock
	}
	switch model.ledger[int(block)] {
	case ftlallocationretirement.FactoryBad:
		return model, ftlnandrelocation.EvacuationCopyReceipt{}, ftlretirementcontroller.ErrFactoryBad
	case ftlallocationretirement.Draining:
	case ftlallocationretirement.Available, ftlallocationretirement.Retired:
		return model, ftlnandrelocation.EvacuationCopyReceipt{}, ftlretirementcontroller.ErrNotDraining
	default:
		return model, ftlnandrelocation.EvacuationCopyReceipt{}, ftlretirementcontroller.ErrNotDraining
	}
	if len(externalFence) != 0 && len(externalFence) != len(model.ledger) {
		return model, ftlnandrelocation.EvacuationCopyReceipt{}, ftlevacuationplan.ErrInvalidBlockMask
	}
	if model.incomplete[int(block)] {
		return model, ftlnandrelocation.EvacuationCopyReceipt{}, ftlnandrelocation.ErrEvacuationBlockIncomplete
	}
	if model.active && model.activeBlock == block {
		return model, ftlnandrelocation.EvacuationCopyReceipt{}, ftlnandrelocation.ErrEvacuationActive
	}

	first := block * model.pagesPerBlock
	last := first + model.pagesPerBlock
	copies := make([]ftlevacuationplan.Copy, 0, model.pagesPerBlock)
	for physical := first; physical < last; physical++ {
		if model.pages[int(physical)].status != oracleLive {
			continue
		}
		logical := int64(-1)
		for index, mapped := range model.mapping {
			if mapped == physical {
				logical = int64(index)
				break
			}
		}
		if logical < 0 {
			panic("test oracle live page has no logical owner")
		}
		copies = append(copies, ftlevacuationplan.Copy{Logical: logical, SourcePhysical: physical})
	}
	if len(copies) == 0 {
		return model, ftlnandrelocation.EvacuationCopyReceipt{}, ftlretirementcontroller.ErrEvacuationNoLivePages
	}
	fenced := append([]ftlallocationretirement.Status(nil), model.ledger...)
	for index, incomplete := range model.incomplete {
		if incomplete {
			fenced[index] = ftlallocationretirement.Retired
		}
	}
	if model.active {
		fenced[int(model.activeBlock)] = ftlallocationretirement.Retired
	}
	for index, excluded := range externalFence {
		if excluded {
			fenced[index] = ftlallocationretirement.Retired
		}
	}
	nextDestination := 0
	for physical, page := range model.pages {
		if page.status != oracleFree {
			continue
		}
		candidateBlock := int64(physical) / model.pagesPerBlock
		if candidateBlock == block || fenced[int(candidateBlock)] != ftlallocationretirement.Available {
			continue
		}
		if nextDestination < len(copies) {
			copies[nextDestination].DestinationPhysical = int64(physical)
		}
		nextDestination++
	}
	if nextDestination < len(copies) {
		return model, ftlnandrelocation.EvacuationCopyReceipt{}, ftlevacuationplan.ErrInsufficientCapacity
	}

	move := copies[0]
	if !validModelCut(cut, model.pageSize) {
		return model, ftlnandrelocation.EvacuationCopyReceipt{}, nandpageprogramcuts.ErrInvalidCut
	}
	result := model.clone()
	source := result.pages[int(move.SourcePhysical)]
	destination := result.pages[int(move.DestinationPhysical)]
	copyReceipt := ftlnandrelocation.Receipt{Physical: move.DestinationPhysical}
	switch cut.Kind {
	case nandpageprogramcuts.BeforeAccept:
	case nandpageprogramcuts.AfterPrefix:
		copy(destination.bytes[:cut.PrefixBytes], source.bytes[:cut.PrefixBytes])
		destination.programmed = true
		destination.status = oracleStale
		result.pages[int(move.DestinationPhysical)] = destination
	case nandpageprogramcuts.AfterMedia, nandpageprogramcuts.Complete:
		destination.bytes = append([]byte(nil), source.bytes...)
		destination.programmed = true
		destination.status = oracleLive
		result.pages[int(move.DestinationPhysical)] = destination
		result.pages[int(move.SourcePhysical)].status = oracleStale
		result.mapping[int(move.Logical)] = move.DestinationPhysical
		copyReceipt.Published = true
		copyReceipt.Acknowledged = cut.Kind == nandpageprogramcuts.Complete
	}
	return result, ftlnandrelocation.EvacuationCopyReceipt{Move: move, Receipt: copyReceipt}, nil
}

func validModelCut(cut ftlnandrelocation.Cut, pageSize int) bool {
	switch cut.Kind {
	case nandpageprogramcuts.BeforeAccept, nandpageprogramcuts.AfterMedia, nandpageprogramcuts.Complete:
		return cut.PrefixBytes == 0
	case nandpageprogramcuts.AfterPrefix:
		return cut.PrefixBytes >= 0 && cut.PrefixBytes < pageSize
	default:
		return false
	}
}

func checkDeviceModel(t *testing.T, device ftlnandrelocation.Device, model controllerModel) {
	t.Helper()
	snapshot := device.Snapshot()
	if !reflect.DeepEqual(snapshot.Map.LogicalToPhysical, model.mapping) || snapshot.Map.Reservation != nil || len(snapshot.Pages) != len(model.pages) {
		t.Fatalf("device map snapshot=%+v model map=%v page count=%d/%d", snapshot.Map, model.mapping, len(snapshot.Pages), len(model.pages))
	}
	for index, expected := range model.pages {
		wantStatus := map[oraclePhysical]ftlpagemap.PhysicalStatus{
			oracleFree:  ftlpagemap.Free,
			oracleLive:  ftlpagemap.Live,
			oracleStale: ftlpagemap.Stale,
		}[expected.status]
		actual := snapshot.Pages[index]
		if snapshot.Map.PhysicalStatus[index] != wantStatus || actual.Programmed != expected.programmed || !bytes.Equal(actual.Bytes, expected.bytes) {
			t.Fatalf("physical %d map=%v marker=%t bytes=%x; model=%v marker=%t bytes=%x", index, snapshot.Map.PhysicalStatus[index], actual.Programmed, actual.Bytes, wantStatus, expected.programmed, expected.bytes)
		}
	}
	geometry := device.ReclamationSnapshot()
	if geometry.PagesPerBlock != model.pagesPerBlock || len(geometry.Blocks) != len(model.ledger) {
		t.Fatalf("reclamation geometry=%+v; model width=%d blocks=%d", geometry, model.pagesPerBlock, len(model.ledger))
	}
	for index, actual := range geometry.Blocks {
		if actual.CompletedErases != model.completed[index] || actual.IncompleteErase != model.incomplete[index] {
			t.Fatalf("block %d reclamation=%+v; model completed=%d incomplete=%t", index, actual, model.completed[index], model.incomplete[index])
		}
	}
	progress, active := device.EvacuationProgress()
	if active != model.active {
		t.Fatalf("active status=%t; model=%t", active, model.active)
	}
	if model.active {
		remaining := int64(0)
		first := model.activeBlock * model.pagesPerBlock
		for physical := first; physical < first+model.pagesPerBlock; physical++ {
			if model.pages[int(physical)].status == oracleLive {
				remaining++
			}
		}
		if progress.Block != model.activeBlock || progress.RemainingLivePages != remaining || progress.IncompleteErase != model.incomplete[int(model.activeBlock)] {
			t.Fatalf("evacuation progress=%+v; model block=%d live=%d incomplete=%t", progress, model.activeBlock, remaining, model.incomplete[int(model.activeBlock)])
		}
	}
	for logical, physical := range model.mapping {
		data, present, err := device.Read(int64(logical))
		if err != nil {
			t.Fatalf("read logical %d: %v", logical, err)
		}
		if physical < 0 {
			if present || data != nil {
				t.Fatalf("unmapped logical %d read data=%x present=%t", logical, data, present)
			}
		} else if !present || !bytes.Equal(data, model.pages[int(physical)].bytes) {
			t.Fatalf("logical %d read=%x present=%t; model=%x at physical %d", logical, data, present, model.pages[int(physical)].bytes, physical)
		}
	}
}

func checkLedgerModel(t *testing.T, ledger ftlallocationretirement.Ledger, model controllerModel) {
	t.Helper()
	for block, want := range model.ledger {
		got, err := ledger.Status(int64(block))
		if err != nil || got != want {
			t.Fatalf("ledger block %d status=%v error=%v; want %v", block, got, err, want)
		}
	}
}

func expectError(t *testing.T, got, want error) {
	t.Helper()
	if want == nil {
		if got != nil {
			t.Fatalf("unexpected error: %v", got)
		}
		return
	}
	if !errors.Is(got, want) {
		t.Fatalf("error=%v; want %v", got, want)
	}
}

func compareCopyNext(t *testing.T, device ftlnandrelocation.Device, ledger ftlallocationretirement.Ledger, model controllerModel, block int64, cut ftlnandrelocation.Cut) (ftlnandrelocation.Device, controllerModel) {
	t.Helper()
	beforeDevice := device
	beforeLedger := ledger
	beforeModel := model.clone()
	wantModel, wantReceipt, wantError := model.expectedCopy(block, cut)
	gotDevice, gotReceipt, gotError := ftlretirementcontroller.CopyNext(device, ledger, block, cut)
	expectError(t, gotError, wantError)
	if gotReceipt != wantReceipt {
		t.Fatalf("CopyNext receipt=%+v; want %+v", gotReceipt, wantReceipt)
	}
	checkDeviceModel(t, gotDevice, wantModel)
	checkDeviceModel(t, beforeDevice, beforeModel)
	checkLedgerModel(t, ledger, beforeModel)
	if !reflect.DeepEqual(beforeLedger, ledger) {
		t.Fatal("CopyNext changed the caller's ledger value")
	}
	if gotError != nil && !reflect.DeepEqual(gotDevice, beforeDevice) {
		t.Fatalf("refusal changed the device value for %v", gotError)
	}
	return gotDevice, wantModel
}

func newCase(t *testing.T, logical, physical int, pageSize int, pagesPerBlock int64, maximumErases uint64, badBlocks []int64) (ftlnandrelocation.Device, ftlallocationretirement.Ledger, controllerModel) {
	t.Helper()
	device, err := ftlnandrelocation.NewWithEraseBlocks(int64(logical), int64(physical), pageSize, pagesPerBlock, maximumErases)
	if err != nil {
		t.Fatal(err)
	}
	ledger, err := ftlallocationretirement.New(int64(physical), pagesPerBlock, badBlocks)
	if err != nil {
		t.Fatal(err)
	}
	model := newModel(logical, physical, pageSize, pagesPerBlock, badBlocks)
	checkDeviceModel(t, device, model)
	checkLedgerModel(t, ledger, model)
	return device, ledger, model
}

func completeWrite(t *testing.T, device ftlnandrelocation.Device, model controllerModel, logical int64, payload []byte) (ftlnandrelocation.Device, controllerModel) {
	t.Helper()
	wantPhysical := int64(-1)
	for index, page := range model.pages {
		if page.status == oracleFree {
			wantPhysical = int64(index)
			break
		}
	}
	if wantPhysical < 0 {
		t.Fatal("setup model has no free page")
	}
	next, receipt, err := device.Write(logical, payload, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || receipt.Physical != wantPhysical || !receipt.Published || !receipt.Acknowledged {
		t.Fatalf("setup complete write receipt=%+v error=%v; expected physical %d", receipt, err, wantPhysical)
	}
	nextModel := model.clone()
	if got := nextModel.writeComplete(logical, payload); got != wantPhysical {
		t.Fatalf("setup oracle allocation=%d; runtime receipt=%d", got, wantPhysical)
	}
	checkDeviceModel(t, next, nextModel)
	checkDeviceModel(t, device, model)
	return next, nextModel
}

func beginRetirement(t *testing.T, ledger ftlallocationretirement.Ledger, model controllerModel, block int64) (ftlallocationretirement.Ledger, controllerModel) {
	t.Helper()
	next, err := ledger.BeginRetirement(block)
	if err != nil {
		t.Fatal(err)
	}
	nextModel := model.clone()
	nextModel.ledger[int(block)] = ftlallocationretirement.Draining
	checkLedgerModel(t, next, nextModel)
	return next, nextModel
}

func TestCopyNextCutOutcomesMatchIndependentModel(t *testing.T) {
	cuts := []ftlnandrelocation.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1},
		{Kind: nandpageprogramcuts.AfterMedia},
		{Kind: nandpageprogramcuts.Complete},
	}
	for _, cut := range cuts {
		t.Run(fmt.Sprintf("kind-%d-prefix-%d", cut.Kind, cut.PrefixBytes), func(t *testing.T) {
			device, ledger, model := newSingleLiveSource(t, 2)
			next, _ := compareCopyNext(t, device, ledger, model, 0, cut)
			if got, present, err := next.Read(0); err != nil || !present {
				t.Fatalf("copy result read=%x present=%t error=%v", got, present, err)
			}
		})
	}
}

func newSingleLiveSource(t *testing.T, pageSize int) (ftlnandrelocation.Device, ftlallocationretirement.Ledger, controllerModel) {
	t.Helper()
	device, ledger, model := newCase(t, 1, 4, pageSize, 2, 0, nil)
	first := make([]byte, pageSize)
	second := make([]byte, pageSize)
	for index := range first {
		first[index] = byte(index*17 + 0x12)
		second[index] = byte(index*13 + 0x21)
	}
	device, model = completeWrite(t, device, model, 0, first)
	device, model = completeWrite(t, device, model, 0, second)
	ledger, model = beginRetirement(t, ledger, model, 0)
	return device, ledger, model
}

func TestCopyNextUsesExactLedgerFenceAndReplansAfterSpentAllOnesPrefix(t *testing.T) {
	device, ledger, model := newCase(t, 1, 6, 2, 2, 0, []int64{1})
	device, model = completeWrite(t, device, model, 0, []byte{0x11, 0x22})
	device, model = completeWrite(t, device, model, 0, []byte{0xff, 0xff})
	ledger, model = beginRetirement(t, ledger, model, 0)
	next, nextModel := compareCopyNext(t, device, ledger, model, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if mapping := next.Snapshot().Map.LogicalToPhysical[0]; mapping != 4 {
		t.Fatalf("factory-bad destination entered the plan: mapping=%d; want page 4", mapping)
	}
	checkDeviceModel(t, next, nextModel)

	allOnes, allOnesLedger, allOnesModel := newCase(t, 2, 6, 2, 2, 0, nil)
	allOnes, allOnesModel = completeWrite(t, allOnes, allOnesModel, 0, []byte{0xff, 0xff})
	allOnes, allOnesModel = completeWrite(t, allOnes, allOnesModel, 1, []byte{0x10, 0x20})
	allOnes, allOnesModel = completeWrite(t, allOnes, allOnesModel, 1, []byte{0x30, 0x40})
	allOnesLedger, allOnesModel = beginRetirement(t, allOnesLedger, allOnesModel, 0)
	allOnes, allOnesModel = compareCopyNext(t, allOnes, allOnesLedger, allOnesModel, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1})
	if !allOnes.Snapshot().Pages[3].Programmed || allOnes.Snapshot().Map.PhysicalStatus[3] != ftlpagemap.Stale {
		t.Fatalf("all-ones prefix must spend its destination independent of changed bytes: %+v", allOnes.Snapshot().Pages[3])
	}
	if got := allOnes.Snapshot().Pages[3].Bytes; !bytes.Equal(got, []byte{0xff, 0xff}) {
		t.Fatalf("all-ones prefix changed physical bytes: %x", got)
	}
	allOnes, allOnesModel = compareCopyNext(t, allOnes, allOnesLedger, allOnesModel, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if mapping := allOnes.Snapshot().Map.LogicalToPhysical[0]; mapping != 4 {
		t.Fatalf("retry did not plan from current spent media: mapping=%d; want page 4", mapping)
	}
	compareCopyNext(t, allOnes, allOnesLedger, allOnesModel, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
}

func TestCopyNextMultipleSourcesAndTargetStatusRefusals(t *testing.T) {
	device, ledger, model := newCase(t, 4, 8, 1, 2, 0, []int64{1})
	device, model = completeWrite(t, device, model, 0, []byte{0x10})
	device, model = completeWrite(t, device, model, 1, []byte{0x20})
	ledger, model = beginRetirement(t, ledger, model, 0)
	ledger, model = beginRetirement(t, ledger, model, 2)
	first, firstModel := compareCopyNext(t, device, ledger, model, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if first.Snapshot().Map.LogicalToPhysical[0] != 6 {
		t.Fatalf("first ordered live source was not copied to first available destination: %+v", first.Snapshot().Map.LogicalToPhysical)
	}
	second, secondModel := compareCopyNext(t, first, ledger, firstModel, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if second.Snapshot().Map.LogicalToPhysical[1] != 7 {
		t.Fatalf("second call did not replan the remaining source: %+v", second.Snapshot().Map.LogicalToPhysical)
	}
	compareCopyNext(t, second, ledger, secondModel, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})

	availableDevice, availableLedger, _ := newCase(t, 1, 4, 1, 2, 1, nil)
	assertCopyRefusal(t, availableDevice, availableLedger, -1, nandpageprogramcuts.Complete, ftlallocationretirement.ErrBlock, "invalid ledger address")
	assertCopyRefusal(t, availableDevice, availableLedger, 0, nandpageprogramcuts.Complete, ftlretirementcontroller.ErrNotDraining, "available target accepted")

	factoryDevice, factoryLedger, _ := newCase(t, 1, 4, 1, 2, 0, []int64{0})
	assertCopyRefusal(t, factoryDevice, factoryLedger, 0, nandpageprogramcuts.Complete, ftlretirementcontroller.ErrFactoryBad, "factory-bad target accepted")

	retiredDevice, retiredLedger, _ := newCase(t, 1, 4, 1, 2, 1, nil)
	retiredLedger, err := retiredLedger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	retiredLedger, err = retiredLedger.CompleteRetirement(0, ftlallocationretirement.Occupancy{})
	if err != nil {
		t.Fatal(err)
	}
	assertCopyRefusal(t, retiredDevice, retiredLedger, 0, nandpageprogramcuts.Complete, ftlretirementcontroller.ErrNotDraining, "retired target accepted")
}

func TestCopyNextPrecedenceGeometryEmptyAndCapacityRefusals(t *testing.T) {
	var zeroDevice ftlnandrelocation.Device
	var zeroLedger ftlallocationretirement.Ledger
	assertCopyRefusal(t, zeroDevice, zeroLedger, -1, nandpageprogramcuts.Complete, ftlallocationretirement.ErrUnconfigured, "ledger refusal must precede geometry")

	legacy, err := ftlnandrelocation.New(1, 8, 1)
	if err != nil {
		t.Fatal(err)
	}
	validProfileDevice, _, _ := newCase(t, 1, 8, 1, 2, 0, nil)
	wrongBlockWidth, err := ftlallocationretirement.New(8, 4, nil)
	if err != nil {
		t.Fatal(err)
	}
	assertCopyRefusal(t, validProfileDevice, wrongBlockWidth, -1, nandpageprogramcuts.Complete, ftlretirementcontroller.ErrGeometryMismatch, "same page extent with different block width accepted")
	sameCountLedger, err := ftlallocationretirement.New(12, 3, nil)
	if err != nil {
		t.Fatal(err)
	}
	assertCopyRefusal(t, validProfileDevice, sameCountLedger, 0, nandpageprogramcuts.Complete, ftlretirementcontroller.ErrGeometryMismatch, "same block count with different width accepted")
	ledger, err := ftlallocationretirement.New(8, 4, nil)
	if err != nil {
		t.Fatal(err)
	}
	assertCopyRefusal(t, legacy, ledger, -1, nandpageprogramcuts.Complete, ftlretirementcontroller.ErrGeometryMismatch, "geometry mismatch must precede target lookup")

	device, _, _ := newCase(t, 1, 8, 1, 2, 0, nil)
	wrongBlockCount, err := ftlallocationretirement.New(6, 2, nil)
	if err != nil {
		t.Fatal(err)
	}
	assertCopyRefusal(t, device, wrongBlockCount, 0, nandpageprogramcuts.Complete, ftlretirementcontroller.ErrGeometryMismatch, "block-count mismatch accepted")

	emptyDevice, emptyLedger, emptyModel := newCase(t, 1, 4, 1, 2, 1, nil)
	emptyLedger, emptyModel = beginRetirement(t, emptyLedger, emptyModel, 0)
	assertCopyNextModelRefusal(t, emptyDevice, emptyLedger, emptyModel, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}, ftlretirementcontroller.ErrEvacuationNoLivePages, "empty source produced a copy")

	capacityDevice, capacityLedger, capacityModel := newCase(t, 2, 4, 1, 2, 0, []int64{1})
	capacityDevice, capacityModel = completeWrite(t, capacityDevice, capacityModel, 0, []byte{0x10})
	capacityDevice, capacityModel = completeWrite(t, capacityDevice, capacityModel, 1, []byte{0x20})
	capacityLedger, capacityModel = beginRetirement(t, capacityLedger, capacityModel, 0)
	assertCopyNextModelRefusal(t, capacityDevice, capacityLedger, capacityModel, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}, ftlevacuationplan.ErrInsufficientCapacity, "fenced destination capacity refusal")

	invalidCutDevice, invalidCutLedger, invalidCutModel := newSingleLiveSource(t, 1)
	assertCopyNextModelRefusal(t, invalidCutDevice, invalidCutLedger, invalidCutModel, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1}, nandpageprogramcuts.ErrInvalidCut, "cut refusal after valid planning")
}

func TestCopyNextRejectsActiveAndIncompleteSourceBlocks(t *testing.T) {
	active, activeLedger, activeModel := newSpentSource(t)
	active, err := active.BeginEvacuation(0)
	if err != nil {
		t.Fatal(err)
	}
	activeModel.active = true
	activeModel.activeBlock = 0
	checkDeviceModel(t, active, activeModel)
	assertCopyNextModelRefusal(t, active, activeLedger, activeModel, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}, ftlnandrelocation.ErrEvacuationActive, "active source copied")

	incomplete, incompleteLedger, incompleteModel := newSpentSource(t)
	incomplete, _, err = incomplete.EraseBlock(0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil {
		t.Fatal(err)
	}
	incompleteModel.incomplete[0] = true
	incompleteModel.pages[0].bytes = erased(incompleteModel.pageSize)
	incompleteModel.pages[0].programmed = false
	checkDeviceModel(t, incomplete, incompleteModel)
	assertCopyNextModelRefusal(t, incomplete, incompleteLedger, incompleteModel, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}, ftlnandrelocation.ErrEvacuationBlockIncomplete, "incomplete source copied")
}

func newSpentSource(t *testing.T) (ftlnandrelocation.Device, ftlallocationretirement.Ledger, controllerModel) {
	t.Helper()
	device, ledger, model := newCase(t, 1, 4, 1, 2, 1, nil)
	for _, value := range []byte{0x10, 0x20, 0x30} {
		device, model = completeWrite(t, device, model, 0, []byte{value})
	}
	ledger, model = beginRetirement(t, ledger, model, 0)
	return device, ledger, model
}

func TestCopyNextMaximumPageAndZeroBudget(t *testing.T) {
	device, ledger, model := newSingleLiveSource(t, 65_536)
	next, nextModel := compareCopyNext(t, device, ledger, model, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if !reflect.DeepEqual(next.Snapshot().Pages[2].Bytes, nextModel.pages[2].bytes) || len(nextModel.pages[2].bytes) != 65_536 {
		t.Fatal("maximum-size copy did not preserve the complete expected payload")
	}
}

func TestSeededCopyNextHistoriesMatchIndependentModel(t *testing.T) {
	random := rand.New(rand.NewSource(0x5d05d2b2b2))
	count := 0
	for seed := 0; seed < 1_024; seed++ {
		device, ledger, model := newCase(t, 2, 8, 2, 2, 0, nil)
		device, model = completeWrite(t, device, model, 0, []byte{byte(seed), 0xff})
		device, model = completeWrite(t, device, model, 1, []byte{0xff, byte(seed >> 1)})
		device, model = completeWrite(t, device, model, 0, []byte{0xff, 0xff})
		ledger, model = beginRetirement(t, ledger, model, 0)
		for step := 0; step < 5; step++ {
			var cut ftlnandrelocation.Cut
			switch random.Intn(5) {
			case 0:
				cut = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.BeforeAccept}
			case 1:
				cut = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0}
			case 2:
				cut = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1}
			case 3:
				cut = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia}
			case 4:
				cut = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
			}
			device, model = compareCopyNext(t, device, ledger, model, 0, cut)
			count++
		}
	}
	if count != 5_120 {
		t.Fatalf("seeded history count=%d; want 5120", count)
	}
	t.Logf("fixed-seed independent model checked %d CopyNext transitions across 1024 histories", count)
}

func FuzzCopyNextHistory(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 4, 1, 2, 4})
	f.Add([]byte{1, 1, 1, 1, 0, 2, 3, 4})
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 128 {
			return
		}
		device, ledger, model := newSingleLiveSource(t, 2)
		for _, command := range commands {
			var cut ftlnandrelocation.Cut
			switch command % 5 {
			case 0:
				cut = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.BeforeAccept}
			case 1:
				cut = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0}
			case 2:
				cut = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1}
			case 3:
				cut = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia}
			case 4:
				cut = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
			}
			device, model = compareCopyNext(t, device, ledger, model, 0, cut)
		}
	})
}

func assertCopyNextModelRefusal(t *testing.T, device ftlnandrelocation.Device, ledger ftlallocationretirement.Ledger, model controllerModel, block int64, cut ftlnandrelocation.Cut, want error, witness string) {
	t.Helper()
	wantModel, wantReceipt, modelError := model.clone().expectedCopy(block, cut)
	if !errors.Is(modelError, want) || wantReceipt != (ftlnandrelocation.EvacuationCopyReceipt{}) || !reflect.DeepEqual(wantModel, model) {
		t.Fatalf("test model does not establish %s: receipt=%+v error=%v", witness, wantReceipt, modelError)
	}
	beforeDevice := device
	beforeLedger := ledger
	beforeModel := model.clone()
	gotDevice, gotReceipt, err := ftlretirementcontroller.CopyNext(device, ledger, block, cut)
	if !errors.Is(err, want) || gotReceipt != (ftlnandrelocation.EvacuationCopyReceipt{}) || !reflect.DeepEqual(gotDevice, beforeDevice) {
		t.Fatalf("%s: got receipt=%+v error=%v", witness, gotReceipt, err)
	}
	checkDeviceModel(t, gotDevice, beforeModel)
	checkDeviceModel(t, beforeDevice, beforeModel)
	checkLedgerModel(t, ledger, beforeModel)
	if !reflect.DeepEqual(beforeLedger, ledger) {
		t.Fatalf("%s: refusal changed the ledger", witness)
	}
}

func assertCopyRefusal(t *testing.T, device ftlnandrelocation.Device, ledger ftlallocationretirement.Ledger, block int64, cut nandpageprogramcuts.CutKind, want error, witness string) {
	t.Helper()
	before := device
	beforeLedger := ledger
	gotDevice, gotReceipt, err := ftlretirementcontroller.CopyNext(device, ledger, block, ftlnandrelocation.Cut{Kind: cut})
	if !errors.Is(err, want) || gotReceipt != (ftlnandrelocation.EvacuationCopyReceipt{}) || !reflect.DeepEqual(gotDevice, before) || !reflect.DeepEqual(beforeLedger, ledger) {
		t.Fatalf("%s: device changed or refusal mismatch; receipt=%+v error=%v", witness, gotReceipt, err)
	}
}

func TestExhaustiveSmallCutAndSourceStateDomain(t *testing.T) {
	cuts := []ftlnandrelocation.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
		{Kind: nandpageprogramcuts.AfterMedia},
		{Kind: nandpageprogramcuts.Complete},
	}
	for mask := 0; mask < 4; mask++ {
		for _, cut := range cuts {
			device, ledger, model := newCase(t, 2, 6, 1, 2, 0, nil)
			device, model = completeWrite(t, device, model, 0, []byte{byte(mask + 1)})
			device, model = completeWrite(t, device, model, 1, []byte{byte(mask + 11)})
			if mask&1 != 0 {
				device, model = completeWrite(t, device, model, 0, []byte{byte(mask + 21)})
			}
			if mask&2 != 0 {
				device, model = completeWrite(t, device, model, 1, []byte{byte(mask + 31)})
			}
			ledger, model = beginRetirement(t, ledger, model, 0)
			_, _ = compareCopyNext(t, device, ledger, model, 0, cut)
		}
	}
}
