// Package storagewalfrontiersession serves page reads and banked WAL
// transactions through one recoverable device gate.
package storagewalfrontiersession

import (
	"context"
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storageexclusive "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exclusive-device"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalfrontiercommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-commit"
	storagewalfrontierepochadvance "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-epoch-advance"
	storagewalfrontierrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-recovery"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
)

// Layouts describes the non-overlapping WAL, data, checkpoint and frontier
// regions used by one banked WAL session.
type Layouts struct {
	Log, Data, Checkpoint, Frontier storagepagelayout.Layout
}

// Session serializes every foreground device operation and recovery through a
// single recoverable gate.
type Session struct {
	gate    *storageexclusive.RecoverableGate
	layouts Layouts
}

// ErrSession is returned by a nil or zero-value session.
var ErrSession = errors.New("session is nil or uninitialized")

// Open admits a fresh device and completes the phase-based durable recovery
// before exposing a session to callers.
func Open(ctx context.Context, device blockdevicecontract.Device, layouts Layouts) (*Session, storagewalfrontierrecovery.Report, error) {
	gate, err := storageexclusive.OpenRecoverable(device)
	if err != nil {
		return nil, storagewalfrontierrecovery.Report{}, err
	}
	var report storagewalfrontierrecovery.Report
	err = gate.Recover(ctx,
		func(_ context.Context, current blockdevicecontract.Device) (blockdevicecontract.Device, error) {
			return current, nil
		},
		func(_ context.Context, fresh blockdevicecontract.Device) error {
			var recoverErr error
			report, recoverErr = storagewalfrontierrecovery.Recover(fresh, layouts.Log, layouts.Data, layouts.Checkpoint, layouts.Frontier)
			return recoverErr
		},
	)
	if err != nil {
		return nil, report, err
	}
	return &Session{gate: gate, layouts: layouts}, report, nil
}

// ReadPage returns a detached page from the current data layout.
func (session *Session) ReadPage(ctx context.Context, pageID int64) ([]byte, error) {
	if session == nil || session.gate == nil {
		return nil, ErrSession
	}
	var page []byte
	err := session.gate.Run(ctx, func(_ context.Context, device blockdevicecontract.Device) error {
		pager, err := storagepageio.Open(device, session.layouts.Data)
		if err != nil {
			return err
		}
		page, err = pager.ReadPage(pageID)
		if err != nil {
			return err
		}
		return nil
	})
	if err != nil {
		return nil, err
	}
	return page, nil
}

// Commit appends and applies a transaction while holding the session's one
// exclusive device interval. A refusal before callback entry returns a zero
// result and the gate's exact error.
func (session *Session) Commit(ctx context.Context, epoch, txID uint64, images []storagewalpreparecommit.PageImage) (storagewalfrontiercommit.Result, error) {
	if session == nil || session.gate == nil {
		return storagewalfrontiercommit.Result{}, ErrSession
	}
	var result storagewalfrontiercommit.Result
	err := session.gate.Run(ctx, func(_ context.Context, device blockdevicecontract.Device) error {
		var commitErr error
		result, commitErr = storagewalfrontiercommit.Commit(
			device, session.layouts.Log, session.layouts.Data, session.layouts.Checkpoint, session.layouts.Frontier,
			epoch, txID, images,
		)
		return commitErr
	})
	return result, err
}

// Advance completes the requested epoch transition under the session gate.
func (session *Session) Advance(ctx context.Context, target uint64) (storagewalfrontierepochadvance.Report, error) {
	if session == nil || session.gate == nil {
		return storagewalfrontierepochadvance.Report{}, ErrSession
	}
	var report storagewalfrontierepochadvance.Report
	err := session.gate.Run(ctx, func(_ context.Context, device blockdevicecontract.Device) error {
		var advanceErr error
		report, advanceErr = storagewalfrontierepochadvance.Advance(
			device, session.layouts.Log, session.layouts.Data, session.layouts.Checkpoint, session.layouts.Frontier, target,
		)
		return advanceErr
	})
	return report, err
}

// Recover obtains a fresh durable device view and runs phase-based recovery
// while foreground access remains fenced and the same gate permit is held.
func (session *Session) Recover(ctx context.Context, restart storageexclusive.Replacement) (storagewalfrontierrecovery.Report, error) {
	if session == nil || session.gate == nil {
		return storagewalfrontierrecovery.Report{}, ErrSession
	}
	var report storagewalfrontierrecovery.Report
	err := session.gate.Recover(ctx, restart, func(_ context.Context, fresh blockdevicecontract.Device) error {
		var recoverErr error
		report, recoverErr = storagewalfrontierrecovery.Recover(
			fresh, session.layouts.Log, session.layouts.Data, session.layouts.Checkpoint, session.layouts.Frontier,
		)
		return recoverErr
	})
	return report, err
}
