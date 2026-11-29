package ftlmetadatadevice

import (
	"errors"
	"fmt"
	"math/rand"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmetadatafences "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-fences"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	ftlretirementcontroller "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-retirement-controller"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestCompositionAndDeviceErrorPrecedence(t *testing.T) {
	device := newTestDevice(t, 2, 8, 2)
	var zeroLayout ftlmetadatalayout.Layout
	var zeroLedger ftlallocationretirement.Ledger
	if got, receipt, err := WriteData(device, zeroLayout, zeroLedger, 0, []byte{1, 2}, completeCut()); !errors.Is(err, ftlmetadatalayout.ErrUnconfigured) || receipt != (ftlnandrelocation.Receipt{}) || !sameDevice(t, got, device) {
		t.Fatalf("zero layout precedence: err=%v receipt=%+v", err, receipt)
	}
	layout, ledger := validInputs(t, 4, 2, []int64{1}, nil)
	if got, receipt, err := WriteData(device, layout, zeroLedger, 0, []byte{1, 2}, completeCut()); !errors.Is(err, ftlallocationretirement.ErrUnconfigured) || receipt != (ftlnandrelocation.Receipt{}) || !sameDevice(t, got, device) {
		t.Fatalf("zero ledger precedence: err=%v receipt=%+v", err, receipt)
	}
	conflictingLedger, err := ftlallocationretirement.New(8, 2, []int64{1})
	if err != nil {
		t.Fatal(err)
	}
	wrongDevice := newTestDevice(t, 2, 6, 2)
	if got, receipt, err := WriteData(wrongDevice, layout, conflictingLedger, 0, []byte{1, 2}, completeCut()); !errors.Is(err, ftlmetadatafences.ErrMetadataBlockExcluded) || receipt != (ftlnandrelocation.Receipt{}) || !sameDevice(t, got, wrongDevice) {
		t.Fatalf("fence conflict must precede device geometry: err=%v receipt=%+v", err, receipt)
	}
	if got, receipt, err := WriteData(wrongDevice, layout, ledger, -1, []byte{1, 2}, completeCut()); !errors.Is(err, ErrGeometryMismatch) || receipt != (ftlnandrelocation.Receipt{}) || !sameDevice(t, got, wrongDevice) {
		t.Fatalf("device geometry must precede operation validation: err=%v receipt=%+v", err, receipt)
	}
	legacy, err := ftlnandrelocation.New(2, 8, 2)
	if err != nil {
		t.Fatal(err)
	}
	if got, receipt, err := WriteData(legacy, layout, ledger, 0, []byte{1, 2}, completeCut()); !errors.Is(err, ErrGeometryMismatch) || receipt != (ftlnandrelocation.Receipt{}) || !sameDevice(t, got, legacy) {
		t.Fatalf("legacy device must fail erase geometry check: err=%v receipt=%+v", err, receipt)
	}
}

func TestCopyNextDataMatchesExplicitMetadataDestinationFence(t *testing.T) {
	cuts := []ftlnandrelocation.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 2},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 3},
		{Kind: nandpageprogramcuts.AfterMedia},
		completeCut(),
	}
	checked := 0
	for _, metadataBlock := range []int64{1, 2, 3} {
		layout, ledger := validInputs(t, 4, 2, []int64{metadataBlock}, nil)
		ledger, err := ledger.BeginRetirement(0)
		if err != nil {
			t.Fatal(err)
		}
		base := seededFourBlockDevice(t)
		before := base.Snapshot()
		metadataBefore := copyPageRange(before.Pages, int(metadataBlock*2), int(metadataBlock*2+2))
		metadataMask := []bool{false, false, false, false}
		metadataMask[metadataBlock] = true
		for _, cut := range cuts {
			wantMove, hasMove := modelCopyMove(base, ledger, metadataMask, 0, 2)
			want, wantReceipt, wantErr := ftlretirementcontroller.CopyNextExcluding(base, ledger, 0, cut, metadataMask)
			if wantErr != nil {
				t.Fatalf("reference metadata block %d cut %+v: %v", metadataBlock, cut, wantErr)
			}
			got, gotReceipt, gotErr := CopyNextData(base, layout, ledger, 0, cut)
			if gotErr != nil || gotReceipt != wantReceipt || !sameDevice(t, got, want) {
				t.Fatalf("metadata block %d cut %+v: got receipt=%+v err=%v, want %+v", metadataBlock, cut, gotReceipt, gotErr, wantReceipt)
			}
			if !hasMove || gotReceipt.Move.Logical != wantMove.logical || gotReceipt.Move.SourcePhysical != wantMove.source || gotReceipt.Move.DestinationPhysical != wantMove.destination {
				t.Fatalf("physical-order model move=%+v present=%v, got %+v", wantMove, hasMove, gotReceipt.Move)
			}
			if gotReceipt.Move.DestinationPhysical == metadataBlock*2 || gotReceipt.Move.DestinationPhysical == metadataBlock*2+1 {
				t.Fatalf("copy selected reserved metadata page: %+v", gotReceipt)
			}
			if !equalPages(copyPageRange(got.Snapshot().Pages, int(metadataBlock*2), int(metadataBlock*2+2)), metadataBefore) {
				t.Fatalf("copy cut %+v changed metadata block %d", cut, metadataBlock)
			}
			if !sameSnapshot(base.Snapshot(), before) {
				t.Fatalf("copy cut %+v mutated predecessor", cut)
			}
			assertCopyCutReceipt(t, cut, gotReceipt)
			checked++
		}
	}
	if checked != 21 {
		t.Fatalf("checked %d metadata/cut combinations, want 21", checked)
	}
}

