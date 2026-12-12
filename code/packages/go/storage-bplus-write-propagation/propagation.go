// Package storagebpluswritepropagation plans ordered bottom-up B+ tree edits.
package storagebpluswritepropagation

import (
	"errors"

	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusinternalinsert "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-insert"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusleafupsert "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-upsert"
	storagebpluspathadmission "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-path-admission"
	storagebpluspointtraversal "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-point-traversal"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
)

const maxPortablePageID uint64 = 9_007_199_254_740_991

var (
	ErrAllocationNeeded = errors.New("B+ write plan needs another page allocation")
	ErrAllocationID     = errors.New("B+ write plan allocation ID is invalid")
	ErrAllocationAlias  = errors.New("B+ write plan allocation aliases an existing page")
	ErrTreeDepth        = errors.New("B+ write plan exceeds traversal depth")
)

// Plan is an ordered set of detached page images and the resulting root identity.
type Plan struct {
	RootID      int64
	Allocations int
	Images      []storagewalpreparecommit.PageImage
}

// Upsert validates a captured path and plans an edit from its leaf toward the root.
func Upsert(snapshot storagebpluscataloglookup.Snapshot, key, value []byte, available []int64) (Plan, error) {
	if err := storagebpluspathadmission.Validate(snapshot, key); err != nil {
		return Plan{}, err
	}
	rootID := snapshot.Path.LeafID
	if len(snapshot.Path.Ancestors) > 0 {
		rootID = snapshot.Path.Ancestors[0].PageID
	}
	used := make(map[int64]struct{}, 2*len(snapshot.Path.Ancestors)+4)
	used[snapshot.CatalogID] = struct{}{}
	for _, ancestor := range snapshot.Path.Ancestors {
		used[ancestor.PageID] = struct{}{}
	}
	used[snapshot.Path.LeafID] = struct{}{}

	plan := Plan{RootID: rootID}
	nextAllocation := 0
	allocate := func() (int64, error) {
		if nextAllocation == len(available) {
			return 0, ErrAllocationNeeded
		}
		id := available[nextAllocation]
		if id < 0 || uint64(id) >= maxPortablePageID {
			return 0, ErrAllocationID
		}
		if _, exists := used[id]; exists {
			return 0, ErrAllocationAlias
		}
		used[id] = struct{}{}
		nextAllocation++
		plan.Allocations++
		return id, nil
	}

	updated, editErr := storagebplusleafupsert.Upsert(snapshot.Path.Leaf, key, value)
	if editErr == nil {
		plan.Images = []storagewalpreparecommit.PageImage{{PageID: snapshot.Path.LeafID, Image: updated}}
		return plan, nil
	}
	if !errors.Is(editErr, storageslottedpage.ErrPageFull) {
		return Plan{}, editErr
	}

	// Probe feasibility with a deterministic portable ID not on the captured path.
	// Allocation availability is checked only after the split layer confirms need.
	decodedLeaf, err := storagebplusleafpage.Decode(snapshot.Path.Leaf)
	if err != nil {
		return Plan{}, err
	}
	probe := probeID(used, decodedLeaf.NextPage)
	leafSplit, err := storagebplusleafupsert.PlanUpsert(snapshot.Path.Leaf, key, value, probe)
	if err != nil {
		return Plan{}, err
	}
	if len(leafSplit.Right) == 0 {
		return Plan{}, storageslottedpage.ErrPageFull
	}
	rightID, err := allocate()
	if err != nil {
		return Plan{}, err
	}
	leafSplit, err = storagebplusleafupsert.PlanUpsert(snapshot.Path.Leaf, key, value, rightID)
	if err != nil {
		return Plan{}, err
	}
	plan.Images = append(plan.Images,
		storagewalpreparecommit.PageImage{PageID: snapshot.Path.LeafID, Image: leafSplit.Left},
		storagewalpreparecommit.PageImage{PageID: rightID, Image: leafSplit.Right},
	)
	promoted := leafSplit.Separator
	rightChild := rightID

	for i := len(snapshot.Path.Ancestors) - 1; i >= 0; i-- {
		ancestor := snapshot.Path.Ancestors[i]
		inserted, err := storagebplusinternalinsert.PlanInsert(ancestor.Image, promoted, rightChild)
		if err != nil {
			return Plan{}, err
		}
		if len(inserted.Right) == 0 {
			plan.Images = append(plan.Images, storagewalpreparecommit.PageImage{PageID: ancestor.PageID, Image: inserted.Left})
			return plan, nil
		}
		parentRightID, err := allocate()
		if err != nil {
			return Plan{}, err
		}
		plan.Images = append(plan.Images,
			storagewalpreparecommit.PageImage{PageID: ancestor.PageID, Image: inserted.Left},
			storagewalpreparecommit.PageImage{PageID: parentRightID, Image: inserted.Right},
		)
		promoted = inserted.Separator
		rightChild = parentRightID
	}

	if len(snapshot.Path.Ancestors)+1 >= storagebpluspointtraversal.MaxTraversalPages {
		return Plan{}, ErrTreeDepth
	}
	newRootID, err := allocate()
	if err != nil {
		return Plan{}, err
	}
	newRoot, err := storagebplusinternalpage.Encode(int64(len(snapshot.CatalogImage)), storagebplusinternalpage.Internal{
		LeftPage:   rootID,
		Separators: []storagebplusinternalpage.Separator{{Key: promoted, RightPage: rightChild}},
	})
	if err != nil {
		return Plan{}, err
	}
	newCatalog, err := storagebplusrootpage.Encode(int64(len(snapshot.CatalogImage)), newRootID)
	if err != nil {
		return Plan{}, err
	}
	plan.Images = append(plan.Images,
		storagewalpreparecommit.PageImage{PageID: newRootID, Image: newRoot},
		storagewalpreparecommit.PageImage{PageID: snapshot.CatalogID, Image: newCatalog},
	)
	plan.RootID = newRootID
	return plan, nil
}

func probeID(used map[int64]struct{}, avoid int64) int64 {
	for id := int64(0); ; id++ {
		if id != avoid {
			if _, exists := used[id]; !exists {
				return id
			}
		}
	}
}
