package ftlmetadatadevice

import (
	"errors"
	"math/rand"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlevacuationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-evacuation-plan"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestProtectedDataEvacuationPrefixShortageAndPolicyChange(t *testing.T) {
	layout, ledger, _ := newMetadataStack(t, 3, 6, 2, []int64{1})
	device := dataEvacuationSource(t)
	before := device.Snapshot()
	active, err := BeginDataEvacuation(device, layout, ledger, 0)
	progress, isActive := active.EvacuationProgress()
	if err != nil || !isActive || progress.Block != 0 {
		t.Fatalf("begin protected data evacuation: %v", err)
	}
	if !sameSnapshot(device.Snapshot(), before) {
		t.Fatal("begin changed predecessor")
	}

	spent, first, err := CopyNextDataEvacuationPage(active, layout, ledger, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	if err != nil || first.Move != (ftlevacuationplan.Copy{Logical: 0, SourcePhysical: 1, DestinationPhysical: 5}) {
		t.Fatalf("six-page prefix receipt=%+v err=%v", first, err)
	}
	if spent.Snapshot().Map.PhysicalStatus[5] != ftlpagemap.Stale || spent.Snapshot().Map.LogicalToPhysical[0] != 1 {
		t.Fatal("prefix did not spend physical page five while preserving its source owner")
	}
	spentBefore := spent.Snapshot()
	if got, receipt, err := CopyNextDataEvacuationPage(spent, layout, ledger, completeCut()); !errors.Is(err, ftlevacuationplan.ErrInsufficientCapacity) || receipt != (ftlnandrelocation.EvacuationCopyReceipt{}) || !sameSnapshot(got.Snapshot(), spentBefore) {
		t.Fatalf("retry under reserved pages 2/3 receipt=%+v err=%v", receipt, err)
	}

	openLayout, _, _ := newMetadataStack(t, 3, 6, 2, []int64{2})
	replanned, receipt, err := CopyNextDataEvacuationPage(spent, openLayout, ledger, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if err != nil || receipt.Move.DestinationPhysical != 2 || receipt.Receipt.Acknowledged || !receipt.Receipt.Published {
		t.Fatalf("replanned policy change receipt=%+v err=%v", receipt, err)
	}
	if spent.Snapshot().Map.LogicalToPhysical[0] != 1 || !sameSnapshot(spent.Snapshot(), spentBefore) {
		t.Fatal("replanned copy mutated the retained prefix predecessor")
	}
	got, _, err := FinishDataEvacuation(replanned, openLayout, ledger, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
	if err != nil {
		t.Fatalf("lost-ack finish failed to release the active target: %v", err)
	}
	if _, active := got.EvacuationProgress(); active {
		t.Fatal("lost-ack finish retained the active target")
	}
}

func TestProtectedDataEvacuationForwardsEveryCopyAndEraseCut(t *testing.T) {
	layout, ledger, _ := newMetadataStack(t, 3, 6, 2, []int64{1})
	active, err := BeginDataEvacuation(dataEvacuationSource(t), layout, ledger, 0)
	if err != nil {
		t.Fatal(err)
	}
	cuts := []ftlnandrelocation.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1},
		{Kind: nandpageprogramcuts.AfterMedia},
		{Kind: nandpageprogramcuts.Complete},
		{Kind: nandpageprogramcuts.CutKind(255)},
	}
	for _, cut := range cuts {
		before := active.Snapshot()
		fences, err := observeDeviceFences(active, layout, ledger)
		if err != nil {
			t.Fatal(err)
		}
		want, wantReceipt, wantErr := active.CopyNextEvacuationPageExcluding(cut, fences.DataExcluded)
		got, gotReceipt, gotErr := CopyNextDataEvacuationPage(active, layout, ledger, cut)
		if !sameDevice(t, got, want) || gotErr != wantErr || gotReceipt != wantReceipt {
			t.Fatalf("copy cut %+v got=%+v/%v want=%+v/%v", cut, gotReceipt, gotErr, wantReceipt, wantErr)
		}
		if !sameSnapshot(active.Snapshot(), before) {
			t.Fatalf("copy cut %+v mutated predecessor", cut)
		}
	}

	// Finish every cut from a drained active target and compare the wrapper to
	// the raw media transition under the same explicit current policy.
	drained, receipt, err := CopyNextDataEvacuationPage(active, layout, ledger, completeCut())
	if err != nil || receipt.Move.DestinationPhysical != 5 {
		t.Fatalf("drain source=%+v/%v", receipt, err)
	}
	if progress, active := drained.EvacuationProgress(); !active || progress.RemainingLivePages != 0 {
		t.Fatalf("drained active source=%+v/%t", progress, active)
	}
	eraseCuts := []ftlnandrelocation.EraseCut{
		{Kind: nandblockerasecuts.BeforeAccept},
		{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0},
		{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1},
		{Kind: nandblockerasecuts.AfterMedia},
		{Kind: nandblockerasecuts.Complete},
		{Kind: nandblockerasecuts.CutKind(255)},
	}
	for _, cut := range eraseCuts {
		before := drained.Snapshot()
		want, wantReceipt, wantErr := drained.FinishEvacuation(cut)
		got, gotReceipt, gotErr := FinishDataEvacuation(drained, layout, ledger, cut)
		if !sameDevice(t, got, want) || gotErr != wantErr || gotReceipt != wantReceipt {
			t.Fatalf("finish cut %+v got=%+v/%v want=%+v/%v", cut, gotReceipt, gotErr, wantReceipt, wantErr)
		}
		if !sameSnapshot(drained.Snapshot(), before) {
			t.Fatalf("finish cut %+v mutated predecessor", cut)
		}
	}
}

func TestProtectedDataEvacuationCompositionSourceAndTargetPrecedence(t *testing.T) {
	baseLayout, ledger, _ := newMetadataStack(t, 3, 6, 2, []int64{1})
	device := dataEvacuationSource(t)
	var noLayout ftlmetadatalayout.Layout
	var noLedger ftlallocationretirement.Ledger
	wrongGeometry := newMetadataDevice(t, 1, 8, 2)
	for _, test := range []struct {
		name   string
		device ftlnandrelocation.Device
		layout ftlmetadatalayout.Layout
		ledger ftlallocationretirement.Ledger
		block  int64
		want   error
	}{
		{"layout before signed target", device, noLayout, noLedger, -1, ftlmetadatalayout.ErrUnconfigured},
		{"ledger before signed target", device, baseLayout, noLedger, -1, ftlallocationretirement.ErrUnconfigured},
		{"geometry before signed target", wrongGeometry, baseLayout, ledger, -1, ErrGeometryMismatch},
		{"signed target before policy", device, baseLayout, ledger, -1, ftlnandrelocation.ErrInvalidBlockIndex},
		{"metadata target", device, baseLayout, ledger, 1, ErrDataReclamationBlockExcluded},
	} {
		t.Run(test.name, func(t *testing.T) {
			before := test.device.Snapshot()
			got, err := BeginDataEvacuation(test.device, test.layout, test.ledger, test.block)
			if err != test.want || !sameSnapshot(got.Snapshot(), before) {
				t.Fatalf("begin got=%v want=%v", err, test.want)
			}
		})
	}

	factory, err := ftlallocationretirement.New(6, 2, []int64{0})
	if err != nil {
		t.Fatal(err)
	}
	draining, err := ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	retired, err := draining.CompleteRetirement(0, ftlallocationretirement.Occupancy{})
	if err != nil {
		t.Fatal(err)
	}
	for name, excludedLedger := range map[string]ftlallocationretirement.Ledger{
		"factory-bad": factory,
		"draining":    draining,
		"retired":     retired,
	} {
		t.Run(name, func(t *testing.T) {
			before := device.Snapshot()
			got, err := BeginDataEvacuation(device, baseLayout, excludedLedger, 0)
			if err != ErrDataReclamationBlockExcluded || !sameSnapshot(got.Snapshot(), before) {
				t.Fatalf("begin excluded source=%v", err)
			}
		})
	}

	// A newly protected target takes precedence over no-live and invalid-cut
	// checks at both copy and finish.
	active, err := BeginDataEvacuation(device, baseLayout, ledger, 0)
	if err != nil {
		t.Fatal(err)
	}
	protectTargetLayout, _, _ := newMetadataStack(t, 3, 6, 2, []int64{0})
	before := active.Snapshot()
	if got, receipt, err := CopyNextDataEvacuationPage(active, protectTargetLayout, ledger, ftlnandrelocation.Cut{Kind: 255}); err != ErrDataReclamationBlockExcluded || receipt != (ftlnandrelocation.EvacuationCopyReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("changed source policy copy=%+v/%v", receipt, err)
	}
	if got, receipt, err := FinishDataEvacuation(active, protectTargetLayout, ledger, ftlnandrelocation.EraseCut{Kind: 255}); err != ErrDataReclamationBlockExcluded || receipt != (ftlnandrelocation.EraseReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("changed source policy finish=%+v/%v", receipt, err)
	}
	if _, _, err := CopyNextDataEvacuationPage(device, baseLayout, ledger, completeCut()); err != ftlnandrelocation.ErrNoActiveEvacuation {
		t.Fatalf("no active copy error=%v", err)
	}
	if _, _, err := FinishDataEvacuation(device, baseLayout, ledger, ftlnandrelocation.EraseCut{Kind: 255}); err != ftlnandrelocation.ErrNoActiveEvacuation {
		t.Fatalf("no active finish error=%v", err)
	}
	if _, _, err := CopyNextDataEvacuationPage(active, noLayout, noLedger, completeCut()); err != ftlmetadatalayout.ErrUnconfigured {
		t.Fatalf("copy composition precedence error=%v", err)
	}
	if _, _, err := FinishDataEvacuation(active, noLayout, noLedger, ftlnandrelocation.EraseCut{Kind: 255}); err != ftlmetadatalayout.ErrUnconfigured {
		t.Fatalf("finish composition precedence error=%v", err)
	}

	zeroBudget, err := ftlnandrelocation.NewWithEraseBlocks(1, 6, metadataRecordPageSize, 2, 0)
	if err != nil {
		t.Fatal(err)
	}
	metadataTarget, _, _ := newMetadataStack(t, 3, 6, 2, []int64{0})
	if _, err := BeginDataEvacuation(zeroBudget, metadataTarget, ledger, 0); err != ErrDataReclamationBlockExcluded {
		t.Fatalf("protected target must precede erase budget: %v", err)
	}
}

func TestProtectedDataEvacuationQuarantinesIncompleteDestination(t *testing.T) {
	blockedLayout, ledger, _ := newMetadataStack(t, 3, 6, 2, []int64{2})
	device := dataEvacuationSource(t)
	active, err := BeginDataEvacuation(device, blockedLayout, ledger, 0)
	if err != nil {
		t.Fatal(err)
	}
	active = programUnownedForEraseTest(t, active, 1, 0)
	active, _, err = active.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0})
	if err != nil {
		t.Fatal(err)
	}
	before := active.Snapshot()
	got, receipt, err := CopyNextDataEvacuationPage(active, blockedLayout, ledger, completeCut())
	if !errors.Is(err, ftlevacuationplan.ErrInsufficientCapacity) || receipt != (ftlnandrelocation.EvacuationCopyReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("incomplete block remained copy capacity: receipt=%+v err=%v", receipt, err)
	}

	// Changing the current reservation exposes block two, while block one's
	// incomplete erase remains quarantined as a destination.
	openLayout, _, _ := newMetadataStack(t, 3, 6, 2, []int64{1})
	got, receipt, err = CopyNextDataEvacuationPage(active, openLayout, ledger, completeCut())
	if err != nil || receipt.Move.DestinationPhysical != 5 {
		t.Fatalf("copy after policy change=%+v/%v", receipt, err)
	}
	if !sameSnapshot(active.Snapshot(), before) {
		t.Fatal("quarantined copy changed its predecessor")
	}
}

