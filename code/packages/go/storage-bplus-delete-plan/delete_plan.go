// Package storagebplusdeleteplan plans one routed leaf deletion without editing its parent.
package storagebplusdeleteplan

import (
	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusleafdelete "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-delete"
	storagebpluspathadmission "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-path-admission"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
)

// Result is either the zero miss/refusal or one detached replacement page image.
type Result struct {
	Removed bool
	Images  []storagewalpreparecommit.PageImage
}

// Delete validates a captured route and plans an exact deletion in its selected leaf.
func Delete(snapshot storagebpluscataloglookup.Snapshot, key []byte) (Result, error) {
	if err := storagebpluspathadmission.Validate(snapshot, key); err != nil {
		return Result{}, err
	}
	deleted, err := storagebplusleafdelete.Delete(snapshot.Path.Leaf, key)
	if err != nil {
		return Result{}, err
	}
	if !deleted.Removed {
		return Result{}, nil
	}
	return Result{
		Removed: true,
		Images: []storagewalpreparecommit.PageImage{{
			PageID: snapshot.Path.LeafID,
			Image:  deleted.Image,
		}},
	}, nil
}
