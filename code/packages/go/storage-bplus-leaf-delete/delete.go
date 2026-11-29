// Package storagebplusleafdelete deletes one exact key from an immutable B+ leaf page.
package storagebplusleafdelete

import (
	"bytes"
	"sort"

	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
)

// Result describes whether a key was removed. Image is owned and canonical when Removed is true.
type Result struct {
	Removed bool
	Image   []byte
}

// Delete removes one matching key while preserving leaf order and successor identity.
// It decodes before searching, so malformed input is refused even for a miss.
func Delete(page, key []byte) (Result, error) {
	leaf, err := storagebplusleafpage.Decode(page)
	if err != nil {
		return Result{}, err
	}
	index := sort.Search(len(leaf.Entries), func(index int) bool {
		return bytes.Compare(leaf.Entries[index].Key, key) >= 0
	})
	if index == len(leaf.Entries) || !bytes.Equal(leaf.Entries[index].Key, key) {
		return Result{}, nil
	}
	remaining := make([]storagebplusleafpage.Entry, 0, len(leaf.Entries)-1)
	remaining = append(remaining, leaf.Entries[:index]...)
	remaining = append(remaining, leaf.Entries[index+1:]...)
	image, err := storagebplusleafpage.Encode(int64(len(page)), storagebplusleafpage.Leaf{
		NextPage: leaf.NextPage,
		Entries:  remaining,
	})
	if err != nil {
		return Result{}, err
	}
	return Result{Removed: true, Image: image}, nil
}
