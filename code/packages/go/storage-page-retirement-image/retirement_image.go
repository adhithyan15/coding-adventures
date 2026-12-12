// Package storagepageretirementimage prepares one mapped ownership-cell retirement image.
package storagepageretirementimage

import (
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagepageownershipcell "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-cell"
	storagepageownershipplacement "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-placement"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
)

// Plan holds the admitted retired state and detached full-page image for its cell.
type Plan struct {
	State storagepagelifecycle.State
	Image storagewalpreparecommit.PageImage
}

// Prepare admits a Live generation's retirement and encodes it at the mapped
// cell ID while preserving the original managed page identity in the frame.
func Prepare(data storagepagelayout.Layout, managed, cells storagepageownershipplacement.PageRange, pageID int64, current storagepagelifecycle.State, expectedGeneration, epoch, commitLSN uint64) (Plan, error) {
	cellID, err := storagepageownershipplacement.CellID(data, managed, cells, pageID)
	if err != nil {
		return Plan{}, err
	}
	state, err := storagepagelifecycle.Apply(current, storagepagelifecycle.Command{
		Action:             storagepagelifecycle.Retire,
		ExpectedGeneration: expectedGeneration,
		Epoch:              epoch,
		CommitLSN:          commitLSN,
	})
	if err != nil {
		return Plan{}, err
	}
	image, err := storagepageownershipcell.EncodePage(data.BlocksPerPage*data.Geometry.BytesPerBlock, pageID, state)
	if err != nil {
		return Plan{}, err
	}
	return Plan{
		State: state,
		Image: storagewalpreparecommit.PageImage{PageID: cellID, Image: image},
	}, nil
}
