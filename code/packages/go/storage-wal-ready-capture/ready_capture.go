// Package storagewalreadycapture captures a Ready checkpoint's legacy WAL view.
package storagewalreadycapture

import (
	"github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append"
	storagewalcheckpointcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reservation"
	storagewalscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan"
)

const maxPortableEpoch uint64 = 9_007_199_254_740_991

// Snapshot preserves the Ready checkpoint selected for epoch and its detached
// classification of the complete legacy WAL reservation.
type Snapshot struct {
	Checkpoint storagewalcheckpointrecord.Record
	Scan       storagewalscan.Scan
}

// Capture validates the requested epoch, selects the checkpoint, and only then
// reads and scans the WAL reservation. The caller holds the stable serialized
// interval across this capture and subsequent planning or publication.
func Capture(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, epoch uint64) (Snapshot, error) {
	if epoch == 0 || epoch > maxPortableEpoch {
		return Snapshot{}, storagewalreadycommit.ErrInvalidEpoch
	}
	captured, err := storagewalcheckpointcapture.Capture(device, log, data, checkpoint)
	if err != nil {
		return Snapshot{}, err
	}
	selected := captured.Selection.Record
	if selected.Phase == storagewalcheckpointrecord.Resetting {
		return Snapshot{}, storagewalreadycommit.ErrCheckpointResetting
	}
	if selected.Epoch != epoch {
		return Snapshot{}, storagewalreadycommit.ErrCheckpointEpoch
	}

	_, scan, err := storagewalreservation.Capture(device, log)
	if err != nil {
		return Snapshot{}, err
	}
	if scan.Tail == storagewalscan.Damaged {
		return Snapshot{}, &storagewalappend.DamagedTailError{Page: scan.TailPage, Cause: scan.Cause}
	}
	return Snapshot{Checkpoint: selected, Scan: scan}, nil
}
