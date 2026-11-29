// Package storagepageownershipcapture reads one persisted ownership cell for a managed page.
package storagepageownershipcapture

import (
	"errors"
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagepageownershipcell "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-cell"
	storagepageownershipplacement "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-placement"
)

// ErrCellReader identifies a nil ownership-cell page reader.
var ErrCellReader = errors.New("ownership-cell page reader is nil")

// Snapshot is the ownership cell mapped to the requested managed page.
type Snapshot struct {
	CellID int64
	State  storagepagelifecycle.State
}

// Capture resolves the relative cell, reads exactly that page from data, and
// validates its stored identity and lifecycle state. It performs no writes.
func Capture(device blockdevicecontract.Device, data storagepagelayout.Layout, managed, cells storagepageownershipplacement.PageRange, pageID int64) (Snapshot, error) {
	cellID, err := storagepageownershipplacement.CellID(data, managed, cells, pageID)
	if err != nil {
		return Snapshot{}, err
	}
	pager, err := storagepageio.Open(device, data)
	if err != nil {
		return Snapshot{}, err
	}
	return captureResolved(pager.ReadPage, cellID, pageID, data.BlocksPerPage*data.Geometry.BytesPerBlock)
}

// CaptureFrom resolves the ownership cell, then reads and decodes precisely
// that cell through one caller-supplied stable page view.
func CaptureFrom(read func(int64) ([]byte, error), data storagepagelayout.Layout, managed, cells storagepageownershipplacement.PageRange, pageID int64) (Snapshot, error) {
	cellID, err := storagepageownershipplacement.CellID(data, managed, cells, pageID)
	if err != nil {
		return Snapshot{}, err
	}
	if read == nil {
		return Snapshot{}, ErrCellReader
	}
	return captureResolved(read, cellID, pageID, data.BlocksPerPage*data.Geometry.BytesPerBlock)
}

func captureResolved(read func(int64) ([]byte, error), cellID, pageID, pageWidth int64) (Snapshot, error) {
	page, err := read(cellID)
	if err != nil {
		return Snapshot{}, err
	}
	if int64(len(page)) != pageWidth {
		return Snapshot{}, storagepageownershipcell.ErrWidth
	}
	state, err := storagepageownershipcell.DecodePage(page, pageID)
	if err != nil {
		return Snapshot{}, err
	}
	return Snapshot{CellID: cellID, State: state}, nil
}
