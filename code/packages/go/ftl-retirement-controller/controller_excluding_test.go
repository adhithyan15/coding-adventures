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
	ftlretirementcontroller "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-retirement-controller"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestCopyNextExcludingMatchesEverySmallMaskAndCut(t *testing.T) {
	cuts := []ftlnandrelocation.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1},
		{Kind: nandpageprogramcuts.AfterMedia},
		{Kind: nandpageprogramcuts.Complete},
	}
	for maskBits := 0; maskBits < 4; maskBits++ {
		for _, cut := range cuts {
			t.Run(fmt.Sprintf("mask-%02b-cut-%d-%d", maskBits, cut.Kind, cut.PrefixBytes), func(t *testing.T) {
				device, ledger, model := newSingleLiveSource(t, 2)
				mask := []bool{maskBits&1 != 0, maskBits&2 != 0}
				beforeMask := append([]bool(nil), mask...)
				_, _ = compareCopyNextExcluding(t, device, ledger, model, 0, cut, mask)
				if !reflect.DeepEqual(mask, beforeMask) {
					t.Fatalf("caller mask changed: %v -> %v", beforeMask, mask)
				}
			})
		}
	}
}

func TestEmptyAndAllFalseMasksMatchCopyNextExactly(t *testing.T) {
	cuts := []ftlnandrelocation.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1},
		{Kind: nandpageprogramcuts.AfterMedia},
		{Kind: nandpageprogramcuts.Complete},
	}
	for _, cut := range cuts {
		device, ledger, _ := newSingleLiveSource(t, 2)
		original, receipt, err := ftlretirementcontroller.CopyNext(device, ledger, 0, cut)
		if err != nil {
			t.Fatal(err)
		}
		for _, mask := range [][]bool{nil, {}, {false, false}} {
			next, gotReceipt, gotErr := ftlretirementcontroller.CopyNextExcluding(device, ledger, 0, cut, mask)
			if gotErr != nil || gotReceipt != receipt || !reflect.DeepEqual(next.Snapshot(), original.Snapshot()) || !reflect.DeepEqual(next.ReclamationSnapshot(), original.ReclamationSnapshot()) {
				t.Fatalf("mask %v parity: receipt=%+v err=%v", mask, gotReceipt, gotErr)
			}
		}
	}
}

func TestCopyNextExcludingPrecedenceAndShape(t *testing.T) {
	device, ledger, _ := newSingleLiveSource(t, 2)
	wrongWidth, err := ftlallocationretirement.New(4, 1, nil)
	if err != nil {
		t.Fatal(err)
	}
	assertExcludingRefusal(t, device, wrongWidth, -1, nandpageprogramcuts.Complete, []bool{true}, ftlretirementcontroller.ErrGeometryMismatch, "geometry precedes target and mask validation")
	assertExcludingRefusal(t, device, ledger, -1, nandpageprogramcuts.Complete, []bool{true}, ftlallocationretirement.ErrBlock, "invalid signed target precedes mask shape")
	assertExcludingRefusal(t, device, ledger, 1, nandpageprogramcuts.Complete, []bool{true}, ftlretirementcontroller.ErrNotDraining, "target lifecycle precedes mask shape")
	assertExcludingRefusal(t, device, ledger, 0, nandpageprogramcuts.Complete, []bool{true}, ftlevacuationplan.ErrInvalidBlockMask, "wrong nonempty mask refused")

	active, activeLedger, activeModel := newCase(t, 1, 4, 2, 2, 1, nil)
	active, activeModel = completeWrite(t, active, activeModel, 0, []byte{0x10, 0x11})
	active, activeModel = completeWrite(t, active, activeModel, 0, []byte{0x20, 0x21})
	activeLedger, activeModel = beginRetirement(t, activeLedger, activeModel, 0)
	active, err = active.BeginEvacuation(0)
	if err != nil {
		t.Fatal(err)
	}
	assertExcludingRefusal(t, active, activeLedger, 0, nandpageprogramcuts.Complete, []bool{true}, ftlevacuationplan.ErrInvalidBlockMask, "mask shape precedes planner source checks")
	assertExcludingRefusal(t, active, activeLedger, 0, nandpageprogramcuts.Complete, []bool{false, false}, ftlnandrelocation.ErrEvacuationActive, "planner preserves active source refusal")
}

