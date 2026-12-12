package ftlretirementcontroller_test

import (
	"math/rand"
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlreadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-read-faults"
	ftlretirementcontroller "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-retirement-controller"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func compareApplyFencedLoss(
	t *testing.T,
	device ftlnandrelocation.Device,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	model controllerModel,
	logical int64,
) (ftlnandrelocation.Device, controllerModel, bool) {
	t.Helper()
	claim, prepared, err := ftlreadfaults.PrepareLoss(device, profile, logical)
	if err != nil {
		t.Fatalf("PrepareLoss(%d): %v", logical, err)
	}
	var wantErr error
	wantRecord := ftlretirementcontroller.LossRecord{}
	wantModel := model.clone()
	if !prepared {
		wantErr = ftlreadfaults.ErrLossClaimStale
	} else {
		owner := claim.Owner()
		if owner.Logical != logical || model.mapping[int(logical)] != owner.Physical {
			t.Fatalf("claim owner %+v disagrees with model mapping %v", owner, model.mapping)
		}
		block := owner.Physical / model.pagesPerBlock
		switch model.ledger[int(block)] {
		case ftlallocationretirement.FactoryBad:
			wantErr = ftlretirementcontroller.ErrFactoryBad
		case ftlallocationretirement.Draining:
			wantRecord = ftlretirementcontroller.LossRecord{
				Block: block, Logical: owner.Logical, Physical: owner.Physical,
				CompletedErases: model.completed[int(block)],
			}
			wantModel.mapping[int(logical)] = -1
			wantModel.pages[int(owner.Physical)].status = oracleStale
		default:
			wantErr = ftlretirementcontroller.ErrNotDraining
		}
	}

	beforeDevice, beforeLedger := device.Snapshot(), ledger
	beforeBlocks, beforeProfile := device.ReclamationSnapshot(), profile.UnavailableBlocks()
	gotDevice, gotRecord, gotErr := ftlretirementcontroller.ApplyFencedLoss(device, ledger, profile, claim)
	expectError(t, gotErr, wantErr)
	if gotRecord != wantRecord {
		t.Fatalf("ApplyFencedLoss record=%+v want=%+v", gotRecord, wantRecord)
	}
	if !reflect.DeepEqual(device.Snapshot(), beforeDevice) || !reflect.DeepEqual(device.ReclamationSnapshot(), beforeBlocks) || !reflect.DeepEqual(ledger, beforeLedger) || !reflect.DeepEqual(profile.UnavailableBlocks(), beforeProfile) {
		t.Fatal("ApplyFencedLoss changed a caller input")
	}
	if gotErr != nil {
		if gotRecord != (ftlretirementcontroller.LossRecord{}) || !reflect.DeepEqual(gotDevice, device) {
			t.Fatalf("refusal %v changed device or returned record %+v", gotErr, gotRecord)
		}
		checkDeviceModel(t, device, model)
		checkLedgerModel(t, ledger, model)
		return device, model, false
	}
	checkDeviceModel(t, gotDevice, wantModel)
	checkLedgerModel(t, ledger, model)
	return gotDevice, wantModel, true
}

func TestApplyFencedLossUsesExactPrecedenceAndZeroRefusals(t *testing.T) {
	var zeroDevice ftlnandrelocation.Device
	var zeroLedger ftlallocationretirement.Ledger
	var zeroProfile nandinservicereadfaults.Profile
	if got, record, err := ftlretirementcontroller.ApplyFencedLoss(zeroDevice, zeroLedger, zeroProfile, ftlreadfaults.LossClaim{}); !reflect.DeepEqual(got, zeroDevice) || record != (ftlretirementcontroller.LossRecord{}) || err != ftlallocationretirement.ErrUnconfigured {
		t.Fatalf("zero input precedence: record=%+v error=%v", record, err)
	}
	configuredDevice, err := ftlnandrelocation.NewWithEraseBlocks(1, 4, 1, 2, 1)
	if err != nil {
		t.Fatal(err)
	}
	wrongWidthLedger, err := ftlallocationretirement.New(4, 1, nil)
	if err != nil {
		t.Fatal(err)
	}
	if got, record, err := ftlretirementcontroller.ApplyFencedLoss(configuredDevice, wrongWidthLedger, zeroProfile, ftlreadfaults.LossClaim{}); err != ftlretirementcontroller.ErrGeometryMismatch || record != (ftlretirementcontroller.LossRecord{}) || !reflect.DeepEqual(got.Snapshot(), configuredDevice.Snapshot()) {
		t.Fatalf("geometry must precede invalid claim: record=%+v error=%v", record, err)
	}

	device, ledger, model := newCase(t, 1, 6, 1, 2, 2, []int64{2})
	device, model = completeWrite(t, device, model, 0, []byte{0x44})
	profile, err := nandinservicereadfaults.New(3, 2)
	if err != nil {
		t.Fatal(err)
	}
	profile, err = profile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	claim, prepared, err := ftlreadfaults.PrepareLoss(device, profile, 0)
	if err != nil || !prepared {
		t.Fatalf("claim setup=%+v/%t/%v", claim.Owner(), prepared, err)
	}
	before := device.Snapshot()
	beforeLedger := ledger
	if got, record, err := ftlretirementcontroller.ApplyFencedLoss(device, ledger, profile, claim); record != (ftlretirementcontroller.LossRecord{}) || err != ftlretirementcontroller.ErrNotDraining || !reflect.DeepEqual(got.Snapshot(), before) || !reflect.DeepEqual(ledger, beforeLedger) {
		t.Fatalf("available status precedence: record=%+v error=%v", record, err)
	}
	ledger, model = beginRetirement(t, ledger, model, 0)
	profileMismatch, err := nandinservicereadfaults.New(2, 2)
	if err != nil {
		t.Fatal(err)
	}
	if got, record, err := ftlretirementcontroller.ApplyFencedLoss(device, ledger, profileMismatch, claim); record != (ftlretirementcontroller.LossRecord{}) || err != ftlreadfaults.ErrGeometryMismatch || !reflect.DeepEqual(got.Snapshot(), before) {
		t.Fatalf("adapter geometry precedes draining status: record=%+v error=%v", record, err)
	}
	readable, err := nandinservicereadfaults.New(3, 2)
	if err != nil {
		t.Fatal(err)
	}
	if got, record, err := ftlretirementcontroller.ApplyFencedLoss(device, ledger, readable, claim); record != (ftlretirementcontroller.LossRecord{}) || err != ftlreadfaults.ErrLossBlockReadable || !reflect.DeepEqual(got.Snapshot(), before) {
		t.Fatalf("readable claim refusal: record=%+v error=%v", record, err)
	}

	factoryDevice, factoryLedger, factoryModel := newCase(t, 1, 6, 1, 2, 1, []int64{0})
	factoryDevice, factoryModel = completeWrite(t, factoryDevice, factoryModel, 0, []byte{0x55})
	factoryProfile, err := nandinservicereadfaults.New(3, 2)
	if err != nil {
		t.Fatal(err)
	}
	factoryProfile, err = factoryProfile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	factoryClaim, prepared, err := ftlreadfaults.PrepareLoss(factoryDevice, factoryProfile, 0)
	if err != nil || !prepared {
		t.Fatalf("factory claim setup=%+v/%t/%v", factoryClaim.Owner(), prepared, err)
	}
	got, record, err := ftlretirementcontroller.ApplyFencedLoss(factoryDevice, factoryLedger, factoryProfile, factoryClaim)
	if record != (ftlretirementcontroller.LossRecord{}) || err != ftlretirementcontroller.ErrFactoryBad || !reflect.DeepEqual(got.Snapshot(), factoryDevice.Snapshot()) {
		t.Fatalf("factory status refusal: record=%+v error=%v", record, err)
	}
}

func TestApplyFencedLossRecordsProgressAndKeepsAllocationFence(t *testing.T) {
	device, ledger, model := newCase(t, 2, 8, 1, 2, 2, nil)
	for _, command := range []struct {
		logical int64
		value   byte
	}{{0, 0x30}, {1, 0x31}, {0, 0x32}, {1, 0x33}, {0, 0x34}, {1, 0x35}} {
		device, model = completeWrite(t, device, model, command.logical, []byte{command.value})
	}
	// Rewrites leave block one's pages stale. A completed erase advances its
	// physical counter before a new publication lands there.
	device, receipt, err := device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
	if err != nil || !receipt.Released || receipt.Acknowledged {
		t.Fatalf("setup completed erase=%+v/%v", receipt, err)
	}
	model.completed[1]++
	model.pages[2] = oraclePage{bytes: erased(model.pageSize), status: oracleFree}
	model.pages[3] = oraclePage{bytes: erased(model.pageSize), status: oracleFree}
	checkDeviceModel(t, device, model)
	device, model = completeWrite(t, device, model, 0, []byte{0x7a})
	if model.mapping[0] != 2 {
		t.Fatalf("test owner at physical %d; want block-one page 2", model.mapping[0])
	}
	ledger, model = beginRetirement(t, ledger, model, 1)
	profile, err := nandinservicereadfaults.New(4, 2)
	if err != nil {
		t.Fatal(err)
	}
	profile, err = profile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}

	originalClaim, prepared, err := ftlreadfaults.PrepareLoss(device, profile, 0)
	if err != nil || !prepared {
		t.Fatalf("pre-loss claim: prepared=%t error=%v", prepared, err)
	}
	device, model, accepted := compareApplyFencedLoss(t, device, ledger, profile, model, 0)
	if !accepted {
		t.Fatal("valid draining loss was refused")
	}
	if got, record, err := ftlretirementcontroller.ApplyFencedLoss(device, ledger, profile, originalClaim); err != ftlreadfaults.ErrLossClaimStale || record != (ftlretirementcontroller.LossRecord{}) || !reflect.DeepEqual(got.Snapshot(), device.Snapshot()) {
		t.Fatalf("retry after loss: record=%+v error=%v", record, err)
	}
	if model.mapping[0] != -1 || model.pages[2].status != oracleStale || model.completed[1] != 1 {
		t.Fatalf("applied model state mapping=%v physical=%+v completed=%v", model.mapping, model.pages[2], model.completed)
	}
	status, err := ledger.Status(1)
	if err != nil || status != ftlallocationretirement.Draining {
		t.Fatalf("ledger status after loss=%v/%v", status, err)
	}
	device, model = writeWithLedgerFence(t, device, ledger, model, 0, []byte{0x6b})
	checkLedgerModel(t, ledger, model)
}

