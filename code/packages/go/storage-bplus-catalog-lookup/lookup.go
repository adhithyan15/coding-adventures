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

var ErrCatalogLink = errors.New("B+ root catalog points to itself")

// Lookup reads the root catalog and delegates only the selected root traversal.
func Lookup(device blockdevicecontract.Device, data storagepagelayout.Layout, catalogID int64, key []byte) ([]byte, bool, error) {
	pager, err := storagepageio.Open(device, data)
	if err != nil {
		return nil, false, err
	}
	catalogPage, err := pager.ReadPage(catalogID)
	if err != nil {
		return nil, false, err
	}
	root, err := storagebplusrootpage.Decode(catalogPage)
	if err != nil {
		return nil, false, err
	}
	if !root.Present {
		return nil, false, nil
	}
	if root.PageID == catalogID {
		return nil, false, ErrCatalogLink
	}
	return storagebpluspointtraversal.Lookup(device, data, root.PageID, key)
}
