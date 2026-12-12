package ftlmetadatadevice

import (
	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
)

// BeginDataEvacuation starts a data-block evacuation under the current
// metadata reservation and retirement policy. The caller supplies the current
// layout and ledger on every later copy and finish command.
func BeginDataEvacuation(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	block int64,
) (ftlnandrelocation.Device, error) {
	fences, err := observeDeviceFences(device, layout, ledger)
	if err != nil {
		return device, err
	}
	if err := validateDataEvacuationTarget(fences.DataExcluded, block); err != nil {
		return device, err
	}
	return device.BeginEvacuationExcluding(block, fences.DataExcluded)
}

// CopyNextDataEvacuationPage replans one active source against the current
// metadata and retirement destination fences before applying the first move.
// The caller supplies current policy for each command.
func CopyNextDataEvacuationPage(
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
	if err := validateDataEvacuationTarget(fences.DataExcluded, progress.Block); err != nil {
		return device, ftlnandrelocation.EvacuationCopyReceipt{}, err
	}
	return device.CopyNextEvacuationPageExcluding(cut, fences.DataExcluded)
}

// FinishDataEvacuation applies the current target policy before checking live
// owners or interpreting the physical erase cut.
func FinishDataEvacuation(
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
	if err := validateDataEvacuationTarget(fences.DataExcluded, progress.Block); err != nil {
		return device, ftlnandrelocation.EraseReceipt{}, err
	}
	return device.FinishEvacuation(cut)
}

func validateDataEvacuationTarget(dataExcluded []bool, block int64) error {
	if block < 0 || block >= int64(len(dataExcluded)) {
		return ftlnandrelocation.ErrInvalidBlockIndex
	}
	if dataExcluded[int(block)] {
		return ErrDataReclamationBlockExcluded
	}
	return nil
}