func TestCopyNextDataCompositionAndGeometryPrecedeTargetAndCut(t *testing.T) {
	base := seededFourBlockDevice(t)
	layout, ledger := validInputs(t, 4, 2, []int64{1}, nil)
	for _, test := range []struct {
		name   string
		device ftlnandrelocation.Device
		layout ftlmetadatalayout.Layout
		ledger ftlallocationretirement.Ledger
		block  int64
		cut    ftlnandrelocation.Cut
		want   error
	}{
		{"metadata-unconfigured", base, ftlmetadatalayout.Layout{}, ledger, -1, ftlnandrelocation.Cut{Kind: 255}, ftlmetadatalayout.ErrUnconfigured},
		{"ledger-unconfigured", base, layout, ftlallocationretirement.Ledger{}, -1, ftlnandrelocation.Cut{Kind: 255}, ftlallocationretirement.ErrUnconfigured},
		{"geometry-before-target", newTestDevice(t, 2, 6, 2), layout, ledger, -1, ftlnandrelocation.Cut{Kind: 255}, ErrGeometryMismatch},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, receipt, err := CopyNextData(test.device, test.layout, test.ledger, test.block, test.cut)
			if !errors.Is(err, test.want) || receipt != (ftlnandrelocation.EvacuationCopyReceipt{}) || !sameDevice(t, got, test.device) {
				t.Fatalf("receipt=%+v err=%v, want %v and unchanged device", receipt, err, test.want)
			}
		})
	}
	activeLedger, err := ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	if got, receipt, err := CopyNextData(base, layout, activeLedger, 1, ftlnandrelocation.Cut{Kind: 255}); !errors.Is(err, ftlallocationretirement.ErrNotDraining) || receipt != (ftlnandrelocation.EvacuationCopyReceipt{}) || !sameDevice(t, got, base) {
		t.Fatalf("available block precedes invalid cut: receipt=%+v err=%v", receipt, err)
	}
	if got, receipt, err := CopyNextData(base, layout, activeLedger, 0, ftlnandrelocation.Cut{Kind: 255}); !errors.Is(err, nandpageprogramcuts.ErrInvalidCut) || receipt != (ftlnandrelocation.EvacuationCopyReceipt{}) || !sameDevice(t, got, base) {
		t.Fatalf("valid draining plan forwards cut refusal: receipt=%+v err=%v", receipt, err)
	}
}

