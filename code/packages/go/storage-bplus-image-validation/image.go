// Package storagebplusimagevalidation checks a captured B+ tree as one complete image.
package storagebplusimagevalidation

import (
	"bytes"
	"errors"

	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebpluspointtraversal "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-point-traversal"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

const (
	maxTreePages = 64
	maxPageID    = uint64(9_007_199_254_740_990)
)

var (
	ErrTreePageID       = errors.New("B+ image page ID is not portable")
	ErrUnreachablePage  = errors.New("B+ image contains an unreachable page")
	ErrTreeAlias        = errors.New("B+ image page has multiple owners")
	ErrTreeMissing      = errors.New("B+ image references a missing page")
	ErrTreeWidth        = errors.New("B+ image page width differs from catalog")
	ErrTreeDepth        = errors.New("B+ image path exceeds page limit")
	ErrTreeRange        = errors.New("B+ image key is outside its inherited range")
	ErrUnequalLeafDepth = errors.New("B+ image leaves have unequal depth")
	ErrTreeLeafLink     = errors.New("B+ image leaf links do not match traversal order")
)

// Report describes a fully validated captured tree. Refusals return the zero report.
type Report struct {
	RootID int64
	Height int
	Pages  int
	Leaves int
}

type bounds struct {
	lower    []byte
	hasLower bool
	upper    []byte
	hasUpper bool
}

type walkState struct {
	catalogID    int64
	width        int
	pages        map[int64][]byte
	visited      map[int64]struct{}
	leafDepth    int
	previousNext int64
	report       Report
}

// Validate checks every supplied page against the catalog-rooted tree and its in-order leaf chain.
// It reads the supplied images without mutating them and returns an owned scalar summary.
func Validate(catalogID int64, catalogImage []byte, pages map[int64][]byte) (Report, error) {
	root, err := storagebplusrootpage.Decode(catalogImage)
	if err != nil {
		return Report{}, err
	}
	if !portableID(catalogID) {
		return Report{}, ErrTreePageID
	}
	if !root.Present {
		if len(pages) == 0 {
			return Report{}, nil
		}
		return Report{}, ErrUnreachablePage
	}
	visitedCapacity := len(pages)
	if visitedCapacity > maxTreePages {
		visitedCapacity = maxTreePages
	}
	state := walkState{
		catalogID: catalogID,
		width:     len(catalogImage),
		pages:     pages,
		visited:   make(map[int64]struct{}, visitedCapacity),
		report:    Report{RootID: root.PageID},
	}
	if err := state.visit(root.PageID, 1, bounds{}); err != nil {
		return Report{}, err
	}
	if state.previousNext != storagebplusleafpage.NoNextPage {
		return Report{}, ErrTreeLeafLink
	}
	if len(state.visited) != len(pages) {
		return Report{}, ErrUnreachablePage
	}
	state.report.Height = state.leafDepth
	return state.report, nil
}

func portableID(id int64) bool { return id >= 0 && uint64(id) <= maxPageID }

func (state *walkState) visit(id int64, depth int, inherited bounds) error {
	if id == state.catalogID {
		return ErrTreeAlias
	}
	if _, exists := state.visited[id]; exists {
		return ErrTreeAlias
	}
	image, exists := state.pages[id]
	if !exists {
		return ErrTreeMissing
	}
	if len(image) != state.width {
		return ErrTreeWidth
	}
	state.visited[id] = struct{}{}
	slots, err := storageslottedpage.Decode(image)
	if err != nil {
		return err
	}
	if len(slots) == 0 || !slots[0].Live || len(slots[0].Data) < 4 {
		return storagebpluspointtraversal.ErrNodeKind
	}
	switch string(slots[0].Data[:4]) {
	case "DBBI":
		node, err := storagebplusinternalpage.Decode(image)
		if err != nil {
			return err
		}
		for _, separator := range node.Separators {
			if !insideRange(separator.Key, inherited) {
				return ErrTreeRange
			}
		}
		leftBounds := inherited
		if len(node.Separators) > 0 {
			leftBounds.upper, leftBounds.hasUpper = node.Separators[0].Key, true
		}
		if depth >= maxTreePages {
			return ErrTreeDepth
		}
		if err := state.visit(node.LeftPage, depth+1, leftBounds); err != nil {
			return err
		}
		for ordinal, separator := range node.Separators {
			childBounds := inherited
			childBounds.lower, childBounds.hasLower = separator.Key, true
			if ordinal+1 < len(node.Separators) {
				childBounds.upper, childBounds.hasUpper = node.Separators[ordinal+1].Key, true
			}
			if err := state.visit(separator.RightPage, depth+1, childBounds); err != nil {
				return err
			}
		}
	case "DBBL":
		leaf, err := storagebplusleafpage.Decode(image)
		if err != nil {
			return err
		}
		for _, entry := range leaf.Entries {
			if !insideRange(entry.Key, inherited) {
				return ErrTreeRange
			}
		}
		if state.leafDepth == 0 {
			state.leafDepth = depth
		} else {
			if state.leafDepth != depth {
				return ErrUnequalLeafDepth
			}
			if state.previousNext != id {
				return ErrTreeLeafLink
			}
		}
		state.previousNext = leaf.NextPage
		state.report.Leaves++
	default:
		return storagebpluspointtraversal.ErrNodeKind
	}
	state.report.Pages++
	return nil
}

func insideRange(key []byte, inherited bounds) bool {
	if inherited.hasLower && bytes.Compare(key, inherited.lower) < 0 {
		return false
	}
	if inherited.hasUpper && bytes.Compare(key, inherited.upper) >= 0 {
		return false
	}
	return true
}
