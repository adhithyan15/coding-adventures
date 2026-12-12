// Package storagebplusdevicevalidation validates a captured B+ tree through block-backed pages.
package storagebplusdevicevalidation

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebplusimagevalidation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-image-validation"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
)

// Validate reads the catalog and every reachable tree page from one stable block-device view.
// Pager and image-validator errors keep their original identity and traversal order.
func Validate(device blockdevicecontract.Device, data storagepagelayout.Layout, catalogID int64) (storagebplusimagevalidation.Report, error) {
	pager, err := storagepageio.Open(device, data)
	if err != nil {
		return storagebplusimagevalidation.Report{}, err
	}
	catalog, err := pager.ReadPage(catalogID)
	if err != nil {
		return storagebplusimagevalidation.Report{}, err
	}
	return storagebplusimagevalidation.ValidateReachable(catalogID, catalog, pager.ReadPage)
}