func TestApplyFencedLossPreservesOtherOwnersAndRejectsSiblingClaims(t *testing.T) {
	device, ledger, model := newCase(t, 2, 8, 1, 2, 1, nil)
	device, model = completeWrite(t, device, model, 0, []byte{0x10})
	device, model = completeWrite(t, device, model, 1, []byte{0x20})
	ledger, model = beginRetirement(t, ledger, model, 0)
	profile, err := nandinservicereadfaults.New(4, 2)
	if err != nil {
		t.Fatal(err)
	}
	profile, err = profile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	device, model, accepted := compareApplyFencedLoss(t, device, ledger, profile, model, 0)
	if !accepted || model.mapping[1] != 1 || model.pages[1].status != oracleLive {
		t.Fatal("loss of one owner changed its sibling")
	}

	base, siblingLedger, _ := newCase(t, 1, 6, 1, 2, 1, nil)
	left, _, err := base.Write(0, []byte{0x33}, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	right, _, err := base.Write(0, []byte{0x33}, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	siblingLedger, err = siblingLedger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	siblingProfile, err := nandinservicereadfaults.New(3, 2)
	if err != nil {
		t.Fatal(err)
	}
	siblingProfile, err = siblingProfile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	leftClaim, prepared, err := ftlreadfaults.PrepareLoss(left, siblingProfile, 0)
	if err != nil || !prepared {
		t.Fatalf("left claim=%+v/%t/%v", leftClaim.Owner(), prepared, err)
	}
	got, record, err := ftlretirementcontroller.ApplyFencedLoss(right, siblingLedger, siblingProfile, leftClaim)
	if err != ftlreadfaults.ErrLossClaimStale || record != (ftlretirementcontroller.LossRecord{}) || !reflect.DeepEqual(got.Snapshot(), right.Snapshot()) {
		t.Fatalf("sibling claim applied: record=%+v error=%v", record, err)
	}
}

func TestApplyFencedLossBoundedAndSeededHistories(t *testing.T) {
	permutations := 0
	accepted := 0
	var enumerate func(prefix []byte, remaining []byte)
	enumerate = func(prefix []byte, remaining []byte) {
		if len(remaining) == 0 {
			permutations++
			accepted += runLossHistory(t, prefix)
			return
		}
		for index, command := range remaining {
			nextPrefix := append(append([]byte(nil), prefix...), command)
			nextRemaining := append([]byte(nil), remaining[:index]...)
			nextRemaining = append(nextRemaining, remaining[index+1:]...)
			enumerate(nextPrefix, nextRemaining)
		}
	}
	enumerate(nil, []byte{0, 1, 2, 3})
	if permutations != 24 || accepted != 3 {
		t.Fatalf("bounded command histories=%d accepted losses=%d; want 24 and 3", permutations, accepted)
	}
	const seed int64 = 0xD05D2C6B2B2
	random := rand.New(rand.NewSource(seed))
	seededAccepted := 0
	for history := 0; history < 128; history++ {
		commands := make([]byte, 48)
		for index := range commands {
			commands[index] = byte(random.Intn(256))
		}
		seededAccepted += runLossHistory(t, commands)
	}
	if seededAccepted == 0 {
		t.Fatal("fixed-seed histories did not admit any loss")
	}
	t.Logf("checked 24 bounded four-command histories (3 accepted) and 128 seeded 48-command histories (%d accepted)", seededAccepted)
}

func runLossHistory(t *testing.T, commands []byte) int {
	t.Helper()
	device, ledger, model := newCase(t, 2, 8, 1, 2, 1, nil)
	profile, err := nandinservicereadfaults.New(4, 2)
	if err != nil {
		t.Fatal(err)
	}
	unavailable := make([]bool, 4)
	accepted := 0
	for index, command := range commands {
		block := int64((command >> 3) & 3)
		logical := int64((command >> 2) & 1)
		switch command & 3 {
		case 0:
			payload := []byte{byte(index + 1)}
			device, model = writeWithLedgerFence(t, device, ledger, model, logical, payload)
		case 1:
			if !unavailable[block] {
				profile, err = profile.MarkUnavailable(int(block))
				if err != nil {
					t.Fatal(err)
				}
				unavailable[block] = true
			}
		case 2:
			if model.ledger[int(block)] != ftlallocationretirement.FactoryBad && model.ledger[int(block)] != ftlallocationretirement.Retired {
				ledger, model = beginRetirement(t, ledger, model, block)
			}
		case 3:
			var applied bool
			device, model, applied = compareApplyFencedLoss(t, device, ledger, profile, model, logical)
			if applied {
				accepted++
			}
		}
		checkDeviceModel(t, device, model)
		checkLedgerModel(t, ledger, model)
	}
	return accepted
}

func writeWithLedgerFence(
	t *testing.T,
	device ftlnandrelocation.Device,
	ledger ftlallocationretirement.Ledger,
	model controllerModel,
	logical int64,
	payload []byte,
) (ftlnandrelocation.Device, controllerModel) {
	t.Helper()
	mask, err := ledger.ExcludedPages()
	if err != nil {
		t.Fatal(err)
	}
	physical := -1
	for index, page := range model.pages {
		if page.status == oracleFree && model.ledger[index/int(model.pagesPerBlock)] == ftlallocationretirement.Available {
			physical = index
			break
		}
	}
	if physical < 0 {
		return device, model
	}
	next, receipt, err := device.WriteExcluding(logical, payload, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}, mask)
	if err != nil || receipt != (ftlnandrelocation.Receipt{Physical: int64(physical), Published: true, Acknowledged: true}) {
		t.Fatalf("fenced history write=%+v/%v want physical %d", receipt, err, physical)
	}
	want := model.clone()
	if old := want.mapping[int(logical)]; old >= 0 {
		want.pages[int(old)].status = oracleStale
	}
	want.mapping[int(logical)] = int64(physical)
	want.pages[physical] = oraclePage{bytes: append([]byte(nil), payload...), programmed: true, status: oracleLive}
	checkDeviceModel(t, next, want)
	checkDeviceModel(t, device, model)
	return next, want
}

func FuzzApplyFencedLossHistories(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 0, 3, 2, 1, 3, 0})
	f.Add([]byte{1, 2, 0, 3, 1, 0, 3, 2, 3, 1})
	f.Add([]byte{0, 1, 2, 3, 0x04, 0x08, 0x0c})
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 64 {
			t.Skip()
		}
		runLossHistory(t, commands)
	})
}

