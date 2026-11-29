package ftlretirementcontroller

import (
	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlreadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-read-faults"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

// LossRecord records one applied owner loss and the block's physical erase
// progress before this metadata-only transition.
type LossRecord struct {
	Block           int64
	Logical         int64
	Physical        int64
	CompletedErases uint64
}

// ApplyFencedLoss validates a sealed owner claim, requires its block to be
// draining in the supplied ledger, and applies the mapping loss immutably.
func ApplyFencedLoss(
	device ftlnandrelocation.Device,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	claim ftlreadfaults.LossClaim,
) (ftlnandrelocation.Device, LossRecord, error) {
	_, err := matchedBlockFence(device, ledger)
	if err != nil {
		return device, LossRecord{}, err
	}
	if err := ftlreadfaults.ValidateLoss(device, profile, claim); err != nil {
		return device, LossRecord{}, err
	}

	geometry := device.ReclamationSnapshot()
	owner := claim.Owner()
	block := owner.Physical / geometry.PagesPerBlock
	status, err := ledger.Status(block)
	if err != nil {
		return device, LossRecord{}, err
	}
	if status == ftlallocationretirement.FactoryBad {
		return device, LossRecord{}, ErrFactoryBad
	}
	if status != ftlallocationretirement.Draining {
		return device, LossRecord{}, ErrNotDraining
	}

	next, err := ftlreadfaults.ApplyLoss(device, profile, claim)
	if err != nil {
		return device, LossRecord{}, err
	}
	return next, LossRecord{
		Block:           block,
		Logical:         owner.Logical,
		Physical:        owner.Physical,
		CompletedErases: geometry.Blocks[int(block)].CompletedErases,
	}, nil
}
