// Package storagebplusownedretirementplan prepares one Ready-gated tree and ownership retirement transaction.
package storagebplusownedretirementplan

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebplusemptyrightleafcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-empty-right-leaf-capture"
	storagebpluspagereferences "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-references"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagepageownershipcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-capture"
	storagepageownershipplacement "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-placement"
	storagepageretirementimage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-retirement-image"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalreadycapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-capture"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
)

var ErrProtectedCell = errors.New("ownership cell is protected by the catalog or live tree")

// Request describes the caller's selected tree key and expected live ownership generation.
type Request struct {
	Epoch              uint64
	TxID               uint64
	CatalogID          int64
	Key                []byte
	Managed            storagepageownershipplacement.PageRange
	Cells              storagepageownershipplacement.PageRange
	ExpectedGeneration uint64
}

// Plan contains the checkpoint, retired page, new ownership state, and detached WAL records.
type Plan struct {
	Checkpoint  storagewalcheckpointrecord.Record
	RetiredPage int64
	Ownership   storagepagelifecycle.State
	Records     []storagewalrecord.Record
}

// Prepare captures a Ready WAL/tree/ownership view and constructs the exact five-record retirement.
// The caller holds one stable serialized device view through capture and later publication.
func Prepare(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, request Request) (Plan, error) {
	ready, err := storagewalreadycapture.Capture(device, log, data, checkpoint, request.Epoch)
	if err != nil {
		return Plan{}, err
	}
	if log.PageCount-int64(len(ready.Scan.Records)) < 5 {
		return Plan{}, storagewalpreparecommit.ErrInsufficientSlots
	}

	tree, err := storagebplusemptyrightleafcapture.Plan(device, data, request.CatalogID, request.Key)
	if err != nil {
		return Plan{}, err
	}
	cellID, err := storagepageownershipplacement.CellID(data, request.Managed, request.Cells, tree.RetiredPage)
	if err != nil {
		return Plan{}, err
	}
	references, err := storagebpluspagereferences.Inspect(device, data, request.CatalogID, cellID)
	if err != nil {
		return Plan{}, err
	}
	if references.Protected {
		return Plan{}, ErrProtectedCell
	}
	ownership, err := storagepageownershipcapture.Capture(device, data, request.Managed, request.Cells, tree.RetiredPage)
	if err != nil {
		return Plan{}, err
	}
	retirement, err := storagepageretirementimage.Prepare(
		data, request.Managed, request.Cells, tree.RetiredPage, ownership.State,
		request.ExpectedGeneration, ready.Checkpoint.Epoch, uint64(len(ready.Scan.Records)+5),
	)
	if err != nil {
		return Plan{}, err
	}
	images := []storagewalpreparecommit.PageImage{
		tree.Images[0],
		tree.Images[1],
		retirement.Image,
	}
	records, err := storagewalpreparecommit.Prepare(log, data, ready.Scan.Records, request.TxID, images)
	if err != nil {
		return Plan{}, err
	}
	return Plan{Checkpoint: ready.Checkpoint, RetiredPage: tree.RetiredPage, Ownership: retirement.State, Records: records}, nil
}
