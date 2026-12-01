// Package ftlcheckpointdisplacedleadqualification verifies whether the lead
// block of a selected version-two checkpoint's displaced bank is still present
// and has the recorded wear, without changing device state.
package ftlcheckpointdisplacedleadqualification

import (
	"errors"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlcheckpointcapturedmount "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-captured-mount"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatadevice "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-device"
	ftlmetadatafences "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-fences"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlterminalowner "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-terminal-owner"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

var (
	ErrSelectedAuthorityNotVersionTwo = errors.New("displaced checkpoint qualification: selected authority is not version two")
	ErrPredecessorAbsent              = errors.New("displaced checkpoint qualification: predecessor checkpoint is absent")
	ErrLeadAlreadyErased              = errors.New("displaced checkpoint qualification: predecessor lead is already erased")
	ErrPredecessorEraseAdvanced       = errors.New("displaced checkpoint qualification: predecessor lead wear advanced but block is not erased")
	ErrPredecessorGenerationMismatch  = errors.New("displaced checkpoint qualification: predecessor generation does not match")
	ErrPredecessorLeadWearMismatch    = errors.New("displaced checkpoint qualification: predecessor lead wear does not match")
)

// Result reports scalar evidence from one captured media observation.
type Result struct {
	SuccessorBank        ftlcheckpointlayout.Bank
	SuccessorGeneration  uint64
	DisplacedBank        ftlcheckpointlayout.Bank
	DisplacedGeneration  uint64
	LeadBlock            int64
	PriorCompletedErases uint64
}

// Qualify validates the selected version-two authority, its durable and live
// owner fences, and the displaced bank's exact lead state. It is read-only.
func Qualify(device ftlnandrelocation.Device, metadata ftlmetadatalayout.Layout, ledger ftlallocationretirement.Ledger, profile nandinservicereadfaults.Profile, bankA, bankB []int64) (Result, error) {
	media, err := device.ObserveMedia()
	if err != nil {
		return Result{}, err
	}
	mounted, err := ftlcheckpointcapturedmount.Mount(media, metadata, profile, bankA, bankB)
	if err != nil {
		return Result{}, err
	}
	state := mounted.Mounted
	if state.PredecessorGeneration == 0 {
		return Result{}, ErrSelectedAuthorityNotVersionTwo
	}
	owners := state.Owners
	if _, err := ftlterminalowner.QualifyImage(media, metadata, profile, owners); err != nil {
		return Result{}, err
	}

	fences, err := ftlmetadatafences.ObserveFences(metadata, ledger)
	if err != nil {
		return Result{}, err
	}
	geometry := device.ReclamationSnapshot()
	if geometry.PagesPerBlock != fences.PagesPerBlock || len(geometry.Blocks) != len(fences.DataExcluded) {
		return Result{}, ftlmetadatadevice.ErrGeometryMismatch
	}
	for block, reserved := range fences.Metadata {
		if !reserved {
			continue
		}
		live, liveErr := device.LivePagesInBlock(int64(block))
		if liveErr != nil {
			return Result{}, liveErr
		}
		if live != 0 {
			return Result{}, ftlmetadatadevice.MetadataBlockHasOwners{Block: int64(block)}
		}
	}

	selected := ftlcheckpointlayout.Bank(state.Authority.Bank)
	displaced := ftlcheckpointlayout.BankA
	if selected == ftlcheckpointlayout.BankA {
		displaced = ftlcheckpointlayout.BankB
	}
	read := func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if slot.Block < 0 || slot.Block >= int64(len(media.Blocks)) {
			return nandpageprogramcuts.PageState{}, nandinservicereadfaults.ErrBlock
		}
		if slot.Page < 0 || slot.Page >= media.PagesPerBlock {
			return nandpageprogramcuts.PageState{}, nandinservicereadfaults.ErrPage
		}
		raw, readErr := ftlmetadataslotreader.ObserveRawSlot(media.Blocks[int(slot.Block)], profile, slot.Block, slot.Page)
		if readErr != nil {
			return nandpageprogramcuts.PageState{}, readErr
		}
		return nandpageprogramcuts.PageState{Bytes: raw.Bytes[:], Programmed: raw.Programmed}, nil
	}
	candidate, found, err := ftlcheckpointbankreader.ReadVersioned(mounted.Area, displaced, read)
	if err != nil {
		return Result{}, err
	}
	recordedWear := state.PredecessorLeadErases
	if found && candidate.Authority.Generation != state.PredecessorGeneration {
		return Result{}, ErrPredecessorGenerationMismatch
	}
	frameBytes := int64(ftlmetadatacheckpointrecord.HeaderSize + ftlmetadatacheckpointrecord.ChecksumSize)
	if found {
		frameBytes = int64(candidate.Authority.CheckpointLength)
	}
	reservation, err := mounted.Area.Reserve(displaced, frameBytes, 0)
	if err != nil {
		return Result{}, err
	}
	lead := reservation.Fragments[0].Block
	observedWear := media.Blocks[int(lead)].CompletedErases
	if !found {
		if observedWear == recordedWear {
			return Result{}, ErrPredecessorAbsent
		}
		if observedWear > recordedWear && observedWear-recordedWear == 1 {
			if fullyErased(media.Blocks[int(lead)]) {
				return Result{}, ErrLeadAlreadyErased
			}
			return Result{}, ErrPredecessorEraseAdvanced
		}
		return Result{}, ErrPredecessorLeadWearMismatch
	}
	if observedWear != recordedWear {
		return Result{}, ErrPredecessorLeadWearMismatch
	}
	if observedWear >= media.MaxCompletedErases {
		return Result{}, nandblockerasecuts.ErrEraseLimit
	}
	return Result{SuccessorBank: selected, SuccessorGeneration: state.Authority.Generation, DisplacedBank: displaced, DisplacedGeneration: candidate.Authority.Generation, LeadBlock: lead, PriorCompletedErases: observedWear}, nil
}

func fullyErased(block nandblockerasecuts.Block) bool {
	if block.IncompleteErase {
		return false
	}
	for _, page := range block.Pages {
		if page.Programmed {
			return false
		}
		for _, b := range page.Bytes {
			if b != 0xff {
				return false
			}
		}
	}
	return true
}
