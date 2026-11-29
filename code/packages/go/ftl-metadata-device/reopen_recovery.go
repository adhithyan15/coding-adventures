package ftlmetadatadevice

import (
	"errors"
	"fmt"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

var (
	ErrUnfencedUnavailableBlock = errors.New("metadata device: unavailable data block is not fenced")
	ErrNoInterruptedErase       = errors.New("metadata device: selected block has no interrupted erase")
)

// UnfencedUnavailableBlockError identifies an unavailable data block that the
// supplied retirement ledger did not exclude.
type UnfencedUnavailableBlockError struct {
	Block int64
}

func (failure UnfencedUnavailableBlockError) Error() string {
	return fmt.Sprintf("%v: block %d", ErrUnfencedUnavailableBlock, failure.Block)
}

func (failure UnfencedUnavailableBlockError) Unwrap() error { return ErrUnfencedUnavailableBlock }

// RecoveredDevice is an immutable reopened device with its current metadata
// and retirement fences retained for subsequent data erases.
type RecoveredDevice struct {
	device  ftlnandrelocation.Device
	layout  ftlmetadatalayout.Layout
	ledger  ftlallocationretirement.Ledger
	profile nandinservicereadfaults.Profile
}

// ReopenCaptured prepares the settled map, restores the matching raw capture,
// then validates current reservation and unavailable-block fences.
func ReopenCaptured(
	media ftlnandrelocation.MediaObservation,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
) (RecoveredDevice, error) {
	prepared, err := PrepareCapturedRecovery(media, layout, profile)
	if err != nil {
		return RecoveredDevice{}, err
	}
	device, err := ftlnandrelocation.RestoreWithInterruptedErases(media, prepared.PageMap)
	if err != nil {
		return RecoveredDevice{}, err
	}
	fences, err := observeDeviceFences(device, layout, ledger)
	if err != nil {
		return RecoveredDevice{}, err
	}
	for _, block := range profile.UnavailableBlocks() {
		if fences.Metadata[block] || fences.DataExcluded[block] {
			continue
		}
		return RecoveredDevice{}, UnfencedUnavailableBlockError{Block: int64(block)}
	}
	return RecoveredDevice{device: device, layout: layout, ledger: ledger, profile: profile}, nil
}

// ObserveMedia returns an independently owned physical observation.
func (device RecoveredDevice) ObserveMedia() (ftlnandrelocation.MediaObservation, error) {
	return device.device.ObserveMedia()
}

// Read returns the current logical owner's detached bytes under the fixed
// profile already validated when the device was reopened.
func (device RecoveredDevice) Read(logical int64) ([]byte, bool, error) {
	return device.device.Read(logical)
}

// ResumeErase retries one currently incomplete data-block erase. A refused
// transition preserves the receiver and returns a zero receipt.
func (device RecoveredDevice) ResumeErase(
	block int64,
	cut ftlnandrelocation.EraseCut,
) (RecoveredDevice, ftlnandrelocation.EraseReceipt, error) {
	if err := qualifyDataErase(device.device, device.layout, device.ledger, block); err != nil {
		return device, ftlnandrelocation.EraseReceipt{}, err
	}
	progress := device.device.ReclamationSnapshot()
	if !progress.Blocks[int(block)].IncompleteErase {
		return device, ftlnandrelocation.EraseReceipt{}, ErrNoInterruptedErase
	}
	next, receipt, err := device.device.EraseBlock(block, cut)
	if err != nil {
		return device, ftlnandrelocation.EraseReceipt{}, err
	}
	device.device = next
	return device, receipt, nil
}
