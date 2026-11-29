// Package ftlcheckpointprotectedsuccessor publishes a versioned checkpoint
// successor from one captured NAND image.
package ftlcheckpointprotectedsuccessor

import (
	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlcheckpointbankpublish "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publish"
	ftlcheckpointbankreplacement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-replacement"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatadevice "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-device"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

// Result contains both the publisher's ordered prefix and the last lower
// physical program receipt. LastProgram is zero when no program callback ran.
type Result struct {
	Publication ftlcheckpointbankpublish.Receipt
	LastProgram ftlnandrelocation.UnownedProgramReceipt
}

// Publish prepares and publishes one protected successor. It captures media
// once and uses that same image for predecessor preparation and every target
// preflight read. The caller must keep the input device and arguments stable
// for the duration of this synchronous operation.
//
// Before the first program, any refusal returns the original device and a zero
// Result. Once a program is attempted, the returned device is the exact latest
// lower device, including an effect whose acknowledgement was lost; lower
// errors and acknowledgements are forwarded without reinterpretation.
func Publish(
	device ftlnandrelocation.Device,
	metadata ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	bankA, bankB []int64,
	cutForSlot func(slot ftlcheckpointlayout.Slot) ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, Result, error) {
	media, err := device.ObserveMedia()
	if err != nil {
		return device, Result{}, err
	}
	successor, err := ftlcheckpointbankreplacement.PrepareCapturedSuccessor(
		media, metadata, profile, bankA, bankB,
	)
	if err != nil {
		return device, Result{}, err
	}

	read := func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if slot.Block < 0 || slot.Block >= int64(len(media.Blocks)) {
			return nandpageprogramcuts.PageState{}, nandinservicereadfaults.ErrBlock
		}
		raw, readErr := ftlmetadataslotreader.ObserveRawSlot(
			media.Blocks[int(slot.Block)], profile, slot.Block, slot.Page,
		)
		if readErr != nil {
			return nandpageprogramcuts.PageState{}, readErr
		}
		return nandpageprogramcuts.PageState{Bytes: raw.Bytes[:], Programmed: raw.Programmed}, nil
	}

	latest := device
	var lastProgram ftlnandrelocation.UnownedProgramReceipt
	program := func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
		cut := ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
		if cutForSlot != nil {
			cut = cutForSlot(slot)
		}
		next, receipt, programErr := ftlmetadatadevice.ProgramCheckpointSlot(
			latest, metadata, ledger, profile, slot.Block, slot.Page, payload, cut,
		)
		// The lower API owns power-cut truth: retain its returned value and
		// receipt even when the acknowledgement or error says this call failed.
		latest = next
		lastProgram = receipt
		return receipt.Acknowledged, programErr
	}

	publication, publishErr := ftlcheckpointbankpublish.PublishSuccessor(
		successor.Area,
		successor.Target,
		successor.Generation,
		successor.Snapshot,
		0,
		ftlcheckpointbankpublicationplan.Predecessor{
			Generation: successor.PredecessorGeneration,
			LeadErases: successor.PredecessorLeadErases,
		},
		read,
		program,
	)
	return latest, Result{Publication: publication, LastProgram: lastProgram}, publishErr
}
