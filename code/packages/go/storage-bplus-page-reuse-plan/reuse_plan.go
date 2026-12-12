// Package storagebpluspagereuseplan prepares an ownership-cell WAL record only
// after the target page and its cell are proven clear of live tree and WAL use.
package storagebpluspagereuseplan

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebpluspagereferences "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-references"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagepageownershipcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-capture"
	storagepageownershipcell "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-cell"
	storagepageownershipplacement "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-placement"
	storagepagereuseboundary "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-reuse-boundary"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalreadycapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-capture"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
)

var (
	ErrWALReference  = errors.New("current WAL image references reusable page or ownership cell")
	ErrProtectedPage = errors.New("reusable page is protected by the catalog or live tree")
	ErrProtectedCell = errors.New("ownership cell is protected by the catalog or live tree")
)

// Request identifies a retired page and the Ready epoch used to prove that it
// may advance to reusable ownership.
type Request struct {
	Epoch              uint64
	TxID               uint64
	CatalogID          int64
	PageID             int64
	Managed            storagepageownershipplacement.PageRange
	Cells              storagepageownershipplacement.PageRange
	ExpectedGeneration uint64
}

// Plan is a detached one-cell WAL transaction prepared against one captured
// Ready checkpoint and the complete admitted WAL prefix.
type Plan struct {
	Checkpoint storagewalcheckpointrecord.Record
	PageID     int64
	CellID     int64
	Ownership  storagepagelifecycle.State
	Records    []storagewalrecord.Record
}

// Prepare proves that the requested retired page and its ownership cell are
// absent from both the captured WAL image set and the complete live B+ tree,
// then constructs the exact next ownership-cell transaction. It performs no
// writes or flushes; the caller supplies a stable serialized device view.
func Prepare(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, request Request) (Plan, error) {
	ready, err := storagewalreadycapture.Capture(device, log, data, checkpoint, request.Epoch)
	if err != nil {
		return Plan{}, err
	}
	if log.PageCount-int64(len(ready.Scan.Records)) < 3 {
		return Plan{}, storagewalpreparecommit.ErrInsufficientSlots
	}

	cellID, err := storagepageownershipplacement.CellID(data, request.Managed, request.Cells, request.PageID)
	if err != nil {
		return Plan{}, err
	}
	if walReferencesPage(ready.Scan.Records, request.PageID, cellID) {
		return Plan{}, ErrWALReference
	}

	pageReport, err := storagebpluspagereferences.Inspect(device, data, request.CatalogID, request.PageID)
	if err != nil {
		return Plan{}, err
	}
	if pageReport.Protected {
		return Plan{}, ErrProtectedPage
	}
	cellReport, err := storagebpluspagereferences.Inspect(device, data, request.CatalogID, cellID)
	if err != nil {
		return Plan{}, err
	}
	if cellReport.Protected {
		return Plan{}, ErrProtectedCell
	}

	ownership, err := storagepageownershipcapture.Capture(device, data, request.Managed, request.Cells, request.PageID)
	if err != nil {
		return Plan{}, err
	}
	reusable, err := storagepagereuseboundary.Prepare(ownership.State, request.ExpectedGeneration, ready.Checkpoint)
	if err != nil {
		return Plan{}, err
	}
	pageWidth := data.BlocksPerPage * data.Geometry.BytesPerBlock
	image, err := storagepageownershipcell.EncodePage(pageWidth, request.PageID, reusable)
	if err != nil {
		return Plan{}, err
	}
	records, err := storagewalpreparecommit.Prepare(log, data, ready.Scan.Records, request.TxID, []storagewalpreparecommit.PageImage{{PageID: cellID, Image: image}})
	if err != nil {
		return Plan{}, err
	}
	return Plan{Checkpoint: ready.Checkpoint, PageID: request.PageID, CellID: cellID, Ownership: reusable, Records: records}, nil
}

// walReferencesPage includes committed and unfinished redo images: either may
// still name bytes that the caller is considering for physical reuse.
func walReferencesPage(records []storagewalrecord.Record, pageID, cellID int64) bool {
	for _, record := range records {
		if record.Kind == storagewalrecord.WritePageImage && (record.PageID == pageID || record.PageID == cellID) {
			return true
		}
	}
	return false
}
