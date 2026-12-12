// Package storagebplusrootwriteplan prepares detached data-page images for B+ root changes.
package storagebplusrootwriteplan

import (
	"errors"

	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusleafupsert "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-upsert"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
)

const maximumPageID uint64 = 9_007_199_254_740_990

var (
	ErrPageID       = errors.New("B+ root plan page ID is invalid")
	ErrPageAlias    = errors.New("B+ root plan page IDs alias")
	ErrRootMissing  = errors.New("B+ root catalog is vacant")
	ErrImageWidth   = errors.New("B+ root plan image widths differ")
	ErrRootIsLinked = errors.New("B+ root leaf has a successor")
)

// Destinations are caller-selected logical page IDs for pages created by a split.
type Destinations struct {
	Catalog   int64
	RightLeaf int64
	NewRoot   int64
}

// Plan is an ordered set of full data-page images and the resulting root identity.
type Plan struct {
	RootID int64
	Images []storagewalpreparecommit.PageImage
}

// Seed creates an empty terminal leaf and its catalog entry.
func Seed(width, catalogID, rootID int64) (Plan, error) {
	if !validPageID(catalogID) || !validPageID(rootID) {
		return Plan{}, ErrPageID
	}
	if catalogID == rootID {
		return Plan{}, ErrPageAlias
	}
	leaf, err := storagebplusleafpage.Encode(width, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		return Plan{}, err
	}
	catalog, err := storagebplusrootpage.Encode(width, rootID)
	if err != nil {
		return Plan{}, err
	}
	return Plan{RootID: rootID, Images: []storagewalpreparecommit.PageImage{
		{PageID: rootID, Image: leaf},
		{PageID: catalogID, Image: catalog},
	}}, nil
}

// Upsert plans either a replacement leaf image or the complete four-page root split.
func Upsert(catalogPage, rootPage, key, value []byte, destinations Destinations) (Plan, error) {
	catalog, err := storagebplusrootpage.Decode(catalogPage)
	if err != nil {
		return Plan{}, err
	}
	if !catalog.Present {
		return Plan{}, ErrRootMissing
	}
	if !validPageID(destinations.Catalog) {
		return Plan{}, ErrPageID
	}
	if destinations.Catalog == catalog.PageID {
		return Plan{}, ErrPageAlias
	}
	if len(catalogPage) != len(rootPage) {
		return Plan{}, ErrImageWidth
	}
	root, err := storagebplusleafpage.Decode(rootPage)
	if err != nil {
		return Plan{}, err
	}
	if root.NextPage != storagebplusleafpage.NoNextPage {
		return Plan{}, ErrRootIsLinked
	}
	plan, err := storagebplusleafupsert.PlanUpsert(rootPage, key, value, destinations.RightLeaf)
	if err != nil {
		return Plan{}, err
	}
	if len(plan.Right) == 0 {
		return Plan{RootID: catalog.PageID, Images: []storagewalpreparecommit.PageImage{{PageID: catalog.PageID, Image: plan.Left}}}, nil
	}
	if !validPageID(destinations.NewRoot) {
		return Plan{}, ErrPageID
	}
	pageIDs := [4]int64{catalog.PageID, destinations.Catalog, destinations.RightLeaf, destinations.NewRoot}
	if hasAlias(pageIDs) {
		return Plan{}, ErrPageAlias
	}
	newRoot, err := storagebplusinternalpage.Encode(int64(len(rootPage)), storagebplusinternalpage.Internal{
		LeftPage:   catalog.PageID,
		Separators: []storagebplusinternalpage.Separator{{Key: plan.Separator, RightPage: destinations.RightLeaf}},
	})
	if err != nil {
		return Plan{}, err
	}
	newCatalog, err := storagebplusrootpage.Encode(int64(len(catalogPage)), destinations.NewRoot)
	if err != nil {
		return Plan{}, err
	}
	return Plan{RootID: destinations.NewRoot, Images: []storagewalpreparecommit.PageImage{
		{PageID: catalog.PageID, Image: plan.Left},
		{PageID: destinations.RightLeaf, Image: plan.Right},
		{PageID: destinations.NewRoot, Image: newRoot},
		{PageID: destinations.Catalog, Image: newCatalog},
	}}, nil
}

func validPageID(pageID int64) bool {
	return pageID >= 0 && uint64(pageID) <= maximumPageID
}

func hasAlias(pageIDs [4]int64) bool {
	for i := 0; i < len(pageIDs); i++ {
		for j := i + 1; j < len(pageIDs); j++ {
			if pageIDs[i] == pageIDs[j] {
				return true
			}
		}
	}
	return false
}
