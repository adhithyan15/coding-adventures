// Package storagebpluspagesearch routes and finds keys in persisted B+ pages.
package storagebpluspagesearch

import (
	"bytes"
	"sort"

	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
)

// Child preserves both a selected page identity and its separator ordinal.
type Child struct {
	Ordinal int
	PageID  int64
}

// Route selects the child page for key after validating the complete internal page.
func Route(internalPage, key []byte) (int64, error) {
	child, err := RouteChild(internalPage, key)
	if err != nil {
		return 0, err
	}
	return child.PageID, nil
}

// RouteChild validates the complete internal page and returns the selected child ordinal.
func RouteChild(internalPage, key []byte) (Child, error) {
	node, err := storagebplusinternalpage.Decode(internalPage)
	if err != nil {
		return Child{}, err
	}
	ordinal := sort.Search(len(node.Separators), func(i int) bool {
		return bytes.Compare(node.Separators[i].Key, key) > 0
	})
	if ordinal == 0 {
		return Child{Ordinal: 0, PageID: node.LeftPage}, nil
	}
	return Child{Ordinal: ordinal, PageID: node.Separators[ordinal-1].RightPage}, nil
}

// Find searches a fully validated leaf page and returns a detached value on a hit.
func Find(leafPage, key []byte) ([]byte, bool, error) {
	leaf, err := storagebplusleafpage.Decode(leafPage)
	if err != nil {
		return nil, false, err
	}
	index := sort.Search(len(leaf.Entries), func(i int) bool {
		return bytes.Compare(leaf.Entries[i].Key, key) >= 0
	})
	if index == len(leaf.Entries) || !bytes.Equal(leaf.Entries[index].Key, key) {
		return nil, false, nil
	}
	value := leaf.Entries[index].Value
	if len(value) == 0 {
		return nil, true, nil
	}
	return append([]byte(nil), value...), true, nil
}