func TestSeededProtectedDataEvacuationHistoriesMatchRawFenceOracle(t *testing.T) {
	random := rand.New(rand.NewSource(0xDB05E2B2E3C))
	for history := 0; history < 96; history++ {
		metadataLayout, ledger, _ := newMetadataStack(t, 3, 6, 2, []int64{1})
		openLayout, _, _ := newMetadataStack(t, 3, 6, 2, []int64{2})
		device := dataEvacuationSource(t)
		layout := metadataLayout
		device, err := BeginDataEvacuation(device, layout, ledger, 0)
		if err != nil {
			t.Fatal(err)
		}
		for step := 0; step < 8; step++ {
			if random.Intn(3) == 0 {
				layout = openLayout
			} else {
				layout = metadataLayout
			}
			cut := []ftlnandrelocation.Cut{
				{Kind: nandpageprogramcuts.BeforeAccept},
				{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
				{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1},
				{Kind: nandpageprogramcuts.AfterMedia},
				{Kind: nandpageprogramcuts.Complete},
			}[random.Intn(5)]
			next, _, err := assertProtectedCopyParity(t, device, layout, ledger, cut)
			if err == nil {
				device = next
			}
			if step%3 == 2 {
				next, _, finishErr := assertProtectedFinishParity(t, device, layout, ledger, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0})
				if finishErr == nil {
					device = next
				}
			}
		}
	}
}

