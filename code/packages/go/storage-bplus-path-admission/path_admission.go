// Package storagebpluspathadmission validates a captured catalog-to-leaf path for planning.
package storagebpluspathadmission

import (
	"bytes"
	"errors"

	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebpluspointtraversal "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-point-traversal"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
)

const portablePageIDLimit uint64 = 9_007_199_254_740_991

var (
	ErrVacantCatalog = errors.New("B+ path catalog is vacant")
	ErrPathDepth     = errors.New("B+ captured path exceeds traversal depth")
	ErrPathPageID    = errors.New("B+ captured path page ID is not portable")
	ErrPathAlias     = errors.New("B+ captured path page IDs are not distinct")
	ErrPathRoot      = errors.New("B+ captured path does not begin at catalog root")
	ErrPathWidth     = errors.New("B+ captured path page width differs from catalog")
	ErrPathOrdinal   = errors.New("B+ captured child ordinal is invalid")
	ErrPathLink      = errors.New("B+ captured child pointer differs from next page")
	ErrPathRange     = errors.New("B+ update key or leaf entry is outside captured path range")
)

// Validate checks that the captured images describe one valid root-to-leaf search route.
func Validate(snapshot storagebpluscataloglookup.Snapshot, key []byte) error {
	root, err := storagebplusrootpage.Decode(snapshot.CatalogImage)
	if err != nil {
		return err
	}
	if !root.Present {
		return ErrVacantCatalog
	}
	ancestors := snapshot.Path.Ancestors
	if len(ancestors) >= storagebpluspointtraversal.MaxTraversalPages {
		return ErrPathDepth
	}

	seen := make(map[int64]struct{}, len(ancestors)+2)
	ids := make([]int64, 0, len(ancestors)+2)
	ids = append(ids, snapshot.CatalogID)
	for _, ancestor := range ancestors {
		ids = append(ids, ancestor.PageID)
	}
	ids = append(ids, snapshot.Path.LeafID)
	for _, pageID := range ids {
		if pageID < 0 || uint64(pageID) >= portablePageIDLimit {
			return ErrPathPageID
		}
		if _, exists := seen[pageID]; exists {
			return ErrPathAlias
		}
		seen[pageID] = struct{}{}
	}

	firstPageID := snapshot.Path.LeafID
	if len(ancestors) != 0 {
		firstPageID = ancestors[0].PageID
	}
	if root.PageID != firstPageID {
		return ErrPathRoot
	}

	width := len(snapshot.CatalogImage)
	var lower, upper []byte
	hasLower, hasUpper := false, false
	for i, ancestor := range ancestors {
		if len(ancestor.Image) != width {
			return ErrPathWidth
		}
		node, err := storagebplusinternalpage.Decode(ancestor.Image)
		if err != nil {
			return err
		}
		ordinal := ancestor.ChildOrdinal
		if ordinal < 0 || ordinal > len(node.Separators) {
			return ErrPathOrdinal
		}
		nextPageID := snapshot.Path.LeafID
		if i+1 < len(ancestors) {
			nextPageID = ancestors[i+1].PageID
		}
		selectedPageID := node.LeftPage
		if ordinal > 0 {
			selectedPageID = node.Separators[ordinal-1].RightPage
		}
		if selectedPageID != nextPageID {
			return ErrPathLink
		}

		if ordinal > 0 {
			bound := node.Separators[ordinal-1].Key
			if !hasLower || bytes.Compare(bound, lower) > 0 {
				lower = bound
				hasLower = true
			}
		}
		if ordinal < len(node.Separators) {
			bound := node.Separators[ordinal].Key
			if !hasUpper || bytes.Compare(bound, upper) < 0 {
				upper = bound
				hasUpper = true
			}
		}
		if !insideRange(key, lower, hasLower, upper, hasUpper) {
			return ErrPathRange
		}
	}

	if len(snapshot.Path.Leaf) != width {
		return ErrPathWidth
	}
	leaf, err := storagebplusleafpage.Decode(snapshot.Path.Leaf)
	if err != nil {
		return err
	}
	for _, entry := range leaf.Entries {
		if !insideRange(entry.Key, lower, hasLower, upper, hasUpper) {
			return ErrPathRange
		}
	}
	return nil
}

func insideRange(key, lower []byte, hasLower bool, upper []byte, hasUpper bool) bool {
	if hasLower && bytes.Compare(key, lower) < 0 {
		return false
	}
	return !hasUpper || bytes.Compare(key, upper) < 0
}
