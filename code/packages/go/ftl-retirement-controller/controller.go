// Package ftlretirementcontroller coordinates NAND relocation with immutable
// allocation-retirement ledger transitions.
package ftlretirementcontroller

import (
	"errors"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlevacuationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-evacuation-plan"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
)

var (
	// ErrGeometryMismatch means the device has no block profile or does not
	// match the ledger's block width and count.
	ErrGeometryMismatch      = errors.New("device and retirement ledger geometry differ")
	ErrInvalidBlockMask      = ftlevacuationplan.ErrInvalidBlockMask
	ErrFactoryBad            = ftlallocationretirement.ErrFactoryBad
	ErrNotDraining           = ftlallocationretirement.ErrNotDraining
	ErrEvacuationNoLivePages = ftlnandrelocation.ErrEvacuationNoLivePages
)

// CopyNext plans from the supplied current device and ledger, then executes
// their first readable move. Every refusal returns the original device and a
// zero receipt; an admitted media cut returns the successor and exact move.
func CopyNext(
	device ftlnandrelocation.Device,
	ledger ftlallocationretirement.Ledger,
	block int64,
	cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, ftlnandrelocation.EvacuationCopyReceipt, error) {
	return CopyNextExcluding(device, ledger, block, cut, nil)
}

// CopyNextExcluding adds a caller-owned destination block fence to the ledger
// and device fences. The source block may itself be fenced because it remains
// readable while its contents are copied elsewhere.
func CopyNextExcluding(
	device ftlnandrelocation.Device,
	ledger ftlallocationretirement.Ledger,
	block int64,
	cut ftlnandrelocation.Cut,
	excludedBlocks []bool,
) (ftlnandrelocation.Device, ftlnandrelocation.EvacuationCopyReceipt, error) {
	blockFence, err := matchedBlockFence(device, ledger)
	if err != nil {
		return copyRefusal(device, err)
	}

	status, err := ledger.Status(block)
	if err != nil {
		return device, ftlnandrelocation.EvacuationCopyReceipt{}, err
	}
	if status == ftlallocationretirement.FactoryBad {
		return device, ftlnandrelocation.EvacuationCopyReceipt{}, ErrFactoryBad
	}
	if status != ftlallocationretirement.Draining {
		return device, ftlnandrelocation.EvacuationCopyReceipt{}, ErrNotDraining
	}
	if len(excludedBlocks) != 0 && len(excludedBlocks) != len(blockFence) {
		return device, ftlnandrelocation.EvacuationCopyReceipt{}, ErrInvalidBlockMask
	}
	for index, excluded := range excludedBlocks {
		if excluded {
			blockFence[index] = true
		}
	}

	plan, err := device.PlanRetirementDrain(block, blockFence)
	if err != nil {
		return device, ftlnandrelocation.EvacuationCopyReceipt{}, err
	}
	if len(plan.Copies) == 0 {
		return device, ftlnandrelocation.EvacuationCopyReceipt{}, ErrEvacuationNoLivePages
	}

	move := plan.Copies[0]
	next, receipt, err := device.CopyLivePage(block, move, cut)
	if err != nil {
		return device, ftlnandrelocation.EvacuationCopyReceipt{}, err
	}
	return next, ftlnandrelocation.EvacuationCopyReceipt{Move: move, Receipt: receipt}, nil
}

func copyRefusal(device ftlnandrelocation.Device, err error) (ftlnandrelocation.Device, ftlnandrelocation.EvacuationCopyReceipt, error) {
	return device, ftlnandrelocation.EvacuationCopyReceipt{}, err
}