func TestCopyNextDataRetriesAfterSpentDestinationAndLostAcknowledgement(t *testing.T) {
	layout, ledger := validInputs(t, 4, 2, []int64{1}, nil)
	ledger, err := ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	base := seededFourBlockDevice(t)
	metadataBefore := copyPageRange(base.Snapshot().Pages, 2, 4)
	spent, first, err := CopyNextData(base, layout, ledger, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	if err != nil || first.Move.DestinationPhysical != 4 || first.Receipt.Published || first.Receipt.Acknowledged {
		t.Fatalf("zero-prefix copy: receipt=%+v err=%v", first, err)
	}
	spentBefore := spent.Snapshot()
	retry, second, err := CopyNextData(spent, layout, ledger, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if err != nil || second.Move.DestinationPhysical != 5 || !second.Receipt.Published || second.Receipt.Acknowledged {
		t.Fatalf("after-media retry: receipt=%+v err=%v", second, err)
	}
	retryBefore := retry.Snapshot()
	third, thirdReceipt, err := CopyNextData(retry, layout, ledger, 0, completeCut())
	if err != nil || thirdReceipt.Move.DestinationPhysical != 6 || !thirdReceipt.Receipt.Published || !thirdReceipt.Receipt.Acknowledged {
		t.Fatalf("published retry: receipt=%+v err=%v", thirdReceipt, err)
	}
	if !equalPages(copyPageRange(third.Snapshot().Pages, 2, 4), metadataBefore) {
		t.Fatal("retries changed programmed metadata bytes or markers")
	}
	if !sameSnapshot(spent.Snapshot(), spentBefore) || !sameSnapshot(retry.Snapshot(), retryBefore) {
		t.Fatal("copy mutated a retained predecessor")
	}
}

func TestCopyNextDataMetadataBlockIsLowestFreeDestination(t *testing.T) {
	layout, ledger := validInputs(t, 4, 2, []int64{1}, nil)
	ledger, err := ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	device := newTestDevice(t, 2, 8, 2)
	for logical := int64(0); logical < 2; logical++ {
		device, _, err = device.Write(logical, []byte{byte(logical + 1), 0xA0, 0xB0, 0xC0}, completeCut())
		if err != nil {
			t.Fatal(err)
		}
	}
	before := device.Snapshot()
	if before.Map.PhysicalStatus[2] != ftlpagemap.Free || before.Map.PhysicalStatus[3] != ftlpagemap.Free {
		t.Fatal("test setup did not leave the metadata block as the lowest free destination")
	}
	next, receipt, err := CopyNextData(device, layout, ledger, 0, completeCut())
	if err != nil || receipt.Move.DestinationPhysical != 4 || !receipt.Receipt.Published || !receipt.Receipt.Acknowledged {
		t.Fatalf("copy receipt=%+v err=%v, want destination 4 beyond metadata block", receipt, err)
	}
	if !equalPages(copyPageRange(next.Snapshot().Pages, 2, 4), copyPageRange(before.Pages, 2, 4)) {
		t.Fatal("copy altered metadata bytes or markers")
	}
}

func TestSeededCopyNextDataHistoriesMatchControllerMaskOracle(t *testing.T) {
	random := rand.New(rand.NewSource(0xDB05E2B2B2B2))
	cuts := []ftlnandrelocation.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1},
		{Kind: nandpageprogramcuts.AfterMedia},
		completeCut(),
	}
	for sample := 0; sample < 512; sample++ {
		metadataBlock := int64(1 + random.Intn(3))
		layout, ledger := validInputs(t, 4, 2, []int64{metadataBlock}, nil)
		ledger, err := ledger.BeginRetirement(0)
		if err != nil {
			t.Fatal(err)
		}
		device := seededFourBlockDevice(t)
		mask := []bool{false, false, false, false}
		mask[metadataBlock] = true
		cut := cuts[random.Intn(len(cuts))]
		wantMove, hasMove := modelCopyMove(device, ledger, mask, 0, 2)
		want, wantReceipt, wantErr := ftlretirementcontroller.CopyNextExcluding(device, ledger, 0, cut, mask)
		got, gotReceipt, gotErr := CopyNextData(device, layout, ledger, 0, cut)
		if (gotErr == nil) != (wantErr == nil) || (wantErr != nil && !errors.Is(gotErr, wantErr)) || gotReceipt != wantReceipt {
			t.Fatalf("sample %d metadata=%d cut=%+v got %+v/%v want %+v/%v", sample, metadataBlock, cut, gotReceipt, gotErr, wantReceipt, wantErr)
		}
		if !sameDevice(t, got, want) {
			t.Fatalf("sample %d diverged from explicit-mask controller", sample)
		}
		if wantErr == nil && (!hasMove || gotReceipt.Move.Logical != wantMove.logical || gotReceipt.Move.SourcePhysical != wantMove.source || gotReceipt.Move.DestinationPhysical != wantMove.destination) {
			t.Fatalf("sample %d physical-order model move=%+v present=%v, got %+v", sample, wantMove, hasMove, gotReceipt.Move)
		}
	}
}

func FuzzCopyNextDataHistory(f *testing.F) {
	f.Add([]byte{1, 0, 0, 2, 3})
	f.Add([]byte{2, 4, 1, 0, 0xFF})
	f.Add([]byte{3, 3, 0, 1, 0x7F})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 128 {
			t.Skip()
		}
		metadataBlock := int64(1 + lookup(data, 0)%3)
		layout, ledger := validInputs(t, 4, 2, []int64{metadataBlock}, nil)
		ledger, err := ledger.BeginRetirement(0)
		if err != nil {
			t.Fatal(err)
		}
		device := seededFourBlockDevice(t)
		mask := []bool{false, false, false, false}
		mask[metadataBlock] = true
		cut := []ftlnandrelocation.Cut{
			{Kind: nandpageprogramcuts.BeforeAccept},
			{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: int(lookup(data, 1) % 5)},
			{Kind: nandpageprogramcuts.AfterMedia},
			completeCut(),
		}[lookup(data, 2)%4]
		want, wantReceipt, wantErr := ftlretirementcontroller.CopyNextExcluding(device, ledger, 0, cut, mask)
		got, gotReceipt, gotErr := CopyNextData(device, layout, ledger, 0, cut)
		if (gotErr == nil) != (wantErr == nil) || (wantErr != nil && !errors.Is(gotErr, wantErr)) || gotReceipt != wantReceipt || !sameDevice(t, got, want) {
			t.Fatalf("explicit-mask model mismatch: receipt=%+v err=%v want=%+v/%v", gotReceipt, gotErr, wantReceipt, wantErr)
		}
	})
}

