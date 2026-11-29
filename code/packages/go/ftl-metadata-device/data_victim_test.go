package ftlmetadatadevice

import (
	"errors"
	"math/rand"
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlerasevictim "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-victim"
	ftlmetadatafences "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-fences"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestSelectDataVictimUsesExhaustedBlockAsFreeCapacity(t *testing.T) {
	device, layout, ledger := reclamationCandidate(t, 1)
	var err error
	device, _, err = device.ProgramUnownedPage(1, 0, []byte{0x30}, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = WriteData(device, layout, ledger, 0, []byte{0x31}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = WriteData(device, layout, ledger, 0, []byte{0x32}, completeCut())
	if err != nil {
		t.Fatal(err)
	}

	observation, err := device.ObserveReclamation()
	if err != nil || observation.Blocks[1].CompletedErases != 1 || !reflect.DeepEqual(observation.PhysicalStatus, []ftlpagemap.PhysicalStatus{
		ftlpagemap.Stale, ftlpagemap.Live, ftlpagemap.Free, ftlpagemap.Free, ftlpagemap.Free, ftlpagemap.Free,
	}) {
		t.Fatalf("candidate setup=%+v/%v", observation, err)
	}
	want := ftlerasevictim.CopyAwareVictim{
		Block: 0, FirstPhysical: 0, PageCount: 2,
		StalePages: 1, LivePages: 1, FreeDestinations: 2,
	}
	got, found, err := checkDataVictimAgainstReference(t, device, layout, ledger)
	if err != nil || !found || got != want {
		t.Fatalf("data victim=%+v/%t/%v, want %+v", got, found, err, want)
	}
	plan, err := device.PlanRetirementDrain(got.Block, []bool{false, false, true})
	if err != nil || len(plan.Copies) != 1 || plan.Copies[0].DestinationPhysical != 2 {
		t.Fatalf("fenced drain plan=%+v/%v, want one copy into exhausted free block", plan, err)
	}
}

func TestSelectDataVictimExcludesIncompleteDestinationExtent(t *testing.T) {
	device, layout, ledger := reclamationCandidate(t, 3)
	var err error
	device, _, err = device.ProgramUnownedPage(1, 0, []byte{0x40}, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.EraseBlock(1, ftlnandrelocation.EraseCut{
		Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1,
	})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = WriteData(device, layout, ledger, 0, []byte{0x41}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = WriteData(device, layout, ledger, 0, []byte{0x42}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	victim, found, selectErr := SelectDataVictim(device, layout, ledger)
	if selectErr != nil || found {
		t.Fatalf("incomplete erase destination admitted victim: %+v/%t/%v", victim, found, selectErr)
	}
	if victim, found, err := checkDataVictimAgainstReference(t, device, layout, ledger); err != nil || found || victim != (ftlerasevictim.CopyAwareVictim{}) {
		t.Fatalf("incomplete destination admitted victim=%+v/%t/%v", victim, found, err)
	}
}

func TestSelectDataVictimExcludesAnExhaustedCandidate(t *testing.T) {
	device, layout, ledger := reclamationCandidate(t, 1)
	var err error
	device, _, err = device.ProgramUnownedPage(0, 0, []byte{0x43}, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.EraseBlock(0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = WriteData(device, layout, ledger, 0, []byte{0x44}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = WriteData(device, layout, ledger, 0, []byte{0x45}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	victim, found, selectErr := SelectDataVictim(device, layout, ledger)
	if selectErr != nil || found {
		t.Fatalf("exhausted block remained a victim: %+v/%t/%v", victim, found, selectErr)
	}
	if _, _, err := checkDataVictimAgainstReference(t, device, layout, ledger); err != nil {
		t.Fatal(err)
	}
}

func TestSelectDataVictimCombinesMetadataAndRetirementFences(t *testing.T) {
	device, layout, ledger := reclamationCandidate(t, 3)
	var err error
	device, _, err = WriteData(device, layout, ledger, 0, []byte{0x51}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = WriteData(device, layout, ledger, 0, []byte{0x52}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	retiring, err := ledger.BeginRetirement(1)
	if err != nil {
		t.Fatal(err)
	}
	for name, selectedLedger := range map[string]ftlallocationretirement.Ledger{
		"draining destination": retiring,
	} {
		t.Run(name, func(t *testing.T) {
			victim, found, err := checkDataVictimAgainstReference(t, device, layout, selectedLedger)
			if err != nil || found || victim != (ftlerasevictim.CopyAwareVictim{}) {
				t.Fatalf("retirement fence admitted capacity victim=%+v/%t/%v", victim, found, err)
			}
		})
	}
	retiringVictim, err := ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	if victim, found, selectErr := SelectDataVictim(device, layout, retiringVictim); selectErr != nil || found {
		t.Fatalf("ledger-excluded block remained eligible victim: %+v/%t/%v", victim, found, selectErr)
	}
	if victim, found, err := checkDataVictimAgainstReference(t, device, layout, retiringVictim); err != nil || found || victim != (ftlerasevictim.CopyAwareVictim{}) {
		t.Fatalf("draining victim remained eligible: %+v/%t/%v", victim, found, err)
	}
	factoryBad, err := ftlallocationretirement.New(6, 2, []int64{0})
	if err != nil {
		t.Fatal(err)
	}
	if victim, found, err := checkDataVictimAgainstReference(t, device, layout, factoryBad); err != nil || found || victim != (ftlerasevictim.CopyAwareVictim{}) {
		t.Fatalf("factory-bad victim remained eligible: %+v/%t/%v", victim, found, err)
	}

	// A stale-bearing metadata block is excluded from victim selection even
	// when raw lower-layer writes have placed data there.
	metadataLayout, err := ftlmetadatalayout.New(3, 2, []int64{0})
	if err != nil {
		t.Fatal(err)
	}
	rawDevice, err := ftlnandrelocation.NewWithEraseBlocks(1, 6, 1, 2, 3)
	if err != nil {
		t.Fatal(err)
	}
	rawDevice, _, err = rawDevice.Write(0, []byte{0x61}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	rawDevice, _, err = rawDevice.Write(0, []byte{0x62}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	if victim, found, selectErr := SelectDataVictim(rawDevice, metadataLayout, ledger); selectErr != nil || found {
		t.Fatalf("metadata block remains eligible victim: %+v/%t/%v", victim, found, selectErr)
	}
	if _, found, selectErr := checkDataVictimAgainstReference(t, rawDevice, metadataLayout, ledger); selectErr != nil || found {
		t.Fatalf("metadata-block stale pages eligible, found=%t err=%v", found, selectErr)
	}
}

func TestSelectDataVictimRefusalPrecedenceAndZeroValues(t *testing.T) {
	device, layout, ledger := reclamationCandidate(t, 3)
	var zeroLayout ftlmetadatalayout.Layout
	var zeroLedger ftlallocationretirement.Ledger
	wrongGeometry, err := ftlnandrelocation.NewWithEraseBlocks(1, 8, 1, 2, 3)
	if err != nil {
		t.Fatal(err)
	}
	conflictLedger, err := ftlallocationretirement.New(6, 2, []int64{2})
	if err != nil {
		t.Fatal(err)
	}
	conflictLayout, err := ftlmetadatalayout.New(3, 2, []int64{2})
	if err != nil {
		t.Fatal(err)
	}
	legacy, err := ftlnandrelocation.New(1, 6, 1)
	if err != nil {
		t.Fatal(err)
	}

	active := device
	active, _, err = active.Write(0, []byte{0x71}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	active, _, err = active.Write(0, []byte{0x72}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	active, err = active.BeginEvacuation(0)
	if err != nil {
		t.Fatal(err)
	}
	activeWrongGeometry, err := ftlnandrelocation.NewWithEraseBlocks(1, 8, 1, 2, 3)
	if err != nil {
		t.Fatal(err)
	}
	activeWrongGeometry, _, err = activeWrongGeometry.Write(0, []byte{0x81}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	activeWrongGeometry, _, err = activeWrongGeometry.Write(0, []byte{0x82}, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	activeWrongGeometry, err = activeWrongGeometry.BeginEvacuation(0)
	if err != nil {
		t.Fatal(err)
	}

	for _, test := range []struct {
		name   string
		device ftlnandrelocation.Device
		layout ftlmetadatalayout.Layout
		ledger ftlallocationretirement.Ledger
		want   error
	}{
		{"layout before ledger and geometry", wrongGeometry, zeroLayout, zeroLedger, ftlmetadatalayout.ErrUnconfigured},
		{"layout before active state", active, zeroLayout, zeroLedger, ftlmetadatalayout.ErrUnconfigured},
		{"ledger before geometry", wrongGeometry, layout, zeroLedger, ftlallocationretirement.ErrUnconfigured},
		{"ledger before active state", active, layout, zeroLedger, ftlallocationretirement.ErrUnconfigured},
		{"composition conflict before device geometry", wrongGeometry, conflictLayout, conflictLedger, ftlmetadatafences.ErrMetadataBlockExcluded},
		{"geometry mismatch", wrongGeometry, layout, ledger, ErrGeometryMismatch},
		{"geometry before active state", activeWrongGeometry, layout, ledger, ErrGeometryMismatch},
		{"legacy device geometry mismatch", legacy, layout, ledger, ErrGeometryMismatch},
		{"active after geometry", active, layout, ledger, ftlnandrelocation.ErrEvacuationActive},
	} {
		t.Run(test.name, func(t *testing.T) {
			before := test.device.Snapshot()
			victim, found, err := SelectDataVictim(test.device, test.layout, test.ledger)
			if !errors.Is(err, test.want) {
				t.Fatalf("refusal precedence mismatch: got %v, want %v", err, test.want)
			}
			if found || victim != (ftlerasevictim.CopyAwareVictim{}) {
				t.Fatalf("victim=%+v/%t/%v, want zero/false/%v", victim, found, err, test.want)
			}
			if !sameSnapshot(test.device.Snapshot(), before) {
				t.Fatal("selector refusal changed its predecessor")
			}
		})
	}
}

func TestSelectDataVictimMaximumGeometryAndSignedBoundaries(t *testing.T) {
	device, err := ftlnandrelocation.NewWithEraseBlocks(64, 128, 1, 2, 9_007_199_254_740_991)
	if err != nil {
		t.Fatal(err)
	}
	metadata := []int64{63}
	layout, ledger := validInputs(t, 64, 2, metadata, nil)
	if _, found, selectErr := checkDataVictimAgainstReference(t, device, layout, ledger); selectErr != nil || found {
		t.Fatalf("maximum geometry no-victim result=%t/%v", found, selectErr)
	}
	if _, err := ftlmetadatalayout.New(64, int64(^uint64(0)>>1), []int64{0}); !errors.Is(err, ftlmetadatalayout.ErrGeometry) {
		t.Fatalf("signed geometry boundary err=%v", err)
	}
}

func TestSeededDataVictimHistoriesMatchIndependentEvaluator(t *testing.T) {
	for seed := int64(0); seed < 32; seed++ {
		rng := rand.New(rand.NewSource(seed))
		device, err := ftlnandrelocation.NewWithEraseBlocks(3, 8, 1, 2, 3)
		if err != nil {
			t.Fatal(err)
		}
		layout, ledger := validInputs(t, 4, 2, []int64{3}, nil)
		for step := 0; step < 96; step++ {
			command := rng.Intn(8)
			if command < 6 {
				device, _, _ = WriteData(device, layout, ledger, int64(rng.Intn(3)), []byte{byte(rng.Intn(256))}, completeCut())
			} else {
				device, _, _ = EraseDataBlock(device, layout, ledger, int64(rng.Intn(3)), ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0})
			}
			if _, _, err := checkDataVictimAgainstReference(t, device, layout, ledger); err != nil {
				t.Fatalf("seed=%d step=%d: %v", seed, step, err)
			}
		}
	}
}

func FuzzSelectDataVictimHistories(f *testing.F) {
	f.Add([]byte{0, 1, 1, 7, 0, 2, 3, 6})
	f.Add([]byte{0xff, 0x80, 0x20, 0x40, 0x09})
	f.Add([]byte{1, 1, 1, 0, 6, 6, 2, 7, 3, 4})
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 512 {
			commands = commands[:512]
		}
		device, err := ftlnandrelocation.NewWithEraseBlocks(3, 8, 1, 2, 3)
		if err != nil {
			t.Fatal(err)
		}
		layout, ledger := validInputs(t, 4, 2, []int64{3}, nil)
		for _, command := range commands {
			if command%4 != 0 {
				device, _, _ = WriteData(device, layout, ledger, int64((command>>2)%3), []byte{command}, completeCut())
			} else {
				device, _, _ = EraseDataBlock(device, layout, ledger, int64((command>>2)%3), ftlnandrelocation.EraseCut{
					Kind: nandblockerasecuts.AfterPrefix, PrefixPages: int((command >> 5) % 3),
				})
			}
			if _, _, err := checkDataVictimAgainstReference(t, device, layout, ledger); err != nil {
				t.Fatal(err)
			}
		}
	})
}

func reclamationCandidate(t *testing.T, maxErases uint64) (ftlnandrelocation.Device, ftlmetadatalayout.Layout, ftlallocationretirement.Ledger) {
	t.Helper()
	device, err := ftlnandrelocation.NewWithEraseBlocks(1, 6, 1, 2, maxErases)
	if err != nil {
		t.Fatal(err)
	}
	layout, ledger := validInputs(t, 3, 2, []int64{2}, nil)
	return device, layout, ledger
}

func checkDataVictimAgainstReference(
	t *testing.T,
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
) (ftlerasevictim.CopyAwareVictim, bool, error) {
	t.Helper()
	before := device.Snapshot()
	beforeFences, err := ftlmetadatafences.ObserveFences(layout, ledger)
	if err != nil {
		return ftlerasevictim.CopyAwareVictim{}, false, err
	}
	observation, err := device.ObserveReclamation()
	if err != nil {
		return ftlerasevictim.CopyAwareVictim{}, false, err
	}
	got, found, err := SelectDataVictim(device, layout, ledger)
	want, wantFound := referenceDataVictim(observation, beforeFences)
	if err != nil || found != wantFound || got != want {
		t.Fatalf("SelectDataVictim=%+v/%t/%v, independent result=%+v/%t", got, found, err, want, wantFound)
	}
	if !sameSnapshot(device.Snapshot(), before) {
		t.Fatal("selection mutated retained device media or mapping")
	}
	afterFences, err := ftlmetadatafences.ObserveFences(layout, ledger)
	if err != nil || !reflect.DeepEqual(afterFences, beforeFences) {
		t.Fatalf("selection changed layout/ledger fences: %+v/%v versus %+v", afterFences, err, beforeFences)
	}
	if found {
		plan, planErr := device.PlanRetirementDrain(got.Block, beforeFences.DataExcluded)
		if planErr != nil || int64(len(plan.Copies)) != got.LivePages {
			t.Fatalf("victim plan has %d copies for %d live pages: %+v/%v", len(plan.Copies), got.LivePages, plan, planErr)
		}
		for _, move := range plan.Copies {
			block := int(move.DestinationPhysical / observation.PagesPerBlock)
			if beforeFences.DataExcluded[block] || observation.Blocks[block].IncompleteErase {
				t.Fatalf("fenced plan selected excluded destination %+v", move)
			}
		}
	}
	return got, found, err
}

func referenceDataVictim(
	observation ftlnandrelocation.ReclamationObservation,
	fences ftlmetadatafences.Fences,
) (ftlerasevictim.CopyAwareVictim, bool) {
	blockCount := len(observation.Blocks)
	var freeDestinations int64
	for physical, status := range observation.PhysicalStatus {
		block := physical / int(observation.PagesPerBlock)
		if status == ftlpagemap.Free && !fences.DataExcluded[block] && !observation.Blocks[block].IncompleteErase {
			freeDestinations++
		}
	}
	var best ftlerasevictim.CopyAwareVictim
	var bestDenominator int64
	found := false
	for block := 0; block < blockCount; block++ {
		progress := observation.Blocks[block]
		if fences.DataExcluded[block] || progress.IncompleteErase || progress.CompletedErases >= observation.MaxCompletedErases {
			continue
		}
		var stale, live, localFree int64
		first := block * int(observation.PagesPerBlock)
		end := first + int(observation.PagesPerBlock)
		for physical := first; physical < end; physical++ {
			switch observation.PhysicalStatus[physical] {
			case ftlpagemap.Stale:
				stale++
			case ftlpagemap.Live:
				live++
			case ftlpagemap.Free:
				if !fences.DataExcluded[block] && !progress.IncompleteErase {
					localFree++
				}
			}
		}
		if stale == 0 || freeDestinations-localFree < live {
			continue
		}
		denominator := live + 1
		better := !found || stale*bestDenominator > best.StalePages*denominator
		if found && stale*bestDenominator == best.StalePages*denominator {
			better = stale > best.StalePages || stale == best.StalePages && int64(block) < best.Block
		}
		if better {
			best = ftlerasevictim.CopyAwareVictim{
				Block: int64(block), FirstPhysical: int64(first), PageCount: observation.PagesPerBlock,
				StalePages: stale, LivePages: live, FreeDestinations: freeDestinations - localFree,
			}
			bestDenominator = denominator
			found = true
		}
	}
	return best, found
}
