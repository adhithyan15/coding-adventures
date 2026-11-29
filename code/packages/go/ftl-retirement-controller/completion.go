package ftlretirementcontroller

import (
	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
)

// ErrBlockOccupied means the current settled page map still assigns at least
// one logical page to the block being completed.
var ErrBlockOccupied = ftlallocationretirement.ErrBlockOccupied

// Complete retires an empty draining block using the device's current page
// map. It never changes the device. A refusal returns the original ledger.
func Complete(
	device ftlnandrelocation.Device,
	ledger ftlallocationretirement.Ledger,
	block int64,
) (ftlallocationretirement.Ledger, error) {
	_, err := matchedBlockFence(device, ledger)
	if err != nil {
		return ledger, err
	}

	status, err := ledger.Status(block)
	if err != nil {
		return ledger, err
	}
	switch status {
	case ftlallocationretirement.FactoryBad:
		return ledger, ErrFactoryBad
	case ftlallocationretirement.Available:
		return ledger, ErrNotDraining
	case ftlallocationretirement.Draining, ftlallocationretirement.Retired:
	default:
		return ledger, ErrNotDraining
	}

	live, err := device.LivePagesInBlock(block)
	if err != nil {
		return ledger, err
	}
	next, err := ledger.CompleteRetirement(block, ftlallocationretirement.Occupancy{
		LivePages: live,
	})
	if err != nil {
		return ledger, err
	}
	return next, nil
}
