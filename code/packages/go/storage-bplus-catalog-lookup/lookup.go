// Package storagebpluscataloglookup follows the persisted B+ root catalog for each lookup.
package storagebpluscataloglookup

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebpluspointtraversal "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-point-traversal"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
)

var (
	ErrCatalogLink   = errors.New("B+ root catalog points to itself")
	ErrVacantCatalog = errors.New("B+ root catalog is vacant")
)

// Snapshot owns the catalog page and the selected root-to-leaf path.
type Snapshot struct {
	CatalogID    int64
	CatalogImage []byte
	Path         storagebpluspointtraversal.Path
}

// Lookup reads the root catalog and delegates only the selected root traversal.
func Lookup(device blockdevicecontract.Device, data storagepagelayout.Layout, catalogID int64, key []byte) ([]byte, bool, error) {
	_, rootID, present, err := readCatalog(device, data, catalogID)
	if err != nil {
		return nil, false, err
	}
	if !present {
		return nil, false, nil
	}
	return storagebpluspointtraversal.Lookup(device, data, rootID, key)
}

// CapturePath reads one catalog and captures its selected root-to-leaf path.
func CapturePath(device blockdevicecontract.Device, data storagepagelayout.Layout, catalogID int64, key []byte) (Snapshot, error) {
	catalogImage, rootID, present, err := readCatalog(device, data, catalogID)
	if err != nil {
		return Snapshot{}, err
	}
	if !present {
		return Snapshot{}, ErrVacantCatalog
	}
	path, err := storagebpluspointtraversal.CapturePath(device, data, rootID, key)
	if err != nil {
		return Snapshot{}, err
	}
	return Snapshot{
		CatalogID:    catalogID,
		CatalogImage: catalogImage,
		Path:         path,
	}, nil
}

func readCatalog(device blockdevicecontract.Device, data storagepagelayout.Layout, catalogID int64) ([]byte, int64, bool, error) {
	pager, err := storagepageio.Open(device, data)
	if err != nil {
		return nil, 0, false, err
	}
	catalogImage, err := pager.ReadPage(catalogID)
	if err != nil {
		return nil, 0, false, err
	}
	root, err := storagebplusrootpage.Decode(catalogImage)
	if err != nil {
		return nil, 0, false, err
	}
	if !root.Present {
		return catalogImage, 0, false, nil
	}
	if root.PageID == catalogID {
		return nil, 0, false, ErrCatalogLink
	}
	return catalogImage, root.PageID, true, nil
}
