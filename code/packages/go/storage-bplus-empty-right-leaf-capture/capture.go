// Package storagebplusemptyrightleafcapture captures a reachable empty-right-leaf retirement plan.
package storagebplusemptyrightleafcapture

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusdevicevalidation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-device-validation"
	storagebplusemptyrightleafplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-empty-right-leaf-plan"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
)

var ErrRootLeaf = errors.New("B+ selected root leaf has no preceding sibling")

// Plan validates the complete reachable image, captures the selected path,
// reads its immediately preceding same-parent leaf, and delegates the pure plan.
func Plan(
	device blockdevicecontract.Device,
	data storagepagelayout.Layout,
	catalogID int64,
	key []byte,
) (storagebplusemptyrightleafplan.Result, error) {
	if _, err := storagebplusdevicevalidation.Validate(device, data, catalogID); err != nil {
		return storagebplusemptyrightleafplan.Result{}, err
	}

	captured, err := storagebpluscataloglookup.CapturePath(device, data, catalogID, key)
	if err != nil {
		return storagebplusemptyrightleafplan.Result{}, err
	}
	if len(captured.Path.Ancestors) == 0 {
		return storagebplusemptyrightleafplan.Result{}, ErrRootLeaf
	}

	parentPath := captured.Path.Ancestors[len(captured.Path.Ancestors)-1]
	ordinal := parentPath.ChildOrdinal
	if ordinal == 0 {
		return storagebplusemptyrightleafplan.Result{}, storagebplusemptyrightleafplan.ErrRightOrdinal
	}
	parent, err := storagebplusinternalpage.Decode(parentPath.Image)
	if err != nil {
		return storagebplusemptyrightleafplan.Result{}, err
	}
	leftID := parent.LeftPage
	if ordinal > 1 {
		leftID = parent.Separators[ordinal-2].RightPage
	}

	pager, err := storagepageio.Open(device, data)
	if err != nil {
		return storagebplusemptyrightleafplan.Result{}, err
	}
	leftImage, err := pager.ReadPage(leftID)
	if err != nil {
		return storagebplusemptyrightleafplan.Result{}, err
	}
	return storagebplusemptyrightleafplan.Remove(
		parentPath.PageID,
		leftID,
		captured.Path.LeafID,
		ordinal,
		parentPath.Image,
		leftImage,
		captured.Path.Leaf,
	)
}