func FuzzProtectedDataEvacuationHistory(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 4, 1, 5, 2, 6, 3, 7, 4, 8, 0, 9, 2})
	f.Add([]byte{0xff, 0x22, 0x7d, 0x83, 0x41, 0x99, 0x13, 0xe0, 0x04, 0x58})
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 128 {
			return
		}
		metadataLayout, ledger, _ := newMetadataStack(t, 3, 6, 2, []int64{1})
		openLayout, _, _ := newMetadataStack(t, 3, 6, 2, []int64{2})
		protectTarget, _, _ := newMetadataStack(t, 3, 6, 2, []int64{0})
		device := dataEvacuationSource(t)
		for index := 0; index+1 < len(commands); index += 2 {
			op, value := commands[index]%5, commands[index+1]
			layout := metadataLayout
			if value&1 != 0 {
				layout = openLayout
			}
			switch op {
			case 0:
				block := int64((value >> 1) % 3)
				got, err := BeginDataEvacuation(device, layout, ledger, block)
				want, wantErr := rawProtectedBegin(device, layout, ledger, block)
				if err != wantErr || !sameDevice(t, got, want) {
					t.Fatalf("begin op block=%d err=%v want=%v", block, err, wantErr)
				}
				if err == nil {
					device = got
				}
			case 1, 2:
				cut := protectedProgramCut(value >> 1)
				if value&0x80 != 0 {
					layout = protectTarget
				}
				got, _, err := assertProtectedCopyParity(t, device, layout, ledger, cut)
				if err == nil {
					device = got
				}
			case 3:
				cut := protectedEraseCut(value >> 1)
				if value&0x80 != 0 {
					layout = protectTarget
				}
				got, _, err := assertProtectedFinishParity(t, device, layout, ledger, cut)
				if err == nil {
					device = got
				}
			case 4:
				device, _ = device.CancelEvacuation()
			}
		}
	})
}