func TestApplyFencedLossOnActiveEvacuationKeepsProgressAndRecord(t *testing.T) {
	device, ledger, model := newCase(t, 2, 8, 1, 2, 1, nil)
	device, model = completeWrite(t, device, model, 0, []byte{0x11})
	device, model = completeWrite(t, device, model, 1, []byte{0x22})
	device, model = completeWrite(t, device, model, 0, []byte{0x33})
	device, err := device.BeginEvacuation(0)
	if err != nil {
		t.Fatal(err)
	}
	model.active, model.activeBlock = true, 0
	ledger, model = beginRetirement(t, ledger, model, 0)
	profile, err := nandinservicereadfaults.New(4, 2)
	if err != nil {
		t.Fatal(err)
	}
	profile, err = profile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	before, active := device.EvacuationProgress()
	device, model, accepted := compareApplyFencedLoss(t, device, ledger, profile, model, 1)
	after, stillActive := device.EvacuationProgress()
	if !accepted || !active || !stillActive || before.Block != after.Block || before.RemainingLivePages != 1 || after.RemainingLivePages != 0 {
		t.Fatalf("active progress before=%+v after=%+v accepted=%t", before, after, accepted)
	}
}

func TestApplyFencedLossChecksProfileBeforeLedgerLifecycle(t *testing.T) {
	device, ledger, model := newCase(t, 1, 4, 1, 2, 1, nil)
	device, model = completeWrite(t, device, model, 0, []byte{0x45})
	checkDeviceModel(t, device, model)
	ledger, model = beginRetirement(t, ledger, model, 0)
	profile, err := nandinservicereadfaults.New(2, 2)
	if err != nil {
		t.Fatal(err)
	}
	claim, prepared, err := ftlreadfaults.PrepareLoss(device, profile, 0)
	if err != nil || prepared {
		t.Fatalf("readable profile claim=%+v/%t/%v", claim.Owner(), prepared, err)
	}
	got, record, err := ftlretirementcontroller.ApplyFencedLoss(device, ledger, profile, claim)
	if err != ftlreadfaults.ErrLossClaimStale || record != (ftlretirementcontroller.LossRecord{}) || !reflect.DeepEqual(got.Snapshot(), device.Snapshot()) {
		t.Fatalf("claim validation must precede status: record=%+v error=%v", record, err)
	}
}

