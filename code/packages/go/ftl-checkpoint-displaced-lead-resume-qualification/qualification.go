// Package ftlcheckpointdisplacedleadresumequalification verifies a warm,
// retained Device can safely resume an incomplete displaced checkpoint lead.
package ftlcheckpointdisplacedleadresumequalification

import (
	"errors"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlcheckpointcapturedmount "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-captured-mount"
	ftlcheckpointdisplacedleadqualification "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-displaced-lead-qualification"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatadevice "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-device"
	ftlmetadatafences "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-fences"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	ftlterminalowner "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-terminal-owner"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

var ErrLeadNotInterrupted = errors.New("displaced checkpoint warm resume: lead is not interrupted")

// QualifyWarm admits a retry against the exact Device value returned by an
// earlier incomplete erase. The caller keeps all inputs stable through return.
// It performs no media effects and returns the E234 scalar qualification shape.
func QualifyWarm(
	device ftlnandrelocation.Device,
	metadata ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	bankA, bankB []int64,
) (ftlcheckpointdisplacedleadqualification.Result, error) {
	var zero ftlcheckpointdisplacedleadqualification.Result
	media, err := device.ObserveMedia()
	if err != nil {
		return zero, err
	}
	mounted, err := ftlcheckpointcapturedmount.Mount(media, metadata, profile, bankA, bankB)
	if err != nil {
		return zero, err
	}
	state := mounted.Mounted
	if state.PredecessorGeneration == 0 {
		return zero, ftlcheckpointdisplacedleadqualification.ErrSelectedAuthorityNotVersionTwo
	}
	if _, err := ftlterminalowner.QualifyImage(media, metadata, profile, state.Owners); err != nil {
		return zero, err
	}

	fences, err := ftlmetadatafences.ObserveFences(metadata, ledger)
	if err != nil {
		return zero, err
	}
	roles, err := device.ObserveReclamation()
	if err != nil {
		return zero, err
	}
	if roles.PagesPerBlock != fences.PagesPerBlock || len(roles.Blocks) != len(fences.DataExcluded) ||
		roles.PagesPerBlock != media.PagesPerBlock || len(roles.Blocks) != len(media.Blocks) ||
		roles.MaxCompletedErases != media.MaxCompletedErases {
		return zero, ftlmetadatadevice.ErrGeometryMismatch
	}
	for block, reserved := range fences.Metadata {
		if !reserved {
			continue
		}
		first := int64(block) * roles.PagesPerBlock
		end := first + roles.PagesPerBlock
		for physical := first; physical < end; physical++ {
			if roles.PhysicalStatus[int(physical)] == ftlpagemap.Live {
				return zero, ftlmetadatadevice.MetadataBlockHasOwners{Block: int64(block)}
			}
		}
	}

	selected := ftlcheckpointlayout.Bank(state.Authority.Bank)
	displaced := ftlcheckpointlayout.BankA
	if selected == ftlcheckpointlayout.BankA {
		displaced = ftlcheckpointlayout.BankB
	}
	minimumFrameBytes := int64(ftlmetadatacheckpointrecord.HeaderSize + ftlmetadatacheckpointrecord.ChecksumSize)
	reservation, err := mounted.Area.Reserve(displaced, minimumFrameBytes, 0)
	if err != nil {
		return zero, err
	}
	lead := reservation.Fragments[0].Block
	block := media.Blocks[int(lead)]
	recordedWear := state.PredecessorLeadErases
	observedWear := block.CompletedErases
	if !block.IncompleteErase {
		if observedWear > recordedWear && observedWear-recordedWear == 1 {
			if fullyErased(block) {
				return zero, ftlcheckpointdisplacedleadqualification.ErrLeadAlreadyErased
			}
			return zero, ftlcheckpointdisplacedleadqualification.ErrPredecessorEraseAdvanced
		}
		if observedWear != recordedWear {
			return zero, ftlcheckpointdisplacedleadqualification.ErrPredecessorLeadWearMismatch
		}
		return zero, ErrLeadNotInterrupted
	}
	if observedWear != recordedWear {
		return zero, ftlcheckpointdisplacedleadqualification.ErrPredecessorLeadWearMismatch
	}
	if observedWear >= media.MaxCompletedErases {
		return zero, nandblockerasecuts.ErrEraseLimit
	}

	first := int(lead * roles.PagesPerBlock)
	end := first + int(roles.PagesPerBlock)
	stale := false
	for _, status := range roles.PhysicalStatus[first:end] {
		switch status {
		case ftlpagemap.Free:
		case ftlpagemap.Stale:
			stale = true
		default:
			return zero, ftlnandrelocation.ErrIneligibleBlock
		}
	}
	if !stale {
		return zero, ftlnandrelocation.ErrIneligibleBlock
	}
	return ftlcheckpointdisplacedleadqualification.Result{
		SuccessorBank:        selected,
		SuccessorGeneration:  state.Authority.Generation,
		DisplacedBank:        displaced,
		DisplacedGeneration:  state.PredecessorGeneration,
		LeadBlock:            lead,
		PriorCompletedErases: observedWear,
	}, nil
}

func fullyErased(block nandblockerasecuts.Block) bool {
	for _, page := range block.Pages {
		if page.Programmed {
			return false
		}
		for _, value := range page.Bytes {
			if value != 0xff {
				return false
			}
		}
	}
	return true
}