func seededFourBlockDevice(t *testing.T) ftlnandrelocation.Device {
	t.Helper()
	device := newTestDevice(t, 4, 8, 2)
	for logical := int64(0); logical < 4; logical++ {
		var err error
		device, _, err = device.Write(logical, []byte{byte(logical + 1), 0xA0, 0xB0, 0xC0}, completeCut())
		if err != nil {
			t.Fatal(err)
		}
	}
	return device
}

func modelCopyMove(device ftlnandrelocation.Device, ledger ftlallocationretirement.Ledger, metadata []bool, sourceBlock, width int64) (struct {
	logical, source, destination int64
}, bool) {
	snapshot := device.Snapshot()
	ledgerWidth, ledgerMask, err := ledger.BlockFence()
	if err != nil || ledgerWidth != width {
		return struct{ logical, source, destination int64 }{}, false
	}
	first := sourceBlock * width
	end := first + width
	for logical, source := range snapshot.Map.LogicalToPhysical {
		if source < first || source >= end {
			continue
		}
		for destination, status := range snapshot.Map.PhysicalStatus {
			destinationBlock := destination / int(width)
			if status != ftlpagemap.Free || int64(destination) >= first && int64(destination) < end || metadata[destinationBlock] || ledgerMask[destinationBlock] {
				continue
			}
			return struct{ logical, source, destination int64 }{int64(logical), source, int64(destination)}, true
		}
	}
	return struct{ logical, source, destination int64 }{}, false
}

func assertCopyCutReceipt(t *testing.T, cut ftlnandrelocation.Cut, got ftlnandrelocation.EvacuationCopyReceipt) {
	t.Helper()
	want := ftlnandrelocation.EvacuationCopyReceipt{Move: got.Move, Receipt: ftlnandrelocation.Receipt{Physical: got.Move.DestinationPhysical}}
	switch cut.Kind {
	case nandpageprogramcuts.AfterMedia:
		want.Receipt.Published = true
	case nandpageprogramcuts.Complete:
		want.Receipt.Published = true
		want.Receipt.Acknowledged = true
	}
	if got != want {
		t.Fatalf("copy receipt %+v, want %+v", got, want)
	}
}

func TestWriteDataDelegatesEveryCutAndPreservesMetadataMedia(t *testing.T) {
	layout, ledger := validInputs(t, 4, 2, []int64{1}, nil)
	base := seedMetadataBlockPage(t)
	prior := base.Snapshot()
	metadataBefore := copyPageRange(prior.Pages, 2, 4)
	cuts := []nandpageprogramcuts.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 2},
		{Kind: nandpageprogramcuts.AfterMedia},
		{Kind: nandpageprogramcuts.Complete},
	}
	for _, cut := range cuts {
		name := cutName(cut)
		t.Run(name, func(t *testing.T) {
			payload := []byte{0xA1, 0xB2, 0xC3, 0xD4}
			payloadBefore := append([]byte(nil), payload...)
			fence := pageFence([]bool{false, true, false, false}, 2)
			wantDevice, wantReceipt, wantErr := base.WriteExcluding(0, payload, cut, fence)
			if wantErr != nil {
				t.Fatal(wantErr)
			}
			gotDevice, gotReceipt, gotErr := WriteData(base, layout, ledger, 0, payload, cut)
			if gotErr != nil || gotReceipt != wantReceipt || !sameDevice(t, gotDevice, wantDevice) {
				t.Fatalf("wrapper=(receipt %+v, err %v), direct=(receipt %+v)", gotReceipt, gotErr, wantReceipt)
			}
			if gotReceipt.Physical != 4 {
				t.Fatalf("allocated physical page %d, want 4 outside metadata block", gotReceipt.Physical)
			}
			if !equalBytes(payload, payloadBefore) {
				t.Fatal("write changed caller payload")
			}
			if !equalPages(copyPageRange(gotDevice.Snapshot().Pages, 2, 4), metadataBefore) {
				t.Fatalf("metadata block changed at cut %s", name)
			}
			if !sameDevice(t, base, base) || !equalPages(copyPageRange(base.Snapshot().Pages, 2, 4), metadataBefore) {
				t.Fatal("write changed predecessor or its metadata block")
			}
			assertCutReceipt(t, cut, gotReceipt)
		})
	}
}