func assertProtectedCopyParity(
	t *testing.T,
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, ftlnandrelocation.EvacuationCopyReceipt, error) {
	t.Helper()
	want, wantReceipt, wantErr := rawProtectedCopy(device, layout, ledger, cut)
	got, receipt, err := CopyNextDataEvacuationPage(device, layout, ledger, cut)
	if err != wantErr || receipt != wantReceipt || !sameDevice(t, got, want) {
		t.Fatalf("protected copy cut=%+v got=%+v/%v want=%+v/%v", cut, receipt, err, wantReceipt, wantErr)
	}
	return got, receipt, err
}

func assertProtectedFinishParity(
	t *testing.T,
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	cut ftlnandrelocation.EraseCut,
) (ftlnandrelocation.Device, ftlnandrelocation.EraseReceipt, error) {
	t.Helper()
	want, wantReceipt, wantErr := rawProtectedFinish(device, layout, ledger, cut)
	got, receipt, err := FinishDataEvacuation(device, layout, ledger, cut)
	if err != wantErr || receipt != wantReceipt || !sameDevice(t, got, want) {
		t.Fatalf("protected finish cut=%+v got=%+v/%v want=%+v/%v", cut, receipt, err, wantReceipt, wantErr)
	}
	return got, receipt, err
}

func rawProtectedBegin(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	block int64,
) (ftlnandrelocation.Device, error) {
	fences, err := observeDeviceFences(device, layout, ledger)
	if err != nil {
		return device, err
	}
	if block < 0 || block >= int64(len(fences.DataExcluded)) {
		return device, ftlnandrelocation.ErrInvalidBlockIndex
	}
	if fences.DataExcluded[int(block)] {
		return device, ErrDataReclamationBlockExcluded
	}
	return device.BeginEvacuationExcluding(block, fences.DataExcluded)
}

