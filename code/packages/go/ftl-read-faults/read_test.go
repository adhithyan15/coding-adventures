package ftlreadfaults

import (
	"bytes"
	"errors"
	"fmt"
	"math"
	"math/rand"
	"reflect"
	"testing"

	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestProfileAndDeviceGeometryPrecedence(t *testing.T) {
	var zeroDevice ftlnandrelocation.Device
	var zeroFaults nandinservicereadfaults.Profile
	if data, present, err := Read(zeroDevice, zeroFaults, -1); data != nil || present || err != nandinservicereadfaults.ErrUnconfigured {
		t.Fatalf("zero profile must win: %x/%t/%v", data, present, err)
	}
	if report, err := ReportBlock(zeroDevice, zeroFaults, math.MinInt64); !reflect.DeepEqual(report, BlockFaultReport{}) || err != nandinservicereadfaults.ErrUnconfigured {
		t.Fatalf("zero profile ReportBlock = %+v/%v; want zero report and unconfigured", report, err)
	}
	if claim, prepared, err := PrepareLoss(zeroDevice, zeroFaults, math.MinInt64); claim != (LossClaim{}) || prepared || err != nandinservicereadfaults.ErrUnconfigured {
		t.Fatalf("zero profile PrepareLoss=%+v/%t/%v; want zero claim and unconfigured", claim, prepared, err)
	}
	if err := ValidateLoss(zeroDevice, zeroFaults, LossClaim{}); err != nandinservicereadfaults.ErrUnconfigured {
		t.Fatalf("zero profile ValidateLoss error=%v; want unconfigured", err)
	}

	faults := mustFaultProfile(t, 2, 2)
	legacy, err := ftlnandrelocation.New(1, 3, 1)
	if err != nil {
		t.Fatal(err)
	}
	wrongBlocks := mustDevice(t, 1, 6, 2, 2)
	wrongWidth := mustDevice(t, 1, 4, 2, 1)
	for _, device := range []struct {
		name   string
		device ftlnandrelocation.Device
	}{{"zero", zeroDevice}, {"legacy", legacy}, {"wrong blocks", wrongBlocks}, {"wrong width", wrongWidth}} {
		t.Run(device.name, func(t *testing.T) {
			if data, present, got := Read(device.device, faults, math.MinInt64); data != nil || present || got != ErrGeometryMismatch {
				t.Fatalf("geometry must precede signed logical address: %x/%t/%v", data, present, got)
			}
			if report, got := ReportBlock(device.device, faults, math.MinInt64); !reflect.DeepEqual(report, BlockFaultReport{}) || got != ErrGeometryMismatch {
				t.Fatalf("device geometry must precede signed block address: %+v/%v", report, got)
			}
			if claim, prepared, got := PrepareLoss(device.device, faults, math.MinInt64); claim != (LossClaim{}) || prepared || got != ErrGeometryMismatch {
				t.Fatalf("device geometry must precede signed claim address: %+v/%t/%v", claim, prepared, got)
			}
			if got := ValidateLoss(device.device, faults, LossClaim{}); got != ErrGeometryMismatch {
				t.Fatalf("device geometry ValidateLoss=%v; want mismatch", got)
			}
		})
	}

	matching := mustDevice(t, 1, 4, 2, 2)
	markedFaults, err := faults.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	for _, logical := range []int64{-1, 1, math.MinInt64, math.MaxInt64} {
		if data, present, got := Read(matching, markedFaults, logical); data != nil || present || got != ftlpagemap.ErrInvalidLogicalPage {
			t.Errorf("matching geometry Read(%d) = %x/%t/%v; want exact page-map address error", logical, data, present, got)
		}
		if claim, prepared, got := PrepareLoss(matching, markedFaults, logical); claim != (LossClaim{}) || prepared || got != ftlpagemap.ErrInvalidLogicalPage {
			t.Errorf("matching geometry PrepareLoss(%d)=%+v/%t/%v; want exact page-map address error", logical, claim, prepared, got)
		}
	}
	if data, present, err := Read(matching, markedFaults, 0); data != nil || present || err != nil {
		t.Fatalf("absent mapping = %x/%t/%v; want nil/absent/nil", data, present, err)
	}
	markedFaults, err = markedFaults.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	if data, present, err := Read(matching, markedFaults, 0); data != nil || present || err != nil {
		t.Fatalf("absent mapping in all-unavailable geometry = %x/%t/%v; want nil/absent/nil", data, present, err)
	}
	for _, block := range []int64{math.MinInt64, -1, 2, math.MaxInt64} {
		if report, got := ReportBlock(matching, markedFaults, block); !reflect.DeepEqual(report, BlockFaultReport{}) || got != ftlnandrelocation.ErrInvalidBlockIndex {
			t.Errorf("ReportBlock(%d) = %+v/%v; want zero report and invalid block", block, report, got)
		}
	}
}

func TestReportBlockHealthyAndUnavailableEmptyBlocks(t *testing.T) {
	device := mustDevice(t, 1, 4, 1, 2)
	faults := mustFaultProfile(t, 2, 2)
	if report, err := ReportBlock(device, faults, 0); err != nil || !reflect.DeepEqual(report, BlockFaultReport{}) {
		t.Fatalf("healthy empty block report=%+v error=%v; want zero report", report, err)
	}
	faults, err := faults.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	report, err := ReportBlock(device, faults, 1)
	if err != nil || !report.Unavailable || report.Owners == nil || len(report.Owners) != 0 {
		t.Fatalf("unavailable empty block report=%+v error=%v; want unavailable with owned empty list", report, err)
	}
}

func TestReportBlockOwnersAreDetachedAndMatchTypedReads(t *testing.T) {
	device := mustDevice(t, 2, 6, 1, 2)
	for logical := int64(0); logical < 2; logical++ {
		var err error
		device, _, err = device.Write(logical, []byte{byte(0x30 + logical)}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
	}
	faults := mustFaultProfile(t, 3, 2)
	faults, err := faults.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	report, err := ReportBlock(device, faults, 0)
	if err != nil || !reflect.DeepEqual(report, BlockFaultReport{Unavailable: true, Owners: []UnavailableOwner{{Logical: 0, Physical: 0}, {Logical: 1, Physical: 1}}}) {
		t.Fatalf("initial report=%+v error=%v", report, err)
	}
	for _, owner := range report.Owners {
		data, present, readErr := Read(device, faults, owner.Logical)
		var unavailable UnavailableOwner
		if data != nil || present || !errors.As(readErr, &unavailable) || unavailable != owner {
			t.Fatalf("owner %+v does not match typed Read: %x/%t/%+v", owner, data, present, readErr)
		}
	}
	report.Owners[0] = UnavailableOwner{Logical: 1, Physical: 99}
	if again, err := ReportBlock(device, faults, 0); err != nil || !reflect.DeepEqual(again, BlockFaultReport{Unavailable: true, Owners: []UnavailableOwner{{Logical: 0, Physical: 0}, {Logical: 1, Physical: 1}}}) {
		t.Fatalf("mutating returned owner list changed later report: %+v/%v", again, err)
	}
}

func TestPrepareLossRequiresUnavailableCurrentOwner(t *testing.T) {
	device := mustDevice(t, 2, 6, 1, 2)
	device, _, err := device.Write(0, []byte{0x10}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	faults := mustFaultProfile(t, 3, 2)
	if claim, prepared, err := PrepareLoss(device, faults, 0); claim != (LossClaim{}) || prepared || err != nil {
		t.Fatalf("healthy owner PrepareLoss=%+v/%t/%v; want zero/false/nil", claim, prepared, err)
	}
	if claim, prepared, err := PrepareLoss(device, faults, 1); claim != (LossClaim{}) || prepared || err != nil {
		t.Fatalf("absent owner PrepareLoss=%+v/%t/%v; want zero/false/nil", claim, prepared, err)
	}
	faults, err = faults.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	claim, prepared, err := PrepareLoss(device, faults, 0)
	if err != nil || !prepared || claim.Owner() != (UnavailableOwner{Logical: 0, Physical: 0}) {
		t.Fatalf("unavailable owner PrepareLoss=%+v/%t/%v", claim.Owner(), prepared, err)
	}
	if err := ValidateLoss(device, faults, claim); err != nil {
		t.Fatalf("current unavailable claim failed validation: %v", err)
	}
	if err := ValidateLoss(device, mustFaultProfile(t, 3, 2), claim); err != ErrLossBlockReadable {
		t.Fatalf("claim with replaced readable profile error=%v; want ErrLossBlockReadable", err)
	}
	if err := ValidateLoss(device, faults, LossClaim{}); err != ErrLossClaimStale {
		t.Fatalf("zero claim validation error=%v; want ErrLossClaimStale", err)
	}
	if claim.Owner() != (UnavailableOwner{Logical: 0, Physical: 0}) {
		t.Fatal("Owner did not return the captured coordinates")
	}
	newerProfile, err := faults.MarkUnavailable(1)
	if err != nil || ValidateLoss(device, newerProfile, claim) != nil || ValidateLoss(device, faults, claim) != nil {
		t.Fatalf("retained unavailable profiles changed claim validity: %v", err)
	}
}

func TestPrepareLossAndValidateLossKeepGeometryAndAddressPrecedence(t *testing.T) {
	device := mustDevice(t, 1, 4, 1, 2)
	faults := mustFaultProfile(t, 2, 2)
	for _, logical := range []int64{-1, math.MinInt64, 1, math.MaxInt64} {
		if claim, prepared, err := PrepareLoss(device, faults, logical); claim != (LossClaim{}) || prepared || err != ftlpagemap.ErrInvalidLogicalPage {
			t.Errorf("PrepareLoss(%d)=%+v/%t/%v; want invalid logical", logical, claim, prepared, err)
		}
	}
	profileOnly, err := nandinservicereadfaults.New(3, 2)
	if err != nil {
		t.Fatal(err)
	}
	if claim, prepared, err := PrepareLoss(device, profileOnly, math.MinInt64); claim != (LossClaim{}) || prepared || err != ErrGeometryMismatch {
		t.Fatalf("profile/device mismatch PrepareLoss=%+v/%t/%v", claim, prepared, err)
	}
	if err := ValidateLoss(device, profileOnly, LossClaim{}); err != ErrGeometryMismatch {
		t.Fatalf("profile/device mismatch ValidateLoss=%v; want ErrGeometryMismatch", err)
	}
}

func TestLossClaimSurvivesPartialReplacementButNotPublication(t *testing.T) {
	device := mustDevice(t, 1, 6, 1, 2)
	device, _, err := device.Write(0, []byte{0x44}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	faults := mustFaultProfile(t, 3, 2)
	faults, err = faults.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	claim, prepared, err := PrepareLoss(device, faults, 0)
	if err != nil || !prepared {
		t.Fatalf("PrepareLoss=%+v/%t/%v", claim.Owner(), prepared, err)
	}
	beforeAccept, _, err := device.Write(0, []byte{0x44}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.BeforeAccept})
	if err != nil || ValidateLoss(beforeAccept, faults, claim) != nil {
		t.Fatalf("claim did not survive pre-accept cut: %v", err)
	}
	partial, _, err := beforeAccept.Write(0, []byte{0x44}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	if err != nil || ValidateLoss(partial, faults, claim) != nil {
		t.Fatalf("claim did not survive partial replacement: %v", err)
	}
	published, receipt, err := partial.Write(0, []byte{0x44}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if err != nil || !receipt.Published || receipt.Acknowledged {
		t.Fatalf("media-ready replacement=%+v/%v", receipt, err)
	}
	if err := ValidateLoss(published, faults, claim); err != ErrLossClaimStale {
		t.Fatalf("published replacement claim error=%v; want ErrLossClaimStale", err)
	}
	if err := ValidateLoss(device, faults, claim); err != nil {
		t.Fatalf("later transition changed retained-ancestor claim: %v", err)
	}
}

func TestLossClaimsDistinguishSiblingPublicationsAndEraseReuse(t *testing.T) {
	base := mustDevice(t, 1, 4, 1, 2)
	base, _, err := base.Write(0, []byte{0x71}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	faults := mustFaultProfile(t, 2, 2)
	faults, err = faults.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	left, _, err := base.Write(0, []byte{0x22}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	right, _, err := base.Write(0, []byte{0x22}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	leftClaim, prepared, err := PrepareLoss(left, faults, 0)
	if err != nil || !prepared {
		t.Fatalf("left sibling claim=%+v/%t/%v", leftClaim.Owner(), prepared, err)
	}
	if leftClaim.Owner() != (UnavailableOwner{Logical: 0, Physical: 1}) || ValidateLoss(left, faults, leftClaim) != nil {
		t.Fatal("left sibling claim did not identify its current published owner")
	}
	if err := ValidateLoss(right, faults, leftClaim); err != ErrLossClaimStale {
		t.Fatalf("equal-byte sibling claim error=%v; want stale publication", err)
	}

	device := mustDevice(t, 1, 4, 1, 2)
	device, _, err = device.Write(0, []byte{0x7a}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	profile := mustFaultProfile(t, 2, 2)
	profile, err = profile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	oldClaim, prepared, err := PrepareLoss(device, profile, 0)
	if err != nil || !prepared {
		t.Fatalf("original reuse claim=%+v/%t/%v", oldClaim.Owner(), prepared, err)
	}
	device, _, err = device.Write(0, []byte{0x7a}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	if err != nil || ValidateLoss(device, profile, oldClaim) != nil {
		t.Fatalf("prefix cut invalidated old claim: %v", err)
	}
	device, _, err = device.Write(0, []byte{0x7a}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.EraseBlock(0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, receipt, err := device.Write(0, []byte{0x7a}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || receipt.Physical != 0 {
		t.Fatalf("reused physical zero write=%+v/%v", receipt, err)
	}
	if err := ValidateLoss(device, profile, oldClaim); err != ErrLossClaimStale {
		t.Fatalf("same-coordinate same-byte reused owner claim error=%v; want stale", err)
	}
	newClaim, prepared, err := PrepareLoss(device, profile, 0)
	if err != nil || !prepared || newClaim.Owner() != oldClaim.Owner() || ValidateLoss(device, profile, newClaim) != nil {
		t.Fatalf("new same-coordinate claim=%+v/%t/%v", newClaim.Owner(), prepared, err)
	}
}

func TestLossClaimTracksCopyPublication(t *testing.T) {
	device := mustDevice(t, 4, 9, 2, 3)
	for _, write := range []struct {
		logical int64
		data    []byte
	}{{0, []byte{0x10, 0x20}}, {1, []byte{0x30, 0x40}}, {2, []byte{0xff, 0xff}}, {1, []byte{0x50, 0x60}}} {
		var err error
		device, _, err = device.Write(write.logical, write.data, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
	}
	plan, err := device.PlanRetirementDrain(0, nil)
	if err != nil || len(plan.Copies) == 0 {
		t.Fatalf("retirement plan=%+v/%v", plan, err)
	}
	profile := mustFaultProfile(t, 3, 3)
	profile, err = profile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	move := plan.Copies[0]
	claim, prepared, err := PrepareLoss(device, profile, move.Logical)
	if err != nil || !prepared {
		t.Fatalf("copy source claim=%+v/%t/%v", claim.Owner(), prepared, err)
	}
	partial, _, err := device.CopyLivePage(0, move, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	if err != nil || ValidateLoss(partial, profile, claim) != nil {
		t.Fatalf("partial copy invalidated source claim: %v", err)
	}
	published, receipt, err := device.CopyLivePage(0, move, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if err != nil || !receipt.Published || receipt.Acknowledged {
		t.Fatalf("AfterMedia copy receipt=%+v/%v", receipt, err)
	}
	if err := ValidateLoss(published, profile, claim); err != ErrLossClaimStale {
		t.Fatalf("published copy source claim error=%v; want stale", err)
	}
}

func TestApplyLossValidatesBeforeSettlingMappingAndPreservesInputs(t *testing.T) {
	device := mustDevice(t, 2, 6, 2, 2)
	device, _, err := device.Write(0, []byte{0x31, 0x32}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	faults := mustFaultProfile(t, 3, 2)
	faults, err = faults.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	claim, prepared, err := PrepareLoss(device, faults, 0)
	if err != nil || !prepared {
		t.Fatalf("PrepareLoss=%+v/%t/%v", claim.Owner(), prepared, err)
	}

	for name, profile := range map[string]struct {
		profile nandinservicereadfaults.Profile
		want    error
	}{
		"unconfigured profile": {profile: nandinservicereadfaults.Profile{}, want: nandinservicereadfaults.ErrUnconfigured},
		"geometry mismatch":    {profile: mustFaultProfile(t, 2, 2), want: ErrGeometryMismatch},
		"readable block":       {profile: mustFaultProfile(t, 3, 2), want: ErrLossBlockReadable},
	} {
		t.Run(name, func(t *testing.T) {
			beforeDevice, beforeProfile := device.Snapshot(), profile.profile.UnavailableBlocks()
			got, gotErr := ApplyLoss(device, profile.profile, claim)
			if gotErr != profile.want || !reflect.DeepEqual(got.Snapshot(), beforeDevice) || !reflect.DeepEqual(device.Snapshot(), beforeDevice) || !reflect.DeepEqual(profile.profile.UnavailableBlocks(), beforeProfile) {
				t.Fatalf("ApplyLoss refusal=%v want=%v or changed input", gotErr, profile.want)
			}
		})
	}

	before := device.Snapshot()
	beforeBlocks := device.ReclamationSnapshot()
	profileBefore := faults.UnavailableBlocks()
	applied, err := ApplyLoss(device, faults, claim)
	if err != nil {
		t.Fatal(err)
	}
	if physical, present, lookupErr := applied.Lookup(0); lookupErr != nil || present || physical != 0 {
		t.Fatalf("applied logical lookup=%d/%t/%v", physical, present, lookupErr)
	}
	after := applied.Snapshot()
	if after.Map.PhysicalStatus[claim.Owner().Physical] != ftlpagemap.Stale || !reflect.DeepEqual(after.Pages, before.Pages) || !reflect.DeepEqual(applied.ReclamationSnapshot(), beforeBlocks) {
		t.Fatalf("ApplyLoss changed media or failed to stale mapped slot: %+v", after)
	}
	if !reflect.DeepEqual(device.Snapshot(), before) || !reflect.DeepEqual(faults.UnavailableBlocks(), profileBefore) {
		t.Fatal("successful ApplyLoss mutated an input value")
	}
	if _, retryErr := ApplyLoss(applied, faults, claim); retryErr != ErrLossClaimStale || !reflect.DeepEqual(applied.Snapshot(), after) {
		t.Fatalf("retry=%v or changed successor", retryErr)
	}
}

func TestApplyLossRespectsReplacementAndCopyPublicationCuts(t *testing.T) {
	base := mustDevice(t, 1, 6, 1, 2)
	base, _, err := base.Write(0, []byte{0x31}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	faults := mustFaultProfile(t, 3, 2)
	faults, _ = faults.MarkUnavailable(0)
	claim, _, _ := PrepareLoss(base, faults, 0)
	partial, _, err := base.Write(0, []byte{0x41}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := ApplyLoss(partial, faults, claim); err != nil {
		t.Fatalf("claim should survive partial replacement: %v", err)
	}
	published, _, err := base.Write(0, []byte{0x41}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if err != nil {
		t.Fatal(err)
	}
	if got, err := ApplyLoss(published, faults, claim); got.Snapshot().Map.LogicalToPhysical[0] != 1 || err != ErrLossClaimStale {
		t.Fatalf("old claim after publication changed successor or error: %v", err)
	}

	copyDevice := mustDevice(t, 4, 9, 2, 3)
	for _, write := range []struct {
		logical int64
		data    []byte
	}{{0, []byte{1, 2}}, {1, []byte{3, 4}}, {2, []byte{5, 6}}, {1, []byte{7, 8}}} {
		copyDevice, _, err = copyDevice.Write(write.logical, write.data, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
	}
	plan, err := copyDevice.PlanRetirementDrain(0, nil)
	if err != nil || len(plan.Copies) == 0 {
		t.Fatalf("copy plan=%+v/%v", plan, err)
	}
	copyFaults := mustFaultProfile(t, 3, 3)
	copyFaults, err = copyFaults.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	source, prepared, err := PrepareLoss(copyDevice, copyFaults, plan.Copies[0].Logical)
	if err != nil || !prepared {
		t.Fatalf("copy source claim=%+v/%t/%v", source.Owner(), prepared, err)
	}
	partialCopy, _, err := copyDevice.CopyLivePage(0, plan.Copies[0], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := ApplyLoss(partialCopy, copyFaults, source); err != nil {
		t.Fatalf("claim should survive partial copy: %v", err)
	}
	readyCopy, _, err := copyDevice.CopyLivePage(0, plan.Copies[0], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := ApplyLoss(readyCopy, copyFaults, source); err != ErrLossClaimStale {
		t.Fatalf("claim after copy publication=%v; want stale", err)
	}
}

func TestApplyLossPreservesActiveEvacuationAndZeroBudgetState(t *testing.T) {
	device, err := ftlnandrelocation.NewWithEraseBlocks(2, 6, 1, 2, 1)
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.Write(0, []byte{0x51}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.Write(0, []byte{0x71}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, err = device.BeginEvacuation(0)
	if err != nil {
		t.Fatal(err)
	}
	profile, err := nandinservicereadfaults.New(3, 2)
	if err != nil {
		t.Fatal(err)
	}
	profile, err = profile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	claim, prepared, err := PrepareLoss(device, profile, 0)
	if err != nil || !prepared {
		t.Fatalf("active device claim=%+v/%t/%v", claim.Owner(), prepared, err)
	}
	beforeProgress, active := device.EvacuationProgress()
	beforeBlocks := device.ReclamationSnapshot()
	result, err := ApplyLoss(device, profile, claim)
	afterProgress, stillActive := result.EvacuationProgress()
	if err != nil || !active || !stillActive || beforeProgress.Block != afterProgress.Block || beforeProgress.RemainingLivePages != 1 || afterProgress.RemainingLivePages != 0 || !reflect.DeepEqual(beforeBlocks, result.ReclamationSnapshot()) {
		t.Fatalf("active evacuation state changed: %v", err)
	}

	zeroBudget, err := ftlnandrelocation.NewWithEraseBlocks(1, 3, 1, 1, 0)
	if err != nil {
		t.Fatal(err)
	}
	zeroBudget, _, err = zeroBudget.Write(0, []byte{0x7f}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	zeroProfile, err := nandinservicereadfaults.New(3, 1)
	if err != nil {
		t.Fatal(err)
	}
	zeroProfile, err = zeroProfile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	zeroClaim, prepared, err := PrepareLoss(zeroBudget, zeroProfile, 0)
	if err != nil || !prepared {
		t.Fatalf("zero-budget claim=%+v/%t/%v", zeroClaim.Owner(), prepared, err)
	}
	if successor, err := ApplyLoss(zeroBudget, zeroProfile, zeroClaim); err != nil || successor.Snapshot().Map.LogicalToPhysical[0] != -1 {
		t.Fatalf("zero-budget ApplyLoss failed: %v", err)
	}
}

func TestUnavailableOwnerIsTypedAndDoesNotChangeDeviceOrProfile(t *testing.T) {
	device := mustDevice(t, 1, 4, 2, 2)
	device, receipt, err := device.Write(0, []byte{0xa1, 0xb2}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || receipt != (ftlnandrelocation.Receipt{Physical: 0, Published: true, Acknowledged: true}) {
		t.Fatalf("initial write = %+v, %v", receipt, err)
	}
	faults := mustFaultProfile(t, 2, 2)
	faults, err = faults.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	deviceBefore := device.Snapshot()
	blocksBefore := device.ReclamationSnapshot()
	faultsBefore := faults.UnavailableBlocks()
	data, present, gotErr := Read(device, faults, 0)
	if data != nil || present || !errors.Is(gotErr, nandinservicereadfaults.ErrBlockUnavailable) {
		t.Fatalf("unavailable owner read = %x/%t/%v", data, present, gotErr)
	}
	var owner UnavailableOwner
	if !errors.As(gotErr, &owner) || owner != (UnavailableOwner{Logical: 0, Physical: 0}) {
		t.Fatalf("UnavailableOwner details = %+v from %T %v", owner, gotErr, gotErr)
	}
	if gotErr.Error() != "logical page 0 is owned by unavailable physical page 0" {
		t.Fatalf("stable owner error text = %q", gotErr.Error())
	}
	if physical, mapped, lookupErr := device.Lookup(0); physical != 0 || !mapped || lookupErr != nil {
		t.Fatalf("failure changed logical owner: %d/%t/%v", physical, mapped, lookupErr)
	}
	if !reflect.DeepEqual(device.Snapshot(), deviceBefore) || !reflect.DeepEqual(device.ReclamationSnapshot(), blocksBefore) {
		t.Fatal("Read changed device media or erase state")
	}
	if !reflect.DeepEqual(faults.UnavailableBlocks(), faultsBefore) {
		t.Fatal("Read changed the fault profile")
	}
	if data, present, err := Read(device, faults, 0); data != nil || present || !errors.As(err, &owner) || owner.Physical != 0 {
		t.Fatalf("repeated failed read changed result: %x/%t/%v", data, present, err)
	}
}

func TestHealthyReadsAreDetachedAndLogicalOwnersAreDistinct(t *testing.T) {
	device := mustDevice(t, 2, 6, 2, 2)
	device, first, err := device.Write(0, []byte{0x10, 0x11}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || first.Physical != 0 {
		t.Fatalf("first write = %+v, %v", first, err)
	}
	device, second, err := device.Write(1, []byte{0x20, 0x21}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || second.Physical != 1 {
		t.Fatalf("second write = %+v, %v", second, err)
	}
	faults := mustFaultProfile(t, 3, 2)
	firstBytes, firstPresent, err := Read(device, faults, 0)
	if err != nil || !firstPresent || !bytes.Equal(firstBytes, []byte{0x10, 0x11}) {
		t.Fatalf("logical zero read = %x/%t/%v", firstBytes, firstPresent, err)
	}
	secondBytes, secondPresent, err := Read(device, faults, 1)
	if err != nil || !secondPresent || !bytes.Equal(secondBytes, []byte{0x20, 0x21}) {
		t.Fatalf("logical one read = %x/%t/%v", secondBytes, secondPresent, err)
	}
	firstBytes[0], secondBytes[0] = 0, 0
	for logical, want := range map[int64][]byte{0: {0x10, 0x11}, 1: {0x20, 0x21}} {
		got, present, err := Read(device, faults, logical)
		if err != nil || !present || !bytes.Equal(got, want) {
			t.Errorf("detached repeat Read(%d) = %x/%t/%v, want %x", logical, got, present, err, want)
		}
	}
}

func TestInterruptedThenPublishedReplacementChangesFaultedOwner(t *testing.T) {
	original := mustDevice(t, 1, 4, 2, 2)
	original, _, err := original.Write(0, []byte{0x31, 0x32}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	faults := mustFaultProfile(t, 2, 2)
	faults, err = faults.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	oldReport, err := ReportBlock(original, faults, 0)
	if err != nil || !reflect.DeepEqual(oldReport, BlockFaultReport{Unavailable: true, Owners: []UnavailableOwner{{Logical: 0, Physical: 0}}}) {
		t.Fatalf("original fault report=%+v error=%v", oldReport, err)
	}

	beforeAccept, receipt, err := original.Write(0, []byte{0x41, 0x42}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.BeforeAccept})
	if err != nil || receipt != (ftlnandrelocation.Receipt{Physical: 1}) {
		t.Fatalf("pre-accept replacement = %+v, %v", receipt, err)
	}
	assertUnavailableAt(t, beforeAccept, faults, 0, 0)
	if report, err := ReportBlock(beforeAccept, faults, 0); err != nil || !reflect.DeepEqual(report, oldReport) {
		t.Fatalf("pre-accept replacement report=%+v/%v; want %+v", report, err, oldReport)
	}

	interrupted, receipt, err := beforeAccept.Write(0, []byte{0x51, 0x52}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1})
	if err != nil || receipt != (ftlnandrelocation.Receipt{Physical: 1}) {
		t.Fatalf("interrupted replacement = %+v, %v", receipt, err)
	}
	assertUnavailableAt(t, interrupted, faults, 0, 0)
	if report, err := ReportBlock(interrupted, faults, 0); err != nil || !reflect.DeepEqual(report, oldReport) {
		t.Fatalf("interrupted replacement report=%+v/%v; want old owner %+v", report, err, oldReport)
	}
	if physical, present, err := interrupted.Lookup(0); physical != 0 || !present || err != nil {
		t.Fatalf("interrupted replacement published owner: %d/%t/%v", physical, present, err)
	}

	published, receipt, err := interrupted.Write(0, []byte{0x61, 0x62}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if err != nil || receipt != (ftlnandrelocation.Receipt{Physical: 2, Published: true}) {
		t.Fatalf("media-ready replacement = %+v, %v", receipt, err)
	}
	if physical, present, err := published.Lookup(0); physical != 2 || !present || err != nil {
		t.Fatalf("published owner = %d/%t/%v; want page 2", physical, present, err)
	}
	if report, err := ReportBlock(published, faults, 0); err != nil || !reflect.DeepEqual(report, BlockFaultReport{Unavailable: true, Owners: []UnavailableOwner{}}) {
		t.Fatalf("old unavailable block report after publication=%+v/%v; want unavailable without current owners", report, err)
	}
	if retained, err := ReportBlock(original, faults, 0); err != nil || !reflect.DeepEqual(retained, oldReport) {
		t.Fatalf("later publication changed retained report=%+v/%v; want %+v", retained, err, oldReport)
	}
	got, present, err := Read(published, faults, 0)
	if err != nil || !present || !bytes.Equal(got, []byte{0x61, 0x62}) {
		t.Fatalf("published owner read = %x/%t/%v", got, present, err)
	}
	got[0] = 0
	if again, present, err := Read(published, faults, 0); err != nil || !present || !bytes.Equal(again, []byte{0x61, 0x62}) {
		t.Fatalf("published read bytes are aliased: %x/%t/%v", again, present, err)
	}
	assertUnavailableAt(t, original, faults, 0, 0)
	assertUnavailableAt(t, interrupted, faults, 0, 0)

	faultsAfter := faults
	faultsAfter, err = faultsAfter.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	assertUnavailableAt(t, published, faultsAfter, 0, 2)
	if data, present, err := Read(published, faults, 0); err != nil || !present || !bytes.Equal(data, []byte{0x61, 0x62}) {
		t.Fatalf("earlier profile acquired later block failure: %x/%t/%v", data, present, err)
	}
}

func TestEverySmallFaultMaskAndReplacementCutMatchesOwnerModel(t *testing.T) {
	cuts := []nandpageprogramcuts.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1},
		{Kind: nandpageprogramcuts.AfterMedia},
		{Kind: nandpageprogramcuts.Complete},
	}
	for mask := 0; mask < 4; mask++ {
		for cutIndex, cut := range cuts {
			t.Run(fmt.Sprintf("mask_%02b_cut_%d", mask, cutIndex), func(t *testing.T) {
				device, model, faults := initialModeledDevice(t, 2, 4, 2, 2)
				device, model = modelAndWrite(t, device, model, 0, []byte{0x10, 0x11}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
				device, model = modelAndWrite(t, device, model, 1, []byte{0x20, 0x21}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
				for block := 0; block < 2; block++ {
					if mask&(1<<block) != 0 {
						var err error
						faults, err = faults.MarkUnavailable(block)
						if err != nil {
							t.Fatal(err)
						}
						model.unavailable[block] = true
					}
				}
				assertModeledState(t, device, faults, model)
				assertModeledReads(t, device, faults, model)
				device, model = modelAndWrite(t, device, model, 0, []byte{0x30, 0x31}, cut)
				assertModeledState(t, device, faults, model)
				assertModeledReads(t, device, faults, model)
			})
		}
	}
}

func TestSeededOwnerHistoriesMatchSeparateMediaModel(t *testing.T) {
	const seed = 0x52454144
	rng := rand.New(rand.NewSource(seed))
	for history := 0; history < 256; history++ {
		device, model, faults := initialModeledDevice(t, 2, 6, 2, 2)
		retainedDevices := []ftlnandrelocation.Device{device}
		retainedSnapshots := []ftlnandrelocation.Snapshot{device.Snapshot()}
		retainedFaults := []nandinservicereadfaults.Profile{faults}
		retainedFaultBlocks := [][]int{faults.UnavailableBlocks()}
		for step := 0; step < 48; step++ {
			switch rng.Intn(3) {
			case 0:
				block := rng.Intn(5) - 1
				next, err := faults.MarkUnavailable(block)
				var want error
				if block < 0 || block >= len(model.unavailable) {
					want = nandinservicereadfaults.ErrBlock
				} else {
					model.unavailable[block] = true
				}
				if err != want {
					t.Fatalf("seed=%d history=%d step=%d mark(%d) error=%v want=%v", seed, history, step, block, err, want)
				}
				faults = next
				retainedFaults = append(retainedFaults, faults)
				retainedFaultBlocks = append(retainedFaultBlocks, faults.UnavailableBlocks())
			case 1:
				logical := int64(rng.Intn(2))
				payload := []byte{byte(rng.Intn(256)), byte(rng.Intn(256))}
				cut := randomWriteCut(rng)
				device, model = modelAndWrite(t, device, model, logical, payload, cut)
				retainedDevices = append(retainedDevices, device)
				retainedSnapshots = append(retainedSnapshots, device.Snapshot())
			case 2:
				logical := int64(rng.Intn(4) - 1)
				assertOneModeledRead(t, device, faults, model, logical)
			}
			assertModeledState(t, device, faults, model)
			for logical := int64(-1); logical <= 2; logical++ {
				assertOneModeledRead(t, device, faults, model, logical)
			}
			for index, previous := range retainedDevices {
				if !reflect.DeepEqual(previous.Snapshot(), retainedSnapshots[index]) {
					t.Fatalf("seed=%d history=%d step=%d prior device %d changed", seed, history, step, index)
				}
			}
			for index, previous := range retainedFaults {
				if !reflect.DeepEqual(previous.UnavailableBlocks(), retainedFaultBlocks[index]) {
					t.Fatalf("seed=%d history=%d step=%d prior profile %d changed", seed, history, step, index)
				}
			}
		}
	}
}

func FuzzReadOwnerHistories(f *testing.F) {
	f.Add([]byte{0, 0x10, 0x11, 0, 1, 0, 1, 0x20, 0x21, 3, 2, 0, 0, 0x30, 0x31, 2})
	f.Add([]byte{1, 0xff, 0x02, 4, 1, 0, 0, 0x44, 0x55, 1})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 128 {
			t.Skip()
		}
		device, model, faults := initialModeledDevice(t, 2, 6, 2, 2)
		for offset := 0; offset+3 < len(data); offset += 4 {
			op := data[offset] % 3
			if op == 0 {
				block := int(int8(data[offset+1]))
				next, err := faults.MarkUnavailable(block)
				var want error
				if block < 0 || block >= len(model.unavailable) {
					want = nandinservicereadfaults.ErrBlock
				} else {
					model.unavailable[block] = true
				}
				if err != want {
					t.Fatalf("mark(%d) error=%v want=%v", block, err, want)
				}
				faults = next
			} else if op == 1 {
				logical := int64(data[offset+1] % 2)
				payload := []byte{data[offset+2], data[offset+3]}
				cut := randomWriteCutValue(data[offset+3])
				device, model = modelAndWrite(t, device, model, logical, payload, cut)
			} else {
				logical := int64(int8(data[offset+1]))
				assertOneModeledRead(t, device, faults, model, logical)
			}
			assertModeledState(t, device, faults, model)
			for logical := int64(-1); logical <= 2; logical++ {
				assertOneModeledRead(t, device, faults, model, logical)
			}
		}
	})
}

type referenceOwnerState struct {
	owners      []int64
	statuses    []ftlpagemap.PhysicalStatus
	pages       []nandpageprogramcuts.PageState
	unavailable []bool
}

func initialModeledDevice(t *testing.T, logicalCount, physicalCount, pageSize int, pagesPerBlock int64) (ftlnandrelocation.Device, referenceOwnerState, nandinservicereadfaults.Profile) {
	t.Helper()
	device := mustDevice(t, int64(logicalCount), int64(physicalCount), pageSize, pagesPerBlock)
	faults := mustFaultProfile(t, physicalCount/int(pagesPerBlock), int(pagesPerBlock))
	model := referenceOwnerState{
		owners:      make([]int64, logicalCount),
		statuses:    make([]ftlpagemap.PhysicalStatus, physicalCount),
		pages:       make([]nandpageprogramcuts.PageState, physicalCount),
		unavailable: make([]bool, physicalCount/int(pagesPerBlock)),
	}
	for index := range model.owners {
		model.owners[index] = -1
	}
	for index := range model.pages {
		model.pages[index].Bytes = []byte{0xff, 0xff}
	}
	return device, model, faults
}

func modelAndWrite(
	t *testing.T,
	device ftlnandrelocation.Device,
	model referenceOwnerState,
	logical int64,
	payload []byte,
	cut nandpageprogramcuts.Cut,
) (ftlnandrelocation.Device, referenceOwnerState) {
	t.Helper()
	before := cloneReferenceOwnerState(model)
	physical := -1
	for index, status := range model.statuses {
		if status == ftlpagemap.Free {
			physical = index
			break
		}
	}
	if physical < 0 {
		next, receipt, err := device.Write(logical, payload, cut)
		if !errors.Is(err, ftlpagemap.ErrNoFreePage) || receipt != (ftlnandrelocation.Receipt{}) || !reflect.DeepEqual(next.Snapshot(), device.Snapshot()) {
			t.Fatalf("full media write refusal = %+v/%v, want atomic no-free-page", receipt, err)
		}
		return device, model
	}

	nextModel := cloneReferenceOwnerState(model)
	receipt := ftlnandrelocation.Receipt{Physical: int64(physical)}
	switch cut.Kind {
	case nandpageprogramcuts.BeforeAccept:
	case nandpageprogramcuts.AfterPrefix:
		page := &nextModel.pages[physical]
		copy(page.Bytes[:cut.PrefixBytes], payload[:cut.PrefixBytes])
		page.Programmed = true
		nextModel.statuses[physical] = ftlpagemap.Stale
	case nandpageprogramcuts.AfterMedia, nandpageprogramcuts.Complete:
		if old := nextModel.owners[logical]; old >= 0 {
			nextModel.statuses[old] = ftlpagemap.Stale
		}
		nextModel.owners[logical] = int64(physical)
		nextModel.statuses[physical] = ftlpagemap.Live
		copy(nextModel.pages[physical].Bytes, payload)
		nextModel.pages[physical].Programmed = true
		receipt.Published = true
		receipt.Acknowledged = cut.Kind == nandpageprogramcuts.Complete
	default:
		t.Fatalf("test generated invalid cut: %+v", cut)
	}
	next, gotReceipt, err := device.Write(logical, payload, cut)
	if err != nil || gotReceipt != receipt {
		t.Fatalf("Write(%d,%x,%+v) receipt=%+v error=%v; want %+v/nil", logical, payload, cut, gotReceipt, err, receipt)
	}
	if !reflect.DeepEqual(next.Snapshot(), snapshotFromReference(nextModel)) {
		t.Fatalf("runtime write state differs from model for cut %+v", cut)
	}
	if !reflect.DeepEqual(device.Snapshot(), snapshotFromReference(before)) {
		t.Fatal("successful write changed predecessor device")
	}
	return next, nextModel
}

func assertModeledState(t *testing.T, device ftlnandrelocation.Device, faults nandinservicereadfaults.Profile, model referenceOwnerState) {
	t.Helper()
	if got, want := device.Snapshot(), snapshotFromReference(model); !reflect.DeepEqual(got, want) {
		t.Fatalf("device snapshot differs from model: got=%+v want=%+v", got, want)
	}
	if got, want := faults.UnavailableBlocks(), modelUnavailableBlocks(model.unavailable); !reflect.DeepEqual(got, want) {
		t.Fatalf("fault list differs from model: got=%v want=%v", got, want)
	}
	for block, unavailable := range model.unavailable {
		want := BlockFaultReport{}
		if unavailable {
			want.Unavailable = true
			want.Owners = make([]UnavailableOwner, 0)
			for logical, physical := range model.owners {
				if physical >= int64(block*2) && physical < int64((block+1)*2) {
					want.Owners = append(want.Owners, UnavailableOwner{Logical: int64(logical), Physical: physical})
				}
			}
		}
		got, err := ReportBlock(device, faults, int64(block))
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Fatalf("ReportBlock(%d) = %+v/%v, want %+v", block, got, err, want)
		}
		for _, owner := range got.Owners {
			data, present, readErr := Read(device, faults, owner.Logical)
			var typed UnavailableOwner
			if data != nil || present || !errors.As(readErr, &typed) || typed != owner {
				t.Fatalf("reported owner %+v differs from typed Read: %x/%t/%+v", owner, data, present, readErr)
			}
		}
	}
	for logical, physical := range model.owners {
		claim, prepared, err := PrepareLoss(device, faults, int64(logical))
		wantPrepared := physical >= 0 && model.unavailable[int(physical)/2]
		if err != nil || prepared != wantPrepared {
			t.Fatalf("PrepareLoss(%d)=%+v/%t/%v want prepared=%t", logical, claim.Owner(), prepared, err, wantPrepared)
		}
		if wantPrepared {
			wantOwner := UnavailableOwner{Logical: int64(logical), Physical: physical}
			if claim.Owner() != wantOwner {
				t.Fatalf("PrepareLoss(%d) owner=%+v want %+v", logical, claim.Owner(), wantOwner)
			}
			if err := ValidateLoss(device, faults, claim); err != nil {
				t.Fatalf("current model loss claim (%d,%d) failed validation: %v", logical, physical, err)
			}
			before := device.Snapshot()
			beforeBlocks := device.ReclamationSnapshot()
			beforeUnavailable := faults.UnavailableBlocks()
			wantApplied := cloneReferenceOwnerState(model)
			wantApplied.owners[logical] = -1
			wantApplied.statuses[int(physical)] = ftlpagemap.Stale
			applied, applyErr := ApplyLoss(device, faults, claim)
			if applyErr != nil || !reflect.DeepEqual(applied.Snapshot(), snapshotFromReference(wantApplied)) {
				t.Fatalf("ApplyLoss(%d) differs from model: %v", logical, applyErr)
			}
			if got := device.Snapshot(); !reflect.DeepEqual(got, before) || !reflect.DeepEqual(device.ReclamationSnapshot(), beforeBlocks) || !reflect.DeepEqual(faults.UnavailableBlocks(), beforeUnavailable) {
				t.Fatal("ApplyLoss changed an input device or fault profile")
			}
			if _, retryErr := ApplyLoss(applied, faults, claim); retryErr != ErrLossClaimStale {
				t.Fatalf("ApplyLoss retry error=%v; want stale claim", retryErr)
			}
		} else if claim != (LossClaim{}) {
			t.Fatalf("healthy or absent PrepareLoss(%d) returned nonzero claim: %+v", logical, claim.Owner())
		}
	}
}

func assertModeledReads(t *testing.T, device ftlnandrelocation.Device, faults nandinservicereadfaults.Profile, model referenceOwnerState) {
	t.Helper()
	for logical := range model.owners {
		assertOneModeledRead(t, device, faults, model, int64(logical))
	}
}

func assertOneModeledRead(t *testing.T, device ftlnandrelocation.Device, faults nandinservicereadfaults.Profile, model referenceOwnerState, logical int64) {
	t.Helper()
	if logical < 0 || logical >= int64(len(model.owners)) {
		data, present, err := Read(device, faults, logical)
		if data != nil || present || err != ftlpagemap.ErrInvalidLogicalPage {
			t.Fatalf("invalid logical Read(%d) = %x/%t/%v", logical, data, present, err)
		}
		return
	}
	physical := model.owners[logical]
	data, present, err := Read(device, faults, logical)
	if physical < 0 {
		if data != nil || present || err != nil {
			t.Fatalf("absent logical Read(%d) = %x/%t/%v", logical, data, present, err)
		}
		return
	}
	if model.unavailable[physical/2] {
		var owner UnavailableOwner
		if data != nil || present || !errors.Is(err, nandinservicereadfaults.ErrBlockUnavailable) || !errors.As(err, &owner) || owner != (UnavailableOwner{Logical: logical, Physical: physical}) {
			t.Fatalf("unavailable logical Read(%d) = %x/%t/%v, owner=%+v", logical, data, present, err, owner)
		}
		return
	}
	if err != nil || !present || !bytes.Equal(data, model.pages[physical].Bytes) {
		t.Fatalf("healthy logical Read(%d) = %x/%t/%v, want %x", logical, data, present, err, model.pages[physical].Bytes)
	}
}

func assertUnavailableAt(t *testing.T, device ftlnandrelocation.Device, faults nandinservicereadfaults.Profile, logical, physical int64) {
	t.Helper()
	data, present, err := Read(device, faults, logical)
	var owner UnavailableOwner
	if data != nil || present || !errors.Is(err, nandinservicereadfaults.ErrBlockUnavailable) || !errors.As(err, &owner) || owner != (UnavailableOwner{Logical: logical, Physical: physical}) {
		t.Fatalf("Read(%d) unavailable owner = %x/%t/%v, typed=%+v; want physical %d", logical, data, present, err, owner, physical)
	}
}

func snapshotFromReference(model referenceOwnerState) ftlnandrelocation.Snapshot {
	mapState := ftlpagemap.Snapshot{
		LogicalToPhysical: append([]int64(nil), model.owners...),
		PhysicalStatus:    append([]ftlpagemap.PhysicalStatus(nil), model.statuses...),
	}
	pages := make([]nandpageprogramcuts.PageState, len(model.pages))
	for index, page := range model.pages {
		pages[index] = nandpageprogramcuts.PageState{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
	}
	return ftlnandrelocation.Snapshot{Map: mapState, Pages: pages}
}

func cloneReferenceOwnerState(model referenceOwnerState) referenceOwnerState {
	result := referenceOwnerState{
		owners:      append([]int64(nil), model.owners...),
		statuses:    append([]ftlpagemap.PhysicalStatus(nil), model.statuses...),
		pages:       make([]nandpageprogramcuts.PageState, len(model.pages)),
		unavailable: append([]bool(nil), model.unavailable...),
	}
	for index, page := range model.pages {
		result.pages[index] = nandpageprogramcuts.PageState{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
	}
	return result
}

func modelUnavailableBlocks(unavailable []bool) []int {
	blocks := make([]int, 0)
	for block, isUnavailable := range unavailable {
		if isUnavailable {
			blocks = append(blocks, block)
		}
	}
	return blocks
}

func randomWriteCut(rng *rand.Rand) nandpageprogramcuts.Cut {
	return randomWriteCutValue(byte(rng.Intn(5)))
}

func randomWriteCutValue(value byte) nandpageprogramcuts.Cut {
	switch value % 5 {
	case 0:
		return nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.BeforeAccept}
	case 1:
		return nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix}
	case 2:
		return nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1}
	case 3:
		return nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}
	default:
		return nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}
	}
}

func mustDevice(t *testing.T, logical, physical int64, pageSize int, pagesPerBlock int64) ftlnandrelocation.Device {
	t.Helper()
	device, err := ftlnandrelocation.NewWithEraseBlocks(logical, physical, pageSize, pagesPerBlock, 1)
	if err != nil {
		t.Fatal(err)
	}
	return device
}

func mustFaultProfile(t *testing.T, blocks, pagesPerBlock int) nandinservicereadfaults.Profile {
	t.Helper()
	profile, err := nandinservicereadfaults.New(blocks, pagesPerBlock)
	if err != nil {
		t.Fatal(err)
	}
	return profile
}