func TestExternalFenceCombinesWithLedgerAndExcludesEveryDestination(t *testing.T) {
	device, ledger, model := newCase(t, 2, 6, 2, 2, 1, nil)
	device, model = completeWrite(t, device, model, 0, []byte{0x11, 0x12})
	device, model = completeWrite(t, device, model, 0, []byte{0x21, 0x22})
	ledger, model = beginRetirement(t, ledger, model, 0)
	ledger, model = beginRetirement(t, ledger, model, 1)
	for mask := range 8 {
		candidate := []bool{mask&1 != 0, mask&2 != 0, mask&4 != 0}
		_, gotReceipt, err := ftlretirementcontroller.CopyNextExcluding(device, ledger, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}, candidate)
		if mask&4 != 0 {
			if !errors.Is(err, ftlevacuationplan.ErrInsufficientCapacity) || gotReceipt != (ftlnandrelocation.EvacuationCopyReceipt{}) {
				t.Fatalf("mask %v did not exhaust destination: receipt=%+v err=%v", candidate, gotReceipt, err)
			}
			continue
		}
		if err != nil || gotReceipt.Move.DestinationPhysical != 4 {
			t.Fatalf("mask %v lost ledger exclusions or source allowance: receipt=%+v err=%v", candidate, gotReceipt, err)
		}
	}
}

func TestCopyNextExcludingSkipsActiveAndIncompleteDeviceDestinations(t *testing.T) {
	device, ledger, model := newCase(t, 2, 6, 2, 2, 1, nil)
	device, model = completeWrite(t, device, model, 0, []byte{0x10, 0x11})
	device, model = completeWrite(t, device, model, 0, []byte{0x20, 0x21})
	device, model = completeWrite(t, device, model, 1, []byte{0x30, 0x31})
	device, model = completeWrite(t, device, model, 1, []byte{0x40, 0x41})
	ledger, model = beginRetirement(t, ledger, model, 0)
	var err error
	device, err = device.BeginEvacuation(1)
	if err != nil {
		t.Fatal(err)
	}
	model.active, model.activeBlock = true, 1
	next, _ := compareCopyNextExcluding(t, device, ledger, model, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}, []bool{true, false, false})
	if next.Snapshot().Map.LogicalToPhysical[0] != 4 {
		t.Fatalf("active destination was not skipped: %+v", next.Snapshot().Map)
	}

	incomplete, incompleteLedger, incompleteModel := newCase(t, 2, 6, 2, 2, 1, nil)
	incomplete, incompleteModel = completeWrite(t, incomplete, incompleteModel, 0, []byte{0x10, 0x11})
	incomplete, incompleteModel = completeWrite(t, incomplete, incompleteModel, 0, []byte{0x20, 0x21})
	incomplete, incompleteModel = completeWrite(t, incomplete, incompleteModel, 1, []byte{0x30, 0x31})
	incomplete, incompleteModel = completeWrite(t, incomplete, incompleteModel, 1, []byte{0x40, 0x41})
	incompleteLedger, incompleteModel = beginRetirement(t, incompleteLedger, incompleteModel, 0)
	incomplete, err = incomplete.BeginEvacuation(1)
	if err != nil {
		t.Fatal(err)
	}
	incompleteModel.active, incompleteModel.activeBlock = true, 1
	incomplete, copyReceipt, err := incomplete.CopyNextEvacuationPage(ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	if copyReceipt.Move.SourcePhysical != 3 || copyReceipt.Move.DestinationPhysical != 4 {
		t.Fatalf("evacuation setup move = %+v", copyReceipt.Move)
	}
	incompleteModel.pages[4] = oraclePage{bytes: append([]byte(nil), incompleteModel.pages[3].bytes...), programmed: true, status: oracleLive}
	incompleteModel.pages[3].status = oracleStale
	incompleteModel.mapping[1] = 4
	incomplete, _, err = incomplete.FinishEvacuation(nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil {
		t.Fatal(err)
	}
	incompleteModel.incomplete[1] = true
	// Prefix erase leaves the second target byte programmed, but no live owner
	// remains there. The incomplete extent stays excluded as a destination.
	incompleteModel.pages[2].bytes = erased(2)
	incompleteModel.pages[2].programmed = false
	incompleteModel.pages[2].status = oracleStale
	incompleteModel.pages[3].status = oracleStale
	next, _ = compareCopyNextExcluding(t, incomplete, incompleteLedger, incompleteModel, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}, nil)
	if next.Snapshot().Map.LogicalToPhysical[0] != 5 {
		t.Fatalf("incomplete destination not skipped: map=%+v", next.Snapshot().Map)
	}
}

