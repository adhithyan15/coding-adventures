// Package storagepageownershipplacement maps managed page IDs to reserved ownership cells.
package storagepageownershipplacement

import (
	"errors"

	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
)

// PageRange is a contiguous relative page interval.
type PageRange struct {
	First int64
	Count int64
}

var (
	// ErrManagedRange identifies a managed page interval outside the data reservation.
	ErrManagedRange = errors.New("managed page range is invalid")
	// ErrCellRange identifies an ownership-cell interval outside the data reservation.
	ErrCellRange = errors.New("ownership cell range is invalid")
	// ErrCount identifies unequal managed and ownership-cell counts.
	ErrCount = errors.New("managed and cell ranges have different counts")
	// ErrOverlap identifies intersecting managed and ownership-cell intervals.
	ErrOverlap = errors.New("managed and cell ranges overlap")
	// ErrManagedPage identifies a candidate outside the managed interval.
	ErrManagedPage = errors.New("page ID is outside the managed range")
)

// CellID returns the ownership-cell relative ID corresponding to pageID.
// It performs no device I/O and returns zero on every refusal.
func CellID(data storagepagelayout.Layout, managed, cells PageRange, pageID int64) (int64, error) {
	if err := data.Validate(); err != nil {
		return 0, err
	}
	if !validRange(data.PageCount, managed) {
		return 0, ErrManagedRange
	}
	if !validRange(data.PageCount, cells) {
		return 0, ErrCellRange
	}
	if managed.Count != cells.Count {
		return 0, ErrCount
	}
	managedEnd := managed.First + managed.Count
	cellsEnd := cells.First + cells.Count
	if managed.First < cellsEnd && cells.First < managedEnd {
		return 0, ErrOverlap
	}
	if pageID < managed.First || pageID-managed.First >= managed.Count {
		return 0, ErrManagedPage
	}
	return cells.First + (pageID - managed.First), nil
}

func validRange(pageCount int64, r PageRange) bool {
	if r.First < 0 || r.Count <= 0 || r.First >= pageCount {
		return false
	}
	remaining := pageCount - r.First
	return r.Count <= remaining
}
