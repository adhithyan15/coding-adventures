// Package storagewalfrontiercapture reads three fixed frontier copies without changing the device.
package storagewalfrontiercapture

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-layout"
	storagewalfrontierquorum "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-quorum"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
)

const (
	frontierCopies   int64  = 3
	maxPortableEpoch uint64 = 9_007_199_254_740_991
)

var (
	ErrFrontierShape   = errors.New("frontier reservation has invalid shape")
	ErrFrontierOverlap = errors.New("frontier reservation overlaps log, data, or checkpoint")
)

// Validate admits a three-page frontier reservation disjoint from the log,
// data, and two-page checkpoint reservations.
func Validate(log, data, checkpoint, frontier storagepagelayout.Layout) error {
	if err := storagewalcheckpointlayout.Validate(log, data, checkpoint); err != nil {
		return err
	}
	if err := frontier.Validate(); err != nil {
		return err
	}
	if frontier.Geometry != log.Geometry {
		return storagepageio.ErrGeometryMismatch
	}
	requiredBlocks := int64(1 + (storagewalfrontierrecord.FrameBytes-1)/int(frontier.Geometry.BytesPerBlock))
	if frontier.PageCount != frontierCopies || frontier.BlocksPerPage != requiredBlocks {
		return ErrFrontierShape
	}
	if overlaps(frontier, log) || overlaps(frontier, data) || overlaps(frontier, checkpoint) {
		return ErrFrontierOverlap
	}
	return nil
}

// Capture reads frontier pages 0, 1, and 2 in order and applies the exact
// three-copy quorum. The caller supplies a stable device view for this call.
func Capture(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, epoch uint64) (storagewalfrontierquorum.Selection, error) {
	if epoch == 0 || epoch > maxPortableEpoch {
		return storagewalfrontierquorum.Selection{}, storagewalfrontierquorum.ErrEpoch
	}
	if err := Validate(log, data, checkpoint, frontier); err != nil {
		return storagewalfrontierquorum.Selection{}, err
	}
	pager, err := storagepageio.Open(device, frontier)
	if err != nil {
		return storagewalfrontierquorum.Selection{}, err
	}

	var frames [frontierCopies][]byte
	for pageID := int64(0); pageID < frontierCopies; pageID++ {
		page, err := pager.ReadPage(pageID)
		if err != nil {
			return storagewalfrontierquorum.Selection{}, err
		}
		if hasNonzeroPadding(page[storagewalfrontierrecord.FrameBytes:]) {
			continue
		}
		frames[pageID] = page[:storagewalfrontierrecord.FrameBytes]
	}
	return storagewalfrontierquorum.Select(epoch, frames)
}

func overlaps(left, right storagepagelayout.Layout) bool {
	leftEnd := left.FirstBlock + left.PageCount*left.BlocksPerPage
	rightEnd := right.FirstBlock + right.PageCount*right.BlocksPerPage
	return left.FirstBlock < rightEnd && right.FirstBlock < leftEnd
}

func hasNonzeroPadding(padding []byte) bool {
	for _, value := range padding {
		if value != 0 {
			return true
		}
	}
	return false
}