func TestRetiredAndFactoryBadOverlaysSkipWholeBlocks(t *testing.T) {
	layout, ledger := validInputs(t, 4, 2, []int64{1}, []int64{0})
	ledger, err := ledger.BeginRetirement(2)
	if err != nil {
		t.Fatal(err)
	}
	ledger, err = ledger.CompleteRetirement(2, ftlallocationretirement.Occupancy{})
	if err != nil {
		t.Fatal(err)
	}
	device := newTestDevice(t, 2, 8, 2)
	got, receipt, err := WriteData(device, layout, ledger, 0, []byte{1, 2, 3, 4}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	if receipt.Physical != 6 || !receipt.Published || !receipt.Acknowledged {
		t.Fatalf("receipt = %+v; expected block 3 physical page 6", receipt)
	}
	if got.Snapshot().Pages[0].Programmed || got.Snapshot().Pages[1].Programmed || got.Snapshot().Pages[4].Programmed || got.Snapshot().Pages[5].Programmed {
		t.Fatal("write programmed a factory-bad or retired block")
	}
}

func TestRetriesAfterCutsUseTheNextEligibleFreshPage(t *testing.T) {
	layout, ledger := validInputs(t, 4, 2, []int64{1}, nil)
	base := seedMetadataBlockPage(t)
	for _, test := range []struct {
		name        string
		cut         ftlnandrelocation.Cut
		firstPublic bool
		firstAck    bool
		retryPage   int64
	}{
		{"before-accept", ftlnandrelocation.Cut{Kind: nandpageprogramcuts.BeforeAccept}, false, false, 4},
		{"zero-prefix", ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0}, false, false, 5},
		{"partial-prefix", ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 2}, false, false, 5},
		{"after-media-no-ack", ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia}, true, false, 5},
		{"complete", completeCut(), true, true, 5},
	} {
		t.Run(test.name, func(t *testing.T) {
			first, receipt, err := WriteData(base, layout, ledger, 0, []byte{0x31, 0x32, 0x33, 0x34}, test.cut)
			if err != nil || receipt.Physical != 4 || receipt.Published != test.firstPublic || receipt.Acknowledged != test.firstAck {
				t.Fatalf("first cut result receipt=%+v err=%v", receipt, err)
			}
			beforeRetry := first.Snapshot()
			second, secondReceipt, err := WriteData(first, layout, ledger, 0, []byte{0x41, 0x42, 0x43, 0x44}, completeCut())
			if err != nil || secondReceipt.Physical != test.retryPage || !secondReceipt.Published || !secondReceipt.Acknowledged {
				t.Fatalf("retry receipt=%+v err=%v, want fresh page %d", secondReceipt, err, test.retryPage)
			}
			if !equalPages(first.Snapshot().Pages, beforeRetry.Pages) || !equalStatuses(first.Snapshot().Map.PhysicalStatus, beforeRetry.Map.PhysicalStatus) {
				t.Fatal("retry mutated predecessor pages or map")
			}
			if !equalPages(copyPageRange(second.Snapshot().Pages, 2, 4), copyPageRange(base.Snapshot().Pages, 2, 4)) {
				t.Fatal("retry changed reserved metadata block")
			}
			physical, present, err := second.Lookup(0)
			if err != nil || !present || physical != test.retryPage {
				t.Fatalf("published retry lookup=(%d,%v,%v)", physical, present, err)
			}
		})
	}
}

func TestBoundedWriteHistoriesAgainstIndependentAllocator(t *testing.T) {
	layout, ledger := validInputs(t, 4, 2, []int64{1}, nil)
	cuts := []ftlnandrelocation.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 2},
		{Kind: nandpageprogramcuts.AfterMedia},
		completeCut(),
	}
	operations := 0
	for length := 0; length <= 3; length++ {
		historyCount := 1
		for range length {
			historyCount *= len(cuts)
		}
		for history := 0; history < historyCount; history++ {
			device := seedMetadataBlockPage(t)
			metadataBefore := copyPageRange(device.Snapshot().Pages, 2, 4)
			code := history
			for step := 0; step < length; step++ {
				cut := cuts[code%len(cuts)]
				code /= len(cuts)
				logical := int64((history + step) % 3)
				payload := []byte{byte(history + step), byte(step ^ 0x5a), 0xCC, 0x33}
				wantPhysical := lowestFree(t, device, layout, ledger)
				before := device
				beforeSnapshot := before.Snapshot()
				next, receipt, err := WriteData(device, layout, ledger, logical, payload, cut)
				if err != nil || receipt.Physical != wantPhysical {
					t.Fatalf("length=%d history=%d step=%d: receipt=%+v err=%v want physical %d", length, history, step, receipt, err, wantPhysical)
				}
				if !sameSnapshot(before.Snapshot(), beforeSnapshot) {
					t.Fatal("write changed the retained predecessor")
				}
				if !equalPages(copyPageRange(next.Snapshot().Pages, 2, 4), metadataBefore) {
					t.Fatalf("length=%d history=%d step=%d changed metadata bytes", length, history, step)
				}
				device = next
				operations++
			}
		}
	}
	if operations != 430 {
		t.Fatalf("bounded history operations = %d, want 430", operations)
	}
}