func rawProtectedCopy(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, ftlnandrelocation.EvacuationCopyReceipt, error) {
	fences, err := observeDeviceFences(device, layout, ledger)
	if err != nil {
		return device, ftlnandrelocation.EvacuationCopyReceipt{}, err
	}
	progress, active := device.EvacuationProgress()
	if !active {
		return device, ftlnandrelocation.EvacuationCopyReceipt{}, ftlnandrelocation.ErrNoActiveEvacuation
	}
	if progress.Block < 0 || progress.Block >= int64(len(fences.DataExcluded)) {
		return device, ftlnandrelocation.EvacuationCopyReceipt{}, ftlnandrelocation.ErrInvalidBlockIndex
	}
	if fences.DataExcluded[int(progress.Block)] {
		return device, ftlnandrelocation.EvacuationCopyReceipt{}, ErrDataReclamationBlockExcluded
	}
	return device.CopyNextEvacuationPageExcluding(cut, fences.DataExcluded)
}

func rawProtectedFinish(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	cut ftlnandrelocation.EraseCut,
) (ftlnandrelocation.Device, ftlnandrelocation.EraseReceipt, error) {
	fences, err := observeDeviceFences(device, layout, ledger)
	if err != nil {
		return device, ftlnandrelocation.EraseReceipt{}, err
	}
	progress, active := device.EvacuationProgress()
	if !active {
		return device, ftlnandrelocation.EraseReceipt{}, ftlnandrelocation.ErrNoActiveEvacuation
	}
	if progress.Block < 0 || progress.Block >= int64(len(fences.DataExcluded)) {
		return device, ftlnandrelocation.EraseReceipt{}, ftlnandrelocation.ErrInvalidBlockIndex
	}
	if fences.DataExcluded[int(progress.Block)] {
		return device, ftlnandrelocation.EraseReceipt{}, ErrDataReclamationBlockExcluded
	}
	return device.FinishEvacuation(cut)
}

func dataEvacuationSource(t *testing.T) ftlnandrelocation.Device {
	t.Helper()
	device := newMetadataDevice(t, 1, 6, 2)
	var err error
	device, _, err = device.Write(0, erasedMetadataPayload(), completeCut())
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.Write(0, metadataPayloadWithByte(0x11), completeCut())
	if err != nil {
		t.Fatal(err)
	}
	return programUnownedForEraseTest(t, device, 2, 0)
}

func metadataPayloadWithByte(value byte) []byte {
	payload := erasedMetadataPayload()
	payload[0] = value
	return payload
}

func protectedProgramCut(value byte) ftlnandrelocation.Cut {
	switch value % 6 {
	case 0:
		return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.BeforeAccept}
	case 1:
		return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0}
	case 2:
		return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1}
	case 3:
		return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia}
	case 4:
		return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
	default:
		return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.CutKind(255)}
	}
}

func protectedEraseCut(value byte) ftlnandrelocation.EraseCut {
	switch value % 6 {
	case 0:
		return ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.BeforeAccept}
	case 1:
		return ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0}
	case 2:
		return ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1}
	case 3:
		return ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia}
	case 4:
		return ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete}
	default:
		return ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.CutKind(255)}
	}
}
