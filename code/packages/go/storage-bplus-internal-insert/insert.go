// Package storagebplusinternalinsert inserts one promoted separator into an internal page.
package storagebplusinternalinsert

import (
	"bytes"
	"errors"

	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
)

var ErrDuplicateSeparator = errors.New("B+ internal separator already exists")

// Insert adds separator and its right child while preserving the original leftmost route.
// The source is decoded before any insertion checks. Success returns a detached page;
// refusals return nil and do not mutate caller-owned input.
func Insert(page, separator []byte, rightPage int64) ([]byte, error) {
	decoded, err := storagebplusinternalpage.Decode(page)
	if err != nil {
		return nil, err
	}

	index := len(decoded.Separators)
	for i := range decoded.Separators {
		comparison := bytes.Compare(separator, decoded.Separators[i].Key)
		if comparison == 0 {
			return nil, ErrDuplicateSeparator
		}
		if comparison < 0 {
			index = i
			break
		}
	}

	separators := make([]storagebplusinternalpage.Separator, len(decoded.Separators)+1)
	copy(separators, decoded.Separators[:index])
	separators[index] = storagebplusinternalpage.Separator{Key: append([]byte(nil), separator...), RightPage: rightPage}
	copy(separators[index+1:], decoded.Separators[index:])

	return storagebplusinternalpage.Encode(int64(len(page)), storagebplusinternalpage.Internal{
		LeftPage: decoded.LeftPage, Separators: separators,
	})
}