func TestActiveAndIncompleteDeviceFencesComposeWithMetadata(t *testing.T) {
	layout, ledger := validInputs(t, 4, 2, []int64{3}, nil)
	active := newTestDevice(t, 2, 8, 2)
	active, _, err := active.Write(0, []byte{0x10, 0x11, 0x12, 0x13}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	active, _, err = active.Write(0, []byte{0x20, 0x21, 0x22, 0x23}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	active, err = active.BeginEvacuation(0)
	if err != nil {
		t.Fatal(err)
	}
	got, receipt, err := WriteData(active, layout, ledger, 1, []byte{3, 4, 5, 6}, completeCut())
	if err != nil || receipt.Physical != 2 {
		t.Fatalf("active target was not fenced: receipt=%+v err=%v", receipt, err)
	}
	if !equalPages(got.Snapshot().Pages[6:8], active.Snapshot().Pages[6:8]) {
		t.Fatal("metadata bytes changed during active evacuation")
	}

	partial := newTestDevice(t, 2, 8, 2)
	partial, _, err = partial.Write(0, []byte{0x10, 0x11, 0x12, 0x13}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	partial, _, err = partial.Write(0, []byte{0x20, 0x21, 0x22, 0x23}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	partial, err = partial.BeginEvacuation(0)
	if err != nil {
		t.Fatal(err)
	}
	partial, _, err = partial.CopyNextEvacuationPage(completeCut())
	if err != nil {
		t.Fatal(err)
	}
	partial, _, err = partial.FinishEvacuation(nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil {
		t.Fatal(err)
	}
	if !partial.ReclamationSnapshot().Blocks[0].IncompleteErase {
		t.Fatal("setup did not create incomplete erase")
	}
	got, receipt, err = WriteData(partial, layout, ledger, 1, []byte{5, 6, 7, 8}, completeCut())
	if err != nil || receipt.Physical != 3 {
		t.Fatalf("incomplete extent was not fenced: receipt=%+v err=%v", receipt, err)
	}
	if !equalPages(got.Snapshot().Pages[6:8], partial.Snapshot().Pages[6:8]) {
		t.Fatal("metadata bytes changed during incomplete erase")
	}
}

func TestNoSpaceAndDelegatedRefusalsPreserveInput(t *testing.T) {
	layout, ledger := validInputs(t, 4, 2, []int64{1}, []int64{0, 2, 3})
	device := newTestDevice(t, 1, 8, 2)
	for _, test := range []struct {
		name string
		lba  int64
		data []byte
		cut  ftlnandrelocation.Cut
		want error
	}{
		{"no-data-block-available", 0, []byte{1, 2}, completeCut(), ftlpagemap.ErrNoFreePage},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, receipt, err := WriteData(device, layout, ledger, test.lba, test.data, test.cut)
			if !errors.Is(err, test.want) || receipt != (ftlnandrelocation.Receipt{}) || !sameDevice(t, got, device) {
				t.Fatalf("result=%+v receipt=%+v err=%v; want %v and unchanged state", got.Snapshot(), receipt, err, test.want)
			}
		})
	}

	validLayout, validLedger := validInputs(t, 4, 2, []int64{1}, nil)
	for _, test := range []struct {
		name string
		lba  int64
		data []byte
		cut  ftlnandrelocation.Cut
		want error
	}{
		{"invalid-logical", -1, []byte{1, 2}, completeCut(), ftlpagemap.ErrInvalidLogicalPage},
		{"wrong-payload-length", 0, []byte{1}, completeCut(), nandpageprogramcuts.ErrWrongPayloadLength},
		{"invalid-cut", 0, []byte{1, 2, 3, 4}, ftlnandrelocation.Cut{Kind: 255}, nandpageprogramcuts.ErrInvalidCut},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, receipt, err := WriteData(device, validLayout, validLedger, test.lba, test.data, test.cut)
			if !errors.Is(err, test.want) || receipt != (ftlnandrelocation.Receipt{}) || !sameDevice(t, got, device) {
				t.Fatalf("receipt=%+v err=%v; want %v and unchanged state", receipt, err, test.want)
			}
		})
	}
}

func TestSeededWritesAgainstFreePageOracle(t *testing.T) {
	random := rand.New(rand.NewSource(0xDB05E2B2B2A))
	for sample := 0; sample < 2048; sample++ {
		blocks := 3 + random.Intn(4)
		width := 2
		metadataBlock := 1 + random.Intn(blocks-1)
		factory := make([]int64, 0)
		for block := 0; block < blocks; block++ {
			if block != metadataBlock && random.Intn(4) == 0 {
				factory = append(factory, int64(block))
			}
		}
		layout, ledger := validInputs(t, int64(blocks), int64(width), []int64{int64(metadataBlock)}, factory)
		device := newTestDevice(t, 1, int64(blocks*width), int64(width))
		cut := completeCut()
		if sample%4 == 0 {
			cut = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: sample % 2}
		} else if sample%4 == 1 {
			cut = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia}
		}
		wantPhysical := lowestFree(t, device, layout, ledger)
		got, receipt, err := WriteData(device, layout, ledger, 0, []byte{byte(sample), 0xFF, 0xAA, 0x55}, cut)
		if wantPhysical < 0 {
			if !errors.Is(err, ftlpagemap.ErrNoFreePage) || receipt != (ftlnandrelocation.Receipt{}) || !sameDevice(t, got, device) {
				t.Fatalf("sample %d: expected no free page, receipt=%+v err=%v", sample, receipt, err)
			}
			continue
		}
		if err != nil || receipt.Physical != wantPhysical {
			t.Fatalf("sample %d: got physical %d receipt=%+v err=%v, want %d", sample, receipt.Physical, receipt, err, wantPhysical)
		}
	}
}

