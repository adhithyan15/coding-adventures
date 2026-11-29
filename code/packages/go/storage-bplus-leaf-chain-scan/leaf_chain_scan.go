// Package storagebplusleafchainscan scans records through persisted leaf links.
package storagebplusleafchainscan

import (
	"bytes"
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
)

const (
	MaxScanLeaves  = 64
	MaxScanEntries = 4096
)

var (
	ErrScanLimit      = errors.New("B+ leaf scan limit is invalid")
	ErrLeafCycle      = errors.New("B+ leaf chain contains a cycle")
	ErrScanDepth      = errors.New("B+ leaf scan depth exceeded")
	ErrLeafChainOrder = errors.New("B+ leaf chain keys are not strictly increasing")
)

// Scan returns up to limit entries in persisted leaf-chain order.
func Scan(device blockdevicecontract.Device, layout storagepagelayout.Layout, first int64, limit int) ([]storagebplusleafpage.Entry, error) {
	if limit < 1 || limit > MaxScanEntries {
		return nil, ErrScanLimit
	}
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		return nil, err
	}
	visited := make([]int64, 0, MaxScanLeaves)
	var result []storagebplusleafpage.Entry
	var previousLast []byte
	pageID := first
	for {
		for _, prior := range visited {
			if prior == pageID {
				return nil, ErrLeafCycle
			}
		}
		visited = append(visited, pageID)
		page, err := pager.ReadPage(pageID)
		if err != nil {
			return nil, err
		}
		leaf, err := storagebplusleafpage.Decode(page)
		if err != nil {
			return nil, err
		}
		if len(leaf.Entries) > 0 {
			if previousLast != nil && bytes.Compare(previousLast, leaf.Entries[0].Key) >= 0 {
				return nil, ErrLeafChainOrder
			}
			previousLast = leaf.Entries[len(leaf.Entries)-1].Key
			remaining := limit - len(result)
			take := len(leaf.Entries)
			if take > remaining {
				take = remaining
			}
			result = append(result, leaf.Entries[:take]...)
			if len(result) == limit {
				return result, nil
			}
		}
		if leaf.NextPage == storagebplusleafpage.NoNextPage {
			return result, nil
		}
		if len(visited) == MaxScanLeaves {
			return nil, ErrScanDepth
		}
		pageID = leaf.NextPage
	}
}
