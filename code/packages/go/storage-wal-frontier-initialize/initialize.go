// Package storagewalfrontierinitialize creates the first banked WAL epoch.
package storagewalfrontierinitialize

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture"
	storagewalcheckpointpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalfrontiercapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture"
	storagewalfrontierresetting "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-resetting"
)

var ErrInitialFrontierNonempty = errors.New("initial frontier reservation is not empty")

// Report retains each completed or attempted bootstrap stage.
type Report struct {
	Resetting storagewalcheckpointpublication.Receipt
	Prepared  storagewalfrontierresetting.Report
	Ready     storagewalcheckpointpublication.Receipt
}

// Initialize bootstraps epoch one. The caller holds an exclusive stable
// interval on the durable device, including across retries after interruption.
func Initialize(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout) (Report, error) {
	if err := storagewalfrontiercapture.ValidateBank(log, data, checkpoint, frontier); err != nil {
		return Report{}, err
	}
	pages, err := storagewalcheckpointcapture.ReadPages(device, log, data, checkpoint)
	if err != nil {
		return Report{}, err
	}

	var states [2]storagewalcheckpointslot.State
	var records [2]storagewalcheckpointrecord.Record
	for slot := range pages {
		states[slot], records[slot], err = storagewalcheckpointslot.Inspect(pages[slot][:storagewalcheckpointrecord.FrameBytes])
		if err != nil {
			return Report{}, err
		}
	}

	resetting := storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Resetting, Epoch: 1}
	ready := storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1}

	// A published Ready in slot one is the durable completion marker. This
	// retry needs no frontier or data read, so it preserves post-Ready writes.
	if states[0] == storagewalcheckpointslot.Published && records[0] == resetting &&
		states[1] == storagewalcheckpointslot.Published && records[1] == ready {
		return Report{Ready: storagewalcheckpointpublication.Receipt{
			Slot: 1, Confirmed: true, AlreadyCurrent: true,
		}}, nil
	}

	continueResetting := states[0] == storagewalcheckpointslot.Published && records[0] == resetting &&
		(states[1] == storagewalcheckpointslot.Vacant || states[1] == storagewalcheckpointslot.Staged)
	initializeResetting := (states[0] == storagewalcheckpointslot.Vacant || states[0] == storagewalcheckpointslot.Staged) &&
		states[1] == storagewalcheckpointslot.Vacant
	if !continueResetting && !initializeResetting {
		return Report{}, storagewalcheckpointpublication.ErrCheckpointOccupied
	}

	report := Report{}
	if initializeResetting {
		if err := requireZeroFrontier(device, frontier); err != nil {
			return Report{}, err
		}
		report.Resetting, err = storagewalcheckpointpublication.InitializeResetting(device, log, data, checkpoint)
		if err != nil {
			return report, err
		}
	}

	report.Prepared, err = storagewalfrontierresetting.Prepare(device, log, data, checkpoint, frontier, 1)
	if err != nil {
		return report, err
	}
	report.Ready, err = storagewalcheckpointpublication.Publish(device, log, data, checkpoint, ready)
	return report, err
}

func requireZeroFrontier(device blockdevicecontract.Device, frontier storagepagelayout.Layout) error {
	end := frontier.FirstBlock + frontier.PageCount*frontier.BlocksPerPage
	width := int(frontier.Geometry.BytesPerBlock)
	for block := frontier.FirstBlock; block < end; block++ {
		bytes, err := device.ReadBlock(block)
		if err != nil {
			return err
		}
		if len(bytes) != width {
			return storagepageio.ErrBlockWidthMismatch
		}
		for _, value := range bytes {
			if value != 0 {
				return ErrInitialFrontierNonempty
			}
		}
	}
	return nil
}
