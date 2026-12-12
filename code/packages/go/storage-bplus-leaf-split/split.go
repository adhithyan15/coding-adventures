// Package storagebplusleafsplit plans a deterministic byte-balanced leaf split.
package storagebplusleafsplit

import (
	"bytes"
	"errors"

	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
)

const maximumPortableLink uint64 = 9_007_199_254_740_991

var (
	ErrSplitLink     = errors.New("B+ leaf split right link is invalid")
	ErrSplitUnneeded = errors.New("B+ leaf split is unnecessary")
	ErrNoLeafSplit   = errors.New("B+ leaf entries cannot be split into two pages")
)

// Result contains two canonical pages and the first right-side key.
type Result struct {
	Left      []byte
	Right     []byte
	Separator []byte
}

// Split divides an ordered leaf at the feasible boundary with minimum byte imbalance.
func Split(width int64, leaf storagebplusleafpage.Leaf, rightPage int64) (Result, error) {
	if width < 36 || width > storagepagelayout.MaxPageBytes {
		return Result{}, storagebplusleafpage.ErrLeafWidth
	}
	if leaf.NextPage != storagebplusleafpage.NoNextPage && (leaf.NextPage < 0 || uint64(leaf.NextPage) >= maximumPortableLink) {
		return Result{}, storagebplusleafpage.ErrNextPage
	}
	if rightPage < 0 || uint64(rightPage) >= maximumPortableLink || rightPage == leaf.NextPage {
		return Result{}, ErrSplitLink
	}
	for i := 1; i < len(leaf.Entries); i++ {
		if bytes.Compare(leaf.Entries[i-1].Key, leaf.Entries[i].Key) >= 0 {
			return Result{}, storagebplusleafpage.ErrKeyOrder
		}
	}

	maxSlots := int((width - 36) / 12)
	if len(leaf.Entries) <= maxSlots {
		remaining := int(width) - 36 - len(leaf.Entries)*12
		fits := true
		for _, entry := range leaf.Entries {
			if len(entry.Key) > remaining || len(entry.Value) > remaining-len(entry.Key) {
				fits = false
				break
			}
			remaining -= len(entry.Key) + len(entry.Value)
		}
		if fits {
			return Result{}, ErrSplitUnneeded
		}
	}
	if len(leaf.Entries) < 2 || len(leaf.Entries) > 2*maxSlots {
		return Result{}, ErrNoLeafSplit
	}

	// Each side has width-36 bytes for directory, record prefixes, and
	// payload. Bound the combined cost before ranking any split boundary.
	pageBudget := width - 36
	remainingBudget := 2 * pageBudget
	for _, entry := range leaf.Entries {
		if remainingBudget < 12 {
			return Result{}, ErrNoLeafSplit
		}
		remainingBudget -= 12
		if int64(len(entry.Key)) > remainingBudget {
			return Result{}, ErrNoLeafSplit
		}
		remainingBudget -= int64(len(entry.Key))
		if int64(len(entry.Value)) > remainingBudget {
			return Result{}, ErrNoLeafSplit
		}
		remainingBudget -= int64(len(entry.Value))
	}
	totalAdditional := 2*pageBudget - remainingBudget

	bestBoundary := 0
	bestDifference := int64(width + 1)
	leftAdditional := int64(0)
	for boundary := 1; boundary < len(leaf.Entries); boundary++ {
		entry := leaf.Entries[boundary-1]
		leftAdditional += 12 + int64(len(entry.Key)) + int64(len(entry.Value))
		rightAdditional := totalAdditional - leftAdditional
		if leftAdditional > pageBudget || rightAdditional > pageBudget {
			continue
		}
		difference := leftAdditional - rightAdditional
		if difference < 0 {
			difference = -difference
		}
		if bestBoundary == 0 || difference < bestDifference {
			bestBoundary = boundary
			bestDifference = difference
		}
	}
	if bestBoundary == 0 {
		return Result{}, ErrNoLeafSplit
	}

	left := storagebplusleafpage.Leaf{NextPage: rightPage, Entries: leaf.Entries[:bestBoundary]}
	right := storagebplusleafpage.Leaf{NextPage: leaf.NextPage, Entries: leaf.Entries[bestBoundary:]}
	leftPage, err := storagebplusleafpage.Encode(width, left)
	if err != nil {
		return Result{}, err
	}
	rightPageBytes, err := storagebplusleafpage.Encode(width, right)
	if err != nil {
		return Result{}, err
	}
	return Result{Left: leftPage, Right: rightPageBytes, Separator: append([]byte(nil), right.Entries[0].Key...)}, nil
}
