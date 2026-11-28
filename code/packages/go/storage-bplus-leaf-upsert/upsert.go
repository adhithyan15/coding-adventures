// Package storagebplusleafupsert inserts or replaces one persisted leaf entry.
package storagebplusleafupsert

import (
	"bytes"
	"sort"

	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
)

// Upsert returns a detached leaf page with key inserted or replaced.
func Upsert(page, key, value []byte) ([]byte, error) {
	leaf, err := storagebplusleafpage.Decode(page)
	if err != nil {
		return nil, err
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
	return storagebplusleafpage.Encode(int64(len(page)), leaf)
}
