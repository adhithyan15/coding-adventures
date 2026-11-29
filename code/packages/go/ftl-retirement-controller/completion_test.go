package ftlretirementcontroller_test

import (
	"bytes"
	"errors"
	"math/rand"
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlretirementcontroller "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-retirement-controller"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func expectedComplete(model controllerModel, block int64) (controllerModel, error) {
	if block < 0 || block >= int64(len(model.ledger)) {
		return model, ftlallocationretirement.ErrBlock
	}
	status := model.ledger[int(block)]
	switch status {
	case ftlallocationretirement.FactoryBad:
		return model, ftlretirementcontroller.ErrFactoryBad
	case ftlallocationretirement.Available:
		return model, ftlretirementcontroller.ErrNotDraining
	case ftlallocationretirement.Draining, ftlallocationretirement.Retired:
	default:
		return model, ftlretirementcontroller.ErrNotDraining
	}
	first := int(block * model.pagesPerBlock)
	last := first + int(model.pagesPerBlock)
	for physical := first; physical < last; physical++ {
		if model.pages[physical].status == oracleLive {
			return model, ftlretirementcontroller.ErrBlockOccupied
		}
	}
	next := model.clone()
	if status == ftlallocationretirement.Draining {
		next.ledger[int(block)] = ftlallocationretirement.Retired
	}
	return next, nil
}

func compareComplete(t *testing.T, device ftlnandrelocation.Device, ledger ftlallocationretirement.Ledger, model controllerModel, block int64) (ftlallocationretirement.Ledger, controllerModel) {
	t.Helper()
	beforeDevice := device
	beforeLedger := ledger
	beforeModel := model.clone()
	wantModel, wantError := expectedComplete(model, block)
	gotLedger, gotError := ftlretirementcontroller.Complete(device, ledger, block)
	expectError(t, gotError, wantError)
	checkDeviceModel(t, device, beforeModel)
	if !reflect.DeepEqual(device, beforeDevice) {
		t.Fatal("Complete changed the device value")
	}
	checkLedgerModel(t, beforeLedger, beforeModel)
	if !reflect.DeepEqual(ledger, beforeLedger) {
		t.Fatal("Complete changed the input ledger value")
	}
	checkLedgerModel(t, gotLedger, wantModel)
	if gotError != nil && !reflect.DeepEqual(gotLedger, beforeLedger) {
		t.Fatalf("refusal %v changed the ledger", gotError)
	}
	return gotLedger, wantModel
}

func TestCompletePrecedenceAndTypedRefusals(t *testing.T) {
	var zeroDevice ftlnandrelocation.Device
	var zeroLedger ftlallocationretirement.Ledger
	assertCompleteRefusal(t, zeroDevice, zeroLedger, -1, ftlallocationretirement.ErrUnconfigured, "ledger configuration precedes device geometry")

	device, ledger, model := newCase(t, 2, 8, 1, 2, 1, []int64{3})
	device, model = completeWrite(t, device, model, 0, []byte{0x41})
	ledger, model = beginRetirement(t, ledger, model, 0)
	assertCompleteRefusal(t, device, ledger, 0, ftlretirementcontroller.ErrBlockOccupied, "draining block with a live page")

	_, _ = compareComplete(t, device, ledger, model, 1)
	assertCompleteRefusal(t, device, ledger, -1, ftlallocationretirement.ErrBlock, "matching geometry checks address")

	availableDevice, availableLedger, availableModel := newCase(t, 1, 8, 1, 2, 0, nil)
	for page := 0; page < 3; page++ {
		availableDevice, availableModel = completeWrite(t, availableDevice, availableModel, 0, []byte{byte(page + 9)})
	}
	if live, err := availableDevice.LivePagesInBlock(1); err != nil || live != 1 {
		t.Fatalf("available-block setup has live count=%d error=%v; want one live page", live, err)
	}
	assertCompleteRefusal(t, availableDevice, availableLedger, 1, ftlretirementcontroller.ErrNotDraining, "available block precedes occupancy")

	factoryDevice, factoryLedger, factoryModel := newCase(t, 1, 8, 1, 2, 0, []int64{3})
	for page := 0; page < 7; page++ {
		factoryDevice, factoryModel = completeWrite(t, factoryDevice, factoryModel, 0, []byte{byte(page + 1)})
	}
	if live, err := factoryDevice.LivePagesInBlock(3); err != nil || live != 1 {
		t.Fatalf("factory-bad setup has live count=%d error=%v; want one live page", live, err)
	}
	assertCompleteRefusal(t, factoryDevice, factoryLedger, 3, ftlretirementcontroller.ErrFactoryBad, "factory bad precedes occupancy")

	legacy, err := ftlnandrelocation.New(2, 8, 1)
	if err != nil {
		t.Fatal(err)
	}
	assertCompleteRefusal(t, legacy, ledger, -1, ftlretirementcontroller.ErrGeometryMismatch, "device profile mismatch precedes address")

	wrongWidth, err := ftlallocationretirement.New(8, 4, nil)
	if err != nil {
		t.Fatal(err)
	}
	assertCompleteRefusal(t, device, wrongWidth, -1, ftlretirementcontroller.ErrGeometryMismatch, "ledger width mismatch precedes address")
}

func assertCompleteRefusal(t *testing.T, device ftlnandrelocation.Device, ledger ftlallocationretirement.Ledger, block int64, want error, witness string) {
	t.Helper()
	beforeDevice := device
	beforeLedger := ledger
	got, err := ftlretirementcontroller.Complete(device, ledger, block)
	if !errors.Is(err, want) || !reflect.DeepEqual(got, beforeLedger) || !reflect.DeepEqual(device, beforeDevice) {
		t.Fatalf("%s: ledger changed or got error %v, want %v", witness, err, want)
	}
}

func TestCompleteDrainsMultipleBlocksAndPreservesPhysicalEraseFence(t *testing.T) {
	device, ledger, model := newCase(t, 4, 12, 2, 2, 1, []int64{5})
	for logical, data := range [][]byte{{0x10, 0x11}, {0x20, 0x21}, {0x30, 0x31}, {0x40, 0x41}} {
		device, model = completeWrite(t, device, model, int64(logical), data)
	}
	device, model = completeWrite(t, device, model, 0, []byte{0xff, 0xff})
	device, model = completeWrite(t, device, model, 1, []byte{0x55, 0x56})
	ledger, model = beginRetirement(t, ledger, model, 0)
	ledger, model = beginRetirement(t, ledger, model, 1)

	// Block zero's last live page moves to block two. Its completion is then
	// purely a ledger transition and leaves stale bytes in the source extent.
	device, model = compareCopyNext(t, device, ledger, model, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	beforeEraseSnapshot := device.Snapshot()
	ledger, model = compareComplete(t, device, ledger, model, 0)
	if !bytes.Equal(beforeEraseSnapshot.Pages[0].Bytes, []byte{0x10, 0x11}) {
		t.Fatalf("completion unexpectedly changed stale media bytes: %x", beforeEraseSnapshot.Pages[0].Bytes)
	}
	assertCompleteRefusal(t, device, ledger, 1, ftlretirementcontroller.ErrBlockOccupied, "second draining block remains occupied")

	for {
		live := int64(0)
		first := int(1 * model.pagesPerBlock)
		for page := first; page < first+int(model.pagesPerBlock); page++ {
			if model.pages[page].status == oracleLive {
				live++
			}
		}
		if live == 0 {
			break
		}
		device, model = compareCopyNext(t, device, ledger, model, 1, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	}
	ledger, model = compareComplete(t, device, ledger, model, 1)
	ledger, model = compareComplete(t, device, ledger, model, 0) // idempotent empty completion

	device, eraseReceipt, err := device.EraseBlock(0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if err != nil || !eraseReceipt.Released || !eraseReceipt.Acknowledged {
		t.Fatalf("physical erase receipt=%+v error=%v", eraseReceipt, err)
	}
	model.completed[0]++
	for page := 0; page < int(model.pagesPerBlock); page++ {
		model.pages[page] = oraclePage{bytes: erased(model.pageSize), status: oracleFree}
	}
	checkDeviceModel(t, device, model)
	ledger, model = compareComplete(t, device, ledger, model, 0)
	_, fence, err := ledger.BlockFence()
	if err != nil || !fence[0] {
		t.Fatalf("retired block lost allocation fence after physical erase: fence=%v error=%v", fence, err)
	}
	device, receipt, err := device.WriteExcluding(0, []byte{0x77, 0x78}, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}, fencePages(fence, model.pagesPerBlock, len(model.pages)))
	if err != nil || receipt.Physical < model.pagesPerBlock {
		t.Fatalf("retired extent was reused after erase: receipt=%+v error=%v", receipt, err)
	}
}

func fencePages(blocks []bool, pagesPerBlock int64, pageCount int) []bool {
	result := make([]bool, pageCount)
	for block, excluded := range blocks {
		if excluded {
			for page := int64(block) * pagesPerBlock; page < int64(block+1)*pagesPerBlock; page++ {
				result[int(page)] = true
			}
		}
	}
	return result
}

func TestCompleteRetiredOccupiedBlockStillRefuses(t *testing.T) {
	device, ledger, _ := newCase(t, 1, 4, 1, 2, 0, nil)
	var err error
	ledger, err = ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	ledger, err = ledger.CompleteRetirement(0, ftlallocationretirement.Occupancy{})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.Write(0, []byte{0x33}, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	assertCompleteRefusal(t, device, ledger, 0, ftlretirementcontroller.ErrBlockOccupied, "retired block with a newly observed live page")
}

func TestSeededCompletionHistoriesMatchIndependentOwnershipModel(t *testing.T) {
	random := rand.New(rand.NewSource(0x5d05d2b2c2))
	transitions := 0
	for seed := 0; seed < 512; seed++ {
		device, ledger, model := newCase(t, 3, 12, 2, 2, uint64(seed%2), []int64{5})
		for write := 0; write < 5; write++ {
			logical := int64(random.Intn(3))
			payload := []byte{byte(seed + write), byte(seed >> 2)}
			device, model = completeWrite(t, device, model, logical, payload)
		}
		ledger, model = beginRetirement(t, ledger, model, 0)
		ledger, model = beginRetirement(t, ledger, model, 1)
		for _, block := range []int64{0, 1, 0, 1} {
			ledger, model = compareComplete(t, device, ledger, model, block)
			transitions++
		}
	}
	if transitions != 2_048 {
		t.Fatalf("completion history transitions=%d; want 2048", transitions)
	}
	t.Logf("fixed-seed ownership model checked %d completion attempts", transitions)
}

func FuzzCompleteRetirementHistory(f *testing.F) {
	f.Add([]byte{0, 1, 2, 0, 1})
	f.Add([]byte{4, 4, 3, 2, 1, 0})
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 64 {
			return
		}
		device, ledger, model := newCase(t, 2, 8, 1, 2, 0, nil)
		for index, command := range commands {
			if index == 5 {
				break
			}
			logical := int64(command % 2)
			device, model = completeWrite(t, device, model, logical, []byte{byte(index + 1)})
		}
		for block := int64(0); block < 4; block++ {
			ledger, model = beginRetirement(t, ledger, model, block)
		}
		for index, command := range commands {
			block := int64(command % 4)
			ledger, model = compareComplete(t, device, ledger, model, block)
			if index%7 == 0 {
				ledger, model = compareComplete(t, device, ledger, model, block)
			}
		}
	})
}
