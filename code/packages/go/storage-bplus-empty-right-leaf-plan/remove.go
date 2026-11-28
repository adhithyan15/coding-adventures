// Package storagebplusemptyrightleafplan plans removal of an empty right leaf and its parent edge.
package storagebplusemptyrightleafplan

import (
	"bytes"
	"errors"

	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
)

const maximumPortablePageID int64 = 9_007_199_254_740_990

var (
	ErrPageID        = errors.New("B+ sibling page ID is not portable")
	ErrPageAlias     = errors.New("B+ sibling page IDs are not distinct")
	ErrPageWidth     = errors.New("B+ sibling images have different widths")
	ErrRightOrdinal  = errors.New("B+ right sibling ordinal is invalid")
	ErrSiblingRoute  = errors.New("B+ sibling IDs do not match the parent route")
	ErrRightNotEmpty = errors.New("B+ right sibling leaf is not empty")
	ErrSiblingLink   = errors.New("B+ sibling leaf links do not match")
	ErrSiblingRange  = errors.New("B+ left sibling key is outside its local parent interval")
)

// Result contains the two replacement images and the page ID retired by this plan.
type Result struct {
	RetiredPage int64
	Images      []storagewalpreparecommit.PageImage
}

// Remove plans an adjacent empty-right-leaf removal without editing the inputs.
// The caller must first capture the supplied pages from a fully admitted tree.
func Remove(parentID, leftID, rightID int64, rightOrdinal int, parentImage, leftImage, rightImage []byte) (Result, error) {
	for _, id := range []int64{parentID, leftID, rightID} {
		if id < 0 || id > maximumPortablePageID {
			return Result{}, ErrPageID
		}
	}
	if parentID == leftID || parentID == rightID || leftID == rightID {
		return Result{}, ErrPageAlias
	}
	width := len(parentImage)
	if len(leftImage) != width || len(rightImage) != width {
		return Result{}, ErrPageWidth
	}
	parent, err := storagebplusinternalpage.Decode(parentImage)
	if err != nil {
		return Result{}, err
	}
	if rightOrdinal < 1 || rightOrdinal > len(parent.Separators) {
		return Result{}, ErrRightOrdinal
	}
	separatorIndex := rightOrdinal - 1
	wantLeft := parent.LeftPage
	if rightOrdinal > 1 {
		wantLeft = parent.Separators[rightOrdinal-2].RightPage
	}
	if wantLeft != leftID || parent.Separators[separatorIndex].RightPage != rightID {
		return Result{}, ErrSiblingRoute
	}
	left, err := storagebplusleafpage.Decode(leftImage)
	if err != nil {
		return Result{}, err
	}
	right, err := storagebplusleafpage.Decode(rightImage)
	if err != nil {
		return Result{}, err
	}
	if len(right.Entries) != 0 {
		return Result{}, ErrRightNotEmpty
	}
	if left.NextPage != rightID || (right.NextPage != storagebplusleafpage.NoNextPage && (right.NextPage == parentID || right.NextPage == leftID || right.NextPage == rightID)) {
		return Result{}, ErrSiblingLink
	}
	upper := parent.Separators[separatorIndex].Key
	if rightOrdinal > 1 {
		lower := parent.Separators[rightOrdinal-2].Key
		for _, entry := range left.Entries {
			if bytes.Compare(entry.Key, lower) < 0 || bytes.Compare(entry.Key, upper) >= 0 {
				return Result{}, ErrSiblingRange
			}
		}
	} else {
		for _, entry := range left.Entries {
			if bytes.Compare(entry.Key, upper) >= 0 {
				return Result{}, ErrSiblingRange
			}
		}
	}

	newLeft, err := storagebplusleafpage.Encode(int64(width), storagebplusleafpage.Leaf{NextPage: right.NextPage, Entries: left.Entries})
	if err != nil {
		return Result{}, err
	}
	remaining := make([]storagebplusinternalpage.Separator, 0, len(parent.Separators)-1)
	for index, separator := range parent.Separators {
		if index != separatorIndex {
			remaining = append(remaining, separator)
		}
	}
	newParent, err := storagebplusinternalpage.Encode(int64(width), storagebplusinternalpage.Internal{LeftPage: parent.LeftPage, Separators: remaining})
	if err != nil {
		return Result{}, err
	}
	return Result{
		RetiredPage: rightID,
		Images: []storagewalpreparecommit.PageImage{
			{PageID: leftID, Image: newLeft},
			{PageID: parentID, Image: newParent},
		},
	}, nil
}
