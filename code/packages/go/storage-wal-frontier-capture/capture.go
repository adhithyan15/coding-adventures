// Package storagewalfrontiercapture reads fixed frontier copies without changing the device.
package storagewalfrontiercapture

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-layout"
	storagewalfrontierbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection"
	storagewalfrontierquorum "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-quorum"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
)

const (
	frontierCopies     int64  = 3
	frontierBankCopies int64  = 4
	maxPortableEpoch   uint64 = 9_007_199_254_740_991
)

var (
	ErrFrontierShape   = errors.New("frontier reservation has invalid shape")
	ErrFrontierOverlap = errors.New("frontier reservation overlaps log, data, or checkpoint")
)

// Validate admits a three-page frontier reservation disjoint from the log,
// data, and two-page checkpoint reservations.
func Validate(log, data, checkpoint, frontier storagepagelayout.Layout) error {
	return validateCopies(log, data, checkpoint, frontier, frontierCopies)
}

// ValidateBank admits the four-page two-bank reservation with the same
// geometry, width and interval checks as the three-copy reservation.
func ValidateBank(log, data, checkpoint, frontier storagepagelayout.Layout) error {
	return validateCopies(log, data, checkpoint, frontier, frontierBankCopies)
}

func validateCopies(log, data, checkpoint, frontier storagepagelayout.Layout, copies int64) error {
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
	if frontier.PageCount != copies || frontier.BlocksPerPage != requiredBlocks {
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
	frames, err := readFrontierFrames(device, frontier, frontierCopies)
	if err != nil {
		return storagewalfrontierquorum.Selection{}, err
	}
	var candidates [frontierCopies][]byte
	copy(candidates[:], frames[:frontierCopies])
	return storagewalfrontierquorum.Select(epoch, candidates)
}

// CaptureBank reads four physical pages in slot order and applies the exact
// two-bank selection. The caller supplies a stable view of durable device bytes.
func CaptureBank(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, epoch uint64) (storagewalfrontierbankselection.Selection, error) {
	if epoch == 0 || epoch > maxPortableEpoch {
		return storagewalfrontierbankselection.Selection{}, storagewalfrontierbankselection.ErrEpoch
	}
	if err := ValidateBank(log, data, checkpoint, frontier); err != nil {
		return storagewalfrontierbankselection.Selection{}, err
	}
	frames, err := readFrontierFrames(device, frontier, frontierBankCopies)
	if err != nil {
		return storagewalfrontierbankselection.Selection{}, err
	}
	return storagewalfrontierbankselection.Select(epoch, frames)
}

func readFrontierFrames(device blockdevicecontract.Device, frontier storagepagelayout.Layout, copies int64) ([frontierBankCopies][]byte, error) {
	pager, err := storagepageio.Open(device, frontier)
	if err != nil {
		return [frontierBankCopies][]byte{}, err
	}
	var frames [frontierBankCopies][]byte
	for pageID := int64(0); pageID < copies; pageID++ {
		page, err := pager.ReadPage(pageID)
		if err != nil {
			return [frontierBankCopies][]byte{}, err
		}
		if hasNonzeroPadding(page[storagewalfrontierrecord.FrameBytes:]) {
			continue
		}
		frames[pageID] = page[:storagewalfrontierrecord.FrameBytes]
	}
	return frames, nil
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
