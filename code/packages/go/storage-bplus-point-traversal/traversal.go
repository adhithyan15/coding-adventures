// Package storagebpluspointtraversal looks up keys and captures paths in persisted B+ pages.
package storagebpluspointtraversal

import (
	"bytes"
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebpluspagesearch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-search"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

const MaxTraversalPages = 64

var (
	ErrPageCycle      = errors.New("B+ traversal page cycle")
	ErrNodeKind       = errors.New("B+ traversal node kind is invalid")
	ErrTraversalDepth = errors.New("B+ traversal depth exceeded")
)

// Ancestor records one visited internal page and the child ordinal selected from it.
type Ancestor struct {
	PageID       int64
	Image        []byte
	ChildOrdinal int
}

// Path owns the persisted images along a successful root-to-leaf traversal.
type Path struct {
	Ancestors []Ancestor
	LeafID    int64
	Leaf      []byte
}

// Lookup follows a root-relative page chain and searches its reached leaf.
// It intentionally does not retain internal-page images.
func Lookup(device blockdevicecontract.Device, layout storagepagelayout.Layout, root int64, key []byte) ([]byte, bool, error) {
	_, value, present, err := traverse(device, layout, root, key, false)
	return value, present, err
}

// CapturePath follows the same validated path as Lookup and returns detached page images.
func CapturePath(device blockdevicecontract.Device, layout storagepagelayout.Layout, root int64, key []byte) (Path, error) {
	path, _, _, err := traverse(device, layout, root, key, true)
	if err != nil {
		return Path{}, err
	}
	return path, nil
}

func traverse(device blockdevicecontract.Device, layout storagepagelayout.Layout, root int64, key []byte, capture bool) (Path, []byte, bool, error) {
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		return Path{}, nil, false, err
	}
	path := Path{}
	visited := make([]int64, 0, MaxTraversalPages)
	pageID := root
	for {
		visited = append(visited, pageID)
		page, err := pager.ReadPage(pageID)
		if err != nil {
			return path, nil, false, err
		}
		slots, err := storageslottedpage.Decode(page)
		if err != nil {
			return path, nil, false, err
		}
		if len(slots) == 0 || !slots[0].Live || len(slots[0].Data) < 4 {
			return path, nil, false, ErrNodeKind
		}
		marker := slots[0].Data[:4]
		switch {
		case bytes.Equal(marker, []byte("DBBL")):
			value, present, err := storagebpluspagesearch.Find(page, key)
			if err != nil {
				return path, nil, false, err
			}
			if capture {
				path.LeafID = pageID
				path.Leaf = page
			}
			return path, value, present, nil
		case bytes.Equal(marker, []byte("DBBI")):
			child, err := storagebpluspagesearch.RouteChild(page, key)
			if err != nil {
				return path, nil, false, err
			}
			if len(visited) == MaxTraversalPages {
				return path, nil, false, ErrTraversalDepth
			}
			for _, previous := range visited {
				if previous == child.PageID {
					return path, nil, false, ErrPageCycle
				}
			}
			if capture {
				path.Ancestors = append(path.Ancestors, Ancestor{
					PageID:       pageID,
					Image:        page,
					ChildOrdinal: child.Ordinal,
				})
			}
			pageID = child.PageID
		default:
			return path, nil, false, ErrNodeKind
		}
	}
}