func TestCopyNextExcludingReplansAfterCutsAndKeepsLostAckPublication(t *testing.T) {
	device, ledger, model := newSingleLiveSource(t, 2)
	spent, _ := compareCopyNextExcluding(t, device, ledger, model, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0}, []bool{false, false})
	retry, receipt, err := ftlretirementcontroller.CopyNextExcluding(spent, ledger, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}, []bool{false, false})
	if err != nil || receipt.Move.DestinationPhysical != 3 || !receipt.Receipt.Acknowledged {
		t.Fatalf("spent-prefix retry=%+v err=%v, want next page 3", receipt, err)
	}
	if got, present, err := retry.Read(0); err != nil || !present || !bytes.Equal(got, model.pages[1].bytes) {
		t.Fatalf("retry read=%x present=%t err=%v", got, present, err)
	}

	device, ledger, _ = newSingleLiveSource(t, 2)
	published, receipt, err := ftlretirementcontroller.CopyNextExcluding(device, ledger, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia}, []bool{false, false})
	if err != nil || receipt.Move.DestinationPhysical != 2 || !receipt.Receipt.Published || receipt.Receipt.Acknowledged {
		t.Fatalf("after-media receipt=%+v err=%v", receipt, err)
	}
	if _, _, err := ftlretirementcontroller.CopyNextExcluding(published, ledger, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}, []bool{false, false}); !errors.Is(err, ftlretirementcontroller.ErrEvacuationNoLivePages) {
		t.Fatalf("lost-ack publication was copied twice: %v", err)
	}
}

func TestSeededAndFuzzedCopyNextExcluding(t *testing.T) {
	random := rand.New(rand.NewSource(0xDB05E2B2B1B1))
	for history := 0; history < 512; history++ {
		device, ledger, model := newSingleLiveSource(t, 2)
		for step := 0; step < 12; step++ {
			mask := []bool{random.Intn(2) == 1, random.Intn(2) == 1}
			cut := []ftlnandrelocation.Cut{
				{Kind: nandpageprogramcuts.BeforeAccept},
				{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
				{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1},
				{Kind: nandpageprogramcuts.AfterMedia},
				{Kind: nandpageprogramcuts.Complete},
			}[random.Intn(5)]
			device, model = compareCopyNextExcluding(t, device, ledger, model, 0, cut, mask)
		}
	}
}

func FuzzCopyNextExcludingHistory(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 4, 5, 6, 7})
	f.Add([]byte{0xFF, 0x55, 0xAA, 0x33})
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 128 {
			t.Skip()
		}
		device, ledger, model := newSingleLiveSource(t, 2)
		for index := 0; index < len(commands); index++ {
			command := commands[index]
			mask := []bool{command&0x08 != 0, command&0x10 != 0}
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
			device, model = compareCopyNextExcluding(t, device, ledger, model, 0, cut, mask)
		}
	})
}

func compareCopyNextExcluding(t *testing.T, device ftlnandrelocation.Device, ledger ftlallocationretirement.Ledger, model controllerModel, block int64, cut ftlnandrelocation.Cut, mask []bool) (ftlnandrelocation.Device, controllerModel) {
	t.Helper()
	beforeDevice, beforeLedger, beforeModel := device, ledger, model.clone()
	beforeMask := append([]bool(nil), mask...)
	wantModel, wantReceipt, wantErr := model.expectedCopyWithFence(block, cut, mask)
	gotDevice, gotReceipt, gotErr := ftlretirementcontroller.CopyNextExcluding(device, ledger, block, cut, mask)
	expectError(t, gotErr, wantErr)
	if gotReceipt != wantReceipt {
		t.Fatalf("CopyNextExcluding receipt=%+v; want %+v", gotReceipt, wantReceipt)
	}
	checkDeviceModel(t, gotDevice, wantModel)
	checkDeviceModel(t, beforeDevice, beforeModel)
	checkLedgerModel(t, ledger, beforeModel)
	if !reflect.DeepEqual(beforeLedger, ledger) || !reflect.DeepEqual(mask, beforeMask) {
		t.Fatal("copy changed borrowed ledger or caller mask")
	}
	if gotErr != nil && !reflect.DeepEqual(gotDevice, beforeDevice) {
		t.Fatalf("refusal changed device: %v", gotErr)
	}
	return gotDevice, wantModel
}

func assertExcludingRefusal(t *testing.T, device ftlnandrelocation.Device, ledger ftlallocationretirement.Ledger, block int64, cut nandpageprogramcuts.CutKind, mask []bool, want error, reason string) {
	t.Helper()
	before := device
	beforeMask := append([]bool(nil), mask...)
	got, receipt, err := ftlretirementcontroller.CopyNextExcluding(device, ledger, block, ftlnandrelocation.Cut{Kind: cut}, mask)
	if !errors.Is(err, want) || receipt != (ftlnandrelocation.EvacuationCopyReceipt{}) || !reflect.DeepEqual(got, before) || !reflect.DeepEqual(mask, beforeMask) {
		t.Fatalf("%s: receipt=%+v err=%v", reason, receipt, err)
	}
}