func FuzzWriteData(f *testing.F) {
	f.Add([]byte{4, 2, 1, 0, 1, 2})
	f.Add([]byte{3, 1, 0, 0, 0, 3})
	f.Add([]byte{8, 4, 5, 1, 1, 4})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 128 {
			t.Skip()
		}
		blocks := 3
		if len(data) > 0 {
			blocks += int(data[0] % 6)
		}
		width := 1
		if len(data) > 1 {
			width += int(data[1] % byte(128/blocks))
		}
		metadataBlock := 1
		if len(data) > 2 {
			metadataBlock = 1 + int(data[2])%(blocks-1)
		}
		factory := make([]int64, 0)
		for block := 0; block < blocks; block++ {
			if block != metadataBlock && len(data) > block+3 && data[block+3]&1 != 0 {
				factory = append(factory, int64(block))
			}
		}
		layout, ledger := validInputs(t, int64(blocks), int64(width), []int64{int64(metadataBlock)}, factory)
		device := newTestDevice(t, 1, int64(blocks*width), int64(width))
		cut := cutFromByte(lookup(data, len(data)-1))
		want := lowestFree(t, device, layout, ledger)
		payload := []byte{lookup(data, len(data)-2), lookup(data, len(data)-3), lookup(data, len(data)-4), lookup(data, len(data)-5)}
		got, receipt, err := WriteData(device, layout, ledger, 0, payload, cut)
		if want < 0 {
			if !errors.Is(err, ftlpagemap.ErrNoFreePage) || receipt != (ftlnandrelocation.Receipt{}) || !sameDevice(t, got, device) {
				t.Fatalf("no-space model mismatch: receipt=%+v err=%v", receipt, err)
			}
			return
		}
		if err != nil || receipt.Physical != want {
			t.Fatalf("free-page model mismatch: want %d, receipt=%+v err=%v", want, receipt, err)
		}
	})
}

func validInputs(t *testing.T, blocks, width int64, metadata, factory []int64) (ftlmetadatalayout.Layout, ftlallocationretirement.Ledger) {
	t.Helper()
	layout, err := ftlmetadatalayout.New(blocks, width, metadata)
	if err != nil {
		t.Fatal(err)
	}
	ledger, err := ftlallocationretirement.New(blocks*width, width, factory)
	if err != nil {
		t.Fatal(err)
	}
	return layout, ledger
}

func newTestDevice(t *testing.T, logical, physical, width int64) ftlnandrelocation.Device {
	t.Helper()
	device, err := ftlnandrelocation.NewWithEraseBlocks(logical, physical, 4, width, 3)
	if err != nil {
		t.Fatal(err)
	}
	return device
}

func seedMetadataBlockPage(t *testing.T) ftlnandrelocation.Device {
	t.Helper()
	device := newTestDevice(t, 3, 8, 2)
	for logical := int64(0); logical < 3; logical++ {
		var err error
		device, _, err = device.Write(logical, []byte{byte(logical + 1), 0xA0, 0xB0, 0xC0}, completeCut())
		if err != nil {
			t.Fatal(err)
		}
	}
	return device
}

