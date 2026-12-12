package ftlretirementcontroller

import (
	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
)

// matchedBlockFence validates the ledger first, then checks the device's
// configured block width and count against its detached allocation fence.
func matchedBlockFence(device ftlnandrelocation.Device, ledger ftlallocationretirement.Ledger) ([]bool, error) {
	width, blockFence, err := ledger.BlockFence()
	if err != nil {
		return nil, err
	}
	geometry := device.ReclamationSnapshot()
	if geometry.PagesPerBlock == 0 || len(geometry.Blocks) == 0 ||
		geometry.PagesPerBlock != width || len(geometry.Blocks) != len(blockFence) {
		return nil, ErrGeometryMismatch
	}
	return blockFence, nil
}
