package ftlmetadatadevice

import (
	"errors"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftleraseintentselector "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-selector"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlprotectederaseintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-protected-erase-intent"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

// ErrMetadataWindowFull reports that a missing authority has no erased slot
// at which to append its next intent.
var ErrMetadataWindowFull = errors.New("metadata device: append-only metadata window is full")

// EraseIntentPublication identifies a newly programmed or recovered durable
// intent for one target block and its current erase generation.
type EraseIntentPublication struct {
	Metadata MetadataSlotAddress
	Sequence uint64
	Durable  bool
	Reused   bool
	Program  ftlnandrelocation.UnownedProgramReceipt
}

// PublishDataEraseIntent reuses one current installed intent or appends the
// next sequence at the scanned window's first erased slot.
func PublishDataEraseIntent(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	block int64,
	cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, EraseIntentPublication, error) {
	if err := qualifyDataErase(device, layout, ledger, block); err != nil {
		return device, EraseIntentPublication{}, err
	}
	window, err := ReadAppendOnlyMetadataWindow(device, layout, ledger, profile)
	if err != nil {
		return device, EraseIntentPublication{}, err
	}
	return publishDataEraseIntentWithWindow(device, layout, ledger, profile, window, block, cut)
}

// publishDataEraseIntentWithWindow reuses selected authority before requesting
// a successor sequence for a new capture.
func publishDataEraseIntentWithWindow(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	window MetadataAppendWindow,
	block int64,
	cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, EraseIntentPublication, error) {
	physical, err := device.ObserveBlock(block)
	if err != nil {
		return device, EraseIntentPublication{}, err
	}
	selection, err := ftleraseintentselector.SelectUnique(block, physical.CompletedErases, window.Accepted)
	if err == nil {
		capture, captureErr := device.CaptureEraseIntent(block, selection.Sequence)
		if captureErr != nil {
			return device, EraseIntentPublication{}, captureErr
		}
		if checkErr := ftlprotectederaseintent.CheckCapturedIntent(selection.Record, capture); checkErr != nil {
			return device, EraseIntentPublication{}, checkErr
		}
		return device, EraseIntentPublication{
			Metadata: MetadataSlotAddress{Block: selection.Record.Block, Page: selection.Record.Page},
			Sequence: selection.Sequence,
			Durable:  true,
			Reused:   true,
		}, nil
	}
	if err != ftleraseintentselector.ErrMissingIntent {
		return device, EraseIntentPublication{}, err
	}

	sequence, err := window.Cursor.NextSequence()
	if err != nil {
		return device, EraseIntentPublication{}, err
	}
	capture, err := device.CaptureEraseIntent(block, sequence)
	if err != nil {
		return device, EraseIntentPublication{}, err
	}
	if !window.HasNext {
		return device, EraseIntentPublication{}, ErrMetadataWindowFull
	}
	next, receipt, err := ProgramEraseIntentSlot(device, layout, ledger, profile, window.Next.Block, window.Next.Page, capture, cut)
	if err != nil {
		return device, EraseIntentPublication{}, err
	}
	return next, EraseIntentPublication{
		Metadata: window.Next,
		Sequence: sequence,
		Durable:  cut.Kind == nandpageprogramcuts.AfterMedia || cut.Kind == nandpageprogramcuts.Complete,
		Program:  receipt,
	}, nil
}