func TestApplyFencedLossRejectsReplacedAndRetiredClaims(t *testing.T) {
	device, ledger, _ := newCase(t, 1, 4, 1, 2, 1, nil)
	device, _, err := device.Write(0, []byte{0x5a}, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	profile, err := nandinservicereadfaults.New(2, 2)
	if err != nil {
		t.Fatal(err)
	}
	profile, err = profile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	claim, prepared, err := ftlreadfaults.PrepareLoss(device, profile, 0)
	if err != nil || !prepared {
		t.Fatalf("claim setup: prepared=%t error=%v", prepared, err)
	}
	ledger, err = ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	replaced, _, err := device.Write(0, []byte{0x6b}, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	if got, record, err := ftlretirementcontroller.ApplyFencedLoss(replaced, ledger, profile, claim); err != ftlreadfaults.ErrLossClaimStale || record != (ftlretirementcontroller.LossRecord{}) || !reflect.DeepEqual(got.Snapshot(), replaced.Snapshot()) {
		t.Fatalf("replacement did not stale the claim: record=%+v error=%v", record, err)
	}
	retired, err := ledger.CompleteRetirement(0, ftlallocationretirement.Occupancy{LivePages: 0})
	if err != nil {
		t.Fatal(err)
	}
	// The replacement remains the current owner but a retired block cannot
	// accept another disposition, even though the fault profile is marked.
	currentClaim, prepared, err := ftlreadfaults.PrepareLoss(replaced, profile, 0)
	if err != nil || !prepared {
		t.Fatalf("replacement claim: prepared=%t error=%v", prepared, err)
	}
	if got, record, err := ftlretirementcontroller.ApplyFencedLoss(replaced, retired, profile, currentClaim); err != ftlretirementcontroller.ErrNotDraining || record != (ftlretirementcontroller.LossRecord{}) || !reflect.DeepEqual(got.Snapshot(), replaced.Snapshot()) {
		t.Fatalf("retired block refusal: record=%+v error=%v", record, err)
	}
}
