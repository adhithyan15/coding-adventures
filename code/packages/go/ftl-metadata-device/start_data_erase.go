package ftlmetadatadevice

import (
	"errors"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftleraseintentselector "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-selector"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlprotectederaseintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-protected-erase-intent"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

// ErrIntentMetadataGenerationMismatch reports that the selected metadata page
// has been erased and rewritten since the accepted observation was read.
var ErrIntentMetadataGenerationMismatch = errors.New("metadata device: selected intent metadata generation changed")

// StartDataEraseWithIntent validates one admitted intent against a fresh role
// capture and installed reread immediately before issuing the raw erase.
func StartDataEraseWithIntent(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	accepted []ftlmetadatarecordreader.Observation,
	block int64,
	sequence uint64,
	cut ftlnandrelocation.EraseCut,
) (ftlnandrelocation.Device, ftlnandrelocation.EraseReceipt, error) {
	if err := qualifyDataErase(device, layout, ledger, block); err != nil {
		return device, ftlnandrelocation.EraseReceipt{}, err
	}

	capture, err := device.CaptureEraseIntent(block, sequence)
	if err != nil {
		return device, ftlnandrelocation.EraseReceipt{}, err
	}
	selection, err := ftleraseintentselector.SelectUnique(capture.Block, capture.CompletedErases, accepted)
	if err != nil {
		return device, ftlnandrelocation.EraseReceipt{}, err
	}
	selected := selection.Record

	reread, err := ObserveMetadataRecord(device, layout, ledger, profile, selected.Block, selected.Page)
	if err != nil {
		return device, ftlnandrelocation.EraseReceipt{}, err
	}
	if reread.CompletedErases != selected.CompletedErases {
		return device, ftlnandrelocation.EraseReceipt{}, ErrIntentMetadataGenerationMismatch
	}
	if err := ftlprotectederaseintent.CheckCapturedIntent(reread, selected.Slot.EraseIntent); err != nil {
		return device, ftlnandrelocation.EraseReceipt{}, err
	}
	if err := ftlprotectederaseintent.CheckCapturedIntent(reread, capture); err != nil {
		return device, ftlnandrelocation.EraseReceipt{}, err
	}

	return device.EraseBlock(block, cut)
}