func lowestFree(t *testing.T, device ftlnandrelocation.Device, layout ftlmetadatalayout.Layout, ledger ftlallocationretirement.Ledger) int64 {
	t.Helper()
	fences, err := ftlmetadatafences.ObserveFences(layout, ledger)
	if err != nil {
		t.Fatal(err)
	}
	snapshot := device.Snapshot()
	for physical, status := range snapshot.Map.PhysicalStatus {
		block := physical / int(fences.PagesPerBlock)
		if status == ftlpagemap.Free && !fences.DataExcluded[block] {
			return int64(physical)
		}
	}
	return -1
}

func pageFence(blocks []bool, width int64) []bool {
	result := make([]bool, len(blocks)*int(width))
	for block, excluded := range blocks {
		if !excluded {
			continue
		}
		for page := block * int(width); page < (block+1)*int(width); page++ {
			result[page] = true
		}
	}
	return result
}

func assertCutReceipt(t *testing.T, cut ftlnandrelocation.Cut, receipt ftlnandrelocation.Receipt) {
	t.Helper()
	want := ftlnandrelocation.Receipt{Physical: 4}
	switch cut.Kind {
	case nandpageprogramcuts.AfterMedia:
		want.Published = true
	case nandpageprogramcuts.Complete:
		want.Published = true
		want.Acknowledged = true
	}
	if receipt != want {
		t.Fatalf("receipt = %+v, want %+v", receipt, want)
	}
}

func cutName(cut ftlnandrelocation.Cut) string {
	switch cut.Kind {
	case nandpageprogramcuts.BeforeAccept:
		return "before-accept"
	case nandpageprogramcuts.AfterPrefix:
		return fmt.Sprintf("prefix-%d", cut.PrefixBytes)
	case nandpageprogramcuts.AfterMedia:
		return "after-media"
	case nandpageprogramcuts.Complete:
		return "complete"
	default:
		return "unknown"
	}
}

func completeCut() ftlnandrelocation.Cut {
	return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
}

func cutFromByte(value byte) ftlnandrelocation.Cut {
	switch value % 4 {
	case 0:
		return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.BeforeAccept}
	case 1:
		return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0}
	case 2:
		return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia}
	default:
		return completeCut()
	}
}

func lookup(data []byte, index int) byte {
	if index < 0 || index >= len(data) {
		return 0
	}
	return data[index]
}

func copyPageRange(pages []nandpageprogramcuts.PageState, first, end int) []nandpageprogramcuts.PageState {
	result := make([]nandpageprogramcuts.PageState, end-first)
	for index := first; index < end; index++ {
		result[index-first] = nandpageprogramcuts.PageState{
			Bytes: append([]byte(nil), pages[index].Bytes...), Programmed: pages[index].Programmed,
		}
	}
	return result
}

func equalPages(left, right []nandpageprogramcuts.PageState) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if left[index].Programmed != right[index].Programmed || !equalBytes(left[index].Bytes, right[index].Bytes) {
			return false
		}
	}
	return true
}

func equalBytes(left, right []byte) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if left[index] != right[index] {
			return false
		}
	}
	return true
}

func sameDevice(t *testing.T, left, right ftlnandrelocation.Device) bool {
	t.Helper()
	leftSnapshot, rightSnapshot := left.Snapshot(), right.Snapshot()
	if !sameSnapshot(leftSnapshot, rightSnapshot) {
		t.Fatalf("device snapshots differ: left=%+v right=%+v", leftSnapshot.Map, rightSnapshot.Map)
		return false
	}
	leftBlocks, rightBlocks := left.ReclamationSnapshot(), right.ReclamationSnapshot()
	if leftBlocks.PagesPerBlock != rightBlocks.PagesPerBlock || leftBlocks.MaxCompletedErases != rightBlocks.MaxCompletedErases || len(leftBlocks.Blocks) != len(rightBlocks.Blocks) {
		t.Fatalf("block profiles differ: %+v vs %+v", leftBlocks, rightBlocks)
		return false
	}
	for index := range leftBlocks.Blocks {
		if leftBlocks.Blocks[index] != rightBlocks.Blocks[index] {
			t.Fatalf("block %d differs: %+v vs %+v", index, leftBlocks.Blocks[index], rightBlocks.Blocks[index])
			return false
		}
	}
	return true
}

func sameSnapshot(left, right ftlnandrelocation.Snapshot) bool {
	return equalInt64(left.Map.LogicalToPhysical, right.Map.LogicalToPhysical) &&
		equalStatuses(left.Map.PhysicalStatus, right.Map.PhysicalStatus) && equalPages(left.Pages, right.Pages)
}

func equalInt64(left, right []int64) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if left[index] != right[index] {
			return false
		}
	}
	return true
}

func equalStatuses(left, right []ftlpagemap.PhysicalStatus) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if left[index] != right[index] {
			return false
		}
	}
	return true
}
