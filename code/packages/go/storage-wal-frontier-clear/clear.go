// Package storagewalfrontierclear clears only WAL pages beyond an admitted frontier.
package storagewalfrontierclear

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewaldatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout"
	storagewalfrontierprefix "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-prefix"
)

// Receipt reports the cleared suffix and whether the final barrier was acknowledged.
type Receipt struct {
	FirstPage     int64
	BlocksWritten int64
	Acknowledged  bool
}

// ClearSuffix zeros each physical block outside the admitted commit prefix.
// The caller holds one stable interval covering admission and clearing.
func ClearSuffix(device blockdevicecontract.Device, log, data storagepagelayout.Layout, lastCommitLSN uint64) (Receipt, error) {
	if err := storagewaldatalayout.Validate(log, data); err != nil {
		return Receipt{}, err
	}
	if lastCommitLSN != 0 && (lastCommitLSN < 2 || lastCommitLSN > uint64(log.PageCount)) {
		return Receipt{}, storagewalfrontierprefix.ErrFrontierRank
	}
	pager, err := storagepageio.Open(device, log)
	if err != nil {
		return Receipt{}, err
	}

	firstPage := int64(lastCommitLSN)
	receipt := Receipt{FirstPage: firstPage}
	if firstPage == log.PageCount {
		receipt.Acknowledged = true
		return receipt, nil
	}
	// Validate has already proved the product is positive and page-bounded.
	pageBytes := log.BlocksPerPage * log.Geometry.BytesPerBlock
	zeroPage := make([]byte, int(pageBytes))
	for page := firstPage; page < log.PageCount; page++ {
		written, err := pager.WritePage(page, zeroPage)
		receipt.BlocksWritten += written
		if err != nil {
			return receipt, err
		}
	}
	if err := pager.Flush(); err != nil {
		return receipt, err
	}
	receipt.Acknowledged = true
	return receipt, nil
}
