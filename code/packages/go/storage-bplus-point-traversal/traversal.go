// Package storagebpluspointtraversal looks up a key by following persisted B+ pages.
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

// Lookup follows a root-relative page chain and searches its reached leaf.
func Lookup(device blockdevicecontract.Device, layout storagepagelayout.Layout, root int64, key []byte) ([]byte, bool, error) {
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		return nil, false, err
	}
	visited := make([]int64, 0, MaxTraversalPages)
	pageID := root
	for {
		visited = append(visited, pageID)
		page, err := pager.ReadPage(pageID)
		if err != nil {
			return nil, false, err
		}
		slots, err := storageslottedpage.Decode(page)
		if err != nil {
			return nil, false, err
		}
		if len(slots) == 0 || !slots[0].Live || len(slots[0].Data) < 4 {
			return nil, false, ErrNodeKind
		}
		marker := slots[0].Data[:4]
		switch {
		case bytes.Equal(marker, []byte("DBBL")):
			value, present, err := storagebpluspagesearch.Find(page, key)
			if err != nil {
				return nil, false, err
			}
			return value, present, nil
		case bytes.Equal(marker, []byte("DBBI")):
			child, err := storagebpluspagesearch.Route(page, key)
			if err != nil {
				return nil, false, err
			}
			if len(visited) == MaxTraversalPages {
				return nil, false, ErrTraversalDepth
			}
			for _, previous := range visited {
				if previous == child {
					return nil, false, ErrPageCycle
				}
			}
			pageID = child
		default:
			return nil, false, ErrNodeKind
		}
	}
}
