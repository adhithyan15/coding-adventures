// Package storagebplusleafupsert inserts or replaces entries in persisted B+ leaves.
package storagebplusleafupsert

import (
	"bytes"
	"errors"
	"sort"

	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusleafsplit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-split"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

// Upsert returns a detached leaf page with key inserted or replaced.
func Upsert(page, key, value []byte) ([]byte, error) {
	leaf, err := orderedEdit(page, key, value)
	if err != nil {
		return nil, err
	}
	return storagebplusleafpage.Encode(int64(len(page)), leaf)
}

// PlanUpsert emits one edited page when it fits, or a bounded leaf split plan otherwise.
func PlanUpsert(page, key, value []byte, rightPage int64) (storagebplusleafsplit.Result, error) {
	leaf, err := orderedEdit(page, key, value)
	if err != nil {
		return storagebplusleafsplit.Result{}, err
	}
	updated, err := storagebplusleafpage.Encode(int64(len(page)), leaf)
	if err == nil {
		return storagebplusleafsplit.Result{Left: updated}, nil
	}
	if !errors.Is(err, storageslottedpage.ErrPageFull) {
		return storagebplusleafsplit.Result{}, err
	}
	return storagebplusleafsplit.Split(int64(len(page)), leaf, rightPage)
}

// orderedEdit decodes and applies the same detached, unsigned-key-ordered edit for both APIs.
func orderedEdit(page, key, value []byte) (storagebplusleafpage.Leaf, error) {
	leaf, err := storagebplusleafpage.Decode(page)
	if err != nil {
		return storagebplusleafpage.Leaf{}, err
	}
	index := sort.Search(len(leaf.Entries), func(i int) bool {
		return bytes.Compare(leaf.Entries[i].Key, key) >= 0
	})
	if index < len(leaf.Entries) && bytes.Equal(leaf.Entries[index].Key, key) {
		leaf.Entries[index].Value = append([]byte(nil), value...)
	} else {
		leaf.Entries = append(leaf.Entries, storagebplusleafpage.Entry{})
		copy(leaf.Entries[index+1:], leaf.Entries[index:])
		leaf.Entries[index] = storagebplusleafpage.Entry{
			Key:   append([]byte(nil), key...),
			Value: append([]byte(nil), value...),
		}
	}
	return leaf, nil
}
