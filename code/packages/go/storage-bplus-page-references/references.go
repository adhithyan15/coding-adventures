// Package storagebpluspagereferences classifies one reserved page by a complete
// read-only walk of the persisted B+ tree.
package storagebpluspagereferences

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebplusimagevalidation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-image-validation"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
)

// ErrCatalogWidth identifies a callback catalog image that differs from the admitted page width.
var ErrCatalogWidth = errors.New("B+ reference catalog page has the wrong width")

// Report states whether a candidate page is named by the catalog or reachable
// from the catalog's root. A refusal always returns the zero Report.
type Report struct {
	CatalogPresent bool
	Protected      bool
}

// Inspect validates the candidate reservation before reading the catalog, then
// validates the complete catalog-rooted tree while recording the validator's
// actual page reads. A matching candidate never short-circuits validation.
func Inspect(device blockdevicecontract.Device, data storagepagelayout.Layout, catalogID, candidateID int64) (Report, error) {
	pager, err := storagepageio.Open(device, data)
	if err != nil {
		return Report{}, err
	}
	return InspectFrom(pager.ReadPage, data, catalogID, candidateID)
}

// InspectFrom checks a candidate and validates the complete tree through one
// caller-supplied stable page view. The reader is not called after a refusal.
func InspectFrom(read func(int64) ([]byte, error), data storagepagelayout.Layout, catalogID, candidateID int64) (Report, error) {
	if _, err := data.Span(candidateID); err != nil {
		return Report{}, err
	}
	if read == nil {
		return Report{}, storagebplusimagevalidation.ErrTreeReader
	}
	catalogSpan, err := data.Span(catalogID)
	if err != nil {
		return Report{}, err
	}
	catalog, err := read(catalogID)
	if err != nil {
		return Report{}, err
	}
	if int64(len(catalog)) != catalogSpan.BytesPerPage {
		return Report{}, ErrCatalogWidth
	}
	candidateReached := false
	imageReport, err := storagebplusimagevalidation.ValidateReachable(catalogID, catalog, func(pageID int64) ([]byte, error) {
		if _, spanErr := data.Span(pageID); spanErr != nil {
			return nil, spanErr
		}
		image, readErr := read(pageID)
		if readErr == nil && pageID == candidateID {
			candidateReached = true
		}
		return image, readErr
	})
	if err != nil {
		return Report{}, err
	}
	return Report{
		CatalogPresent: imageReport.Pages != 0,
		Protected:      candidateID == catalogID || candidateReached,
	}, nil
}
