// Package storageleveldbbootstrapretryplan composes pure suffix-write actions
// for resuming one recognized initial bootstrap projection.
package storageleveldbbootstrapretryplan

import (
	"bytes"
	"errors"
	"io/fs"

	storageleveldbbootstrapassess "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-assess"
	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
	storageleveldbbootstrappublish "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-publish"
)

var (
	// ErrUnrecognized reports a snapshot that is not one of the pure assessor's
	// exact ordered projections. It never authorizes cleanup or overwrite.
	ErrUnrecognized = errors.New("LevelDB bootstrap retry plan: unrecognized projection")
)

// Operation identifies one explicit action for a future lease-held executor.
type Operation uint8

const (
	// OperationVerifyExisting opens a regular file without following its final
	// component, verifies exact observed bytes and object identity, and retains
	// that descriptor for later actions on the same Name.
	OperationVerifyExisting Operation = iota + 1
	// OperationCreateExclusive creates a new basename without replacement and
	// retains the returned descriptor for later actions on the same Name.
	OperationCreateExclusive
	// OperationWriteAt writes only Data at Offset through the retained
	// descriptor; it never truncates a file.
	OperationWriteAt
	// OperationSyncFile syncs a named held file descriptor.
	OperationSyncFile
	// OperationCloseFile closes a named held file descriptor.
	OperationCloseFile
	// OperationSyncDirectory syncs the held directory namespace.
	OperationSyncDirectory
	// OperationPublishNoReplace atomically renames Name to Destination only if
	// Destination is absent.
	OperationPublishNoReplace
	// OperationValidateOpen performs normal LevelDB open/recovery and transfers
	// the held lease to the returned database owner.
	OperationValidateOpen
)

// Action is one detached step. Expected is used by VerifyExisting; Data is an
// exact write payload. Both byte slices are owned by the returned Plan.
type Action struct {
	Kind        Operation
	Name        string
	Destination string
	Offset      int64
	Mode        fs.FileMode
	Expected    []byte
	Data        []byte
}

// Plan is the ordered suffix-write plan for one recognized projection.
// Actions are descriptive only and do not imply any filesystem effect.
type Plan struct {
	Projection storageleveldbbootstrapassess.Projection
	Actions    []Action
}

// Compose validates a detached snapshot and describes how a future executor
// can continue it. Existing partial manifest and staging bytes are verified
// and preserved; writes start at their observed offsets. The caller must
// reacquire and retain one directory lease, recapture/revalidate the namespace,
// and recompute this plan before executing any action. snapshot is borrowed and
// must remain stable for the duration of this call. The returned actions own
// their Expected and Data byte slices and remain unchanged if the caller later
// mutates snapshot buffers.
func Compose(snapshot storageleveldbbootstrapassess.Snapshot, maxManifestRecordBytes int, maxFieldBytes uint32) (Plan, error) {
	assessment, err := storageleveldbbootstrapassess.Assess(snapshot, maxManifestRecordBytes, maxFieldBytes)
	if err != nil {
		return Plan{}, err
	}
	if assessment.Projection == storageleveldbbootstrapassess.ProjectionUnrecognized {
		return Plan{}, ErrUnrecognized
	}
	bootstrap, err := storageleveldbbootstrapplan.Compose(maxManifestRecordBytes, maxFieldBytes)
	if err != nil {
		return Plan{}, err
	}
	plan := Plan{Projection: assessment.Projection}
	appendVerify := func(name string, expected []byte) {
		plan.Actions = append(plan.Actions, Action{Kind: OperationVerifyExisting, Name: name, Expected: bytes.Clone(expected)})
	}
	appendCreate := func(name string) {
		plan.Actions = append(plan.Actions, Action{Kind: OperationCreateExclusive, Name: name, Mode: 0644})
	}
	appendWrite := func(name string, offset int, data []byte) {
		if len(data) == 0 {
			return
		}
		plan.Actions = append(plan.Actions, Action{Kind: OperationWriteAt, Name: name, Offset: int64(offset), Data: bytes.Clone(data)})
	}
	appendSyncClose := func(name string) {
		plan.Actions = append(plan.Actions,
			Action{Kind: OperationSyncFile, Name: name},
			Action{Kind: OperationCloseFile, Name: name},
		)
	}
	appendNamespaceSync := func() {
		plan.Actions = append(plan.Actions, Action{Kind: OperationSyncDirectory})
	}
	appendDataFiles := func() {
		appendCreate(bootstrap.WALName)
		appendSyncClose(bootstrap.WALName)
		appendNamespaceSync()
	}
	appendCurrentPublication := func(offset int, suffix []byte) {
		appendCreate(storageleveldbbootstrappublish.CurrentTempName)
		appendWrite(storageleveldbbootstrappublish.CurrentTempName, offset, suffix)
		appendSyncClose(storageleveldbbootstrappublish.CurrentTempName)
		plan.Actions = append(plan.Actions, Action{
			Kind:        OperationPublishNoReplace,
			Name:        storageleveldbbootstrappublish.CurrentTempName,
			Destination: bootstrap.CurrentName,
		})
		appendNamespaceSync()
		plan.Actions = append(plan.Actions, Action{Kind: OperationValidateOpen})
	}
	appendExistingDataBarrier := func(includeCurrent bool) {
		appendSyncClose(bootstrap.ManifestName)
		appendSyncClose(bootstrap.WALName)
		if includeCurrent {
			appendSyncClose(bootstrap.CurrentName)
		}
		appendNamespaceSync()
	}

	switch assessment.Projection {
	case storageleveldbbootstrapassess.ProjectionEmpty:
		appendCreate(bootstrap.ManifestName)
		appendWrite(bootstrap.ManifestName, 0, bootstrap.Manifest)
		appendSyncClose(bootstrap.ManifestName)
		appendDataFiles()
		appendCurrentPublication(0, bootstrap.Current)
	case storageleveldbbootstrapassess.ProjectionManifestBytesPrefix:
		prefix := snapshot.Manifest.Data
		appendVerify(bootstrap.ManifestName, prefix)
		appendWrite(bootstrap.ManifestName, len(prefix), bootstrap.Manifest[len(prefix):])
		appendSyncClose(bootstrap.ManifestName)
		appendDataFiles()
		appendCurrentPublication(0, bootstrap.Current)
	case storageleveldbbootstrapassess.ProjectionManifestComplete:
		appendVerify(bootstrap.ManifestName, bootstrap.Manifest)
		appendSyncClose(bootstrap.ManifestName)
		appendDataFiles()
		appendCurrentPublication(0, bootstrap.Current)
	case storageleveldbbootstrapassess.ProjectionManifestAndEmptyWAL:
		appendVerify(bootstrap.ManifestName, bootstrap.Manifest)
		appendVerify(bootstrap.WALName, nil)
		appendExistingDataBarrier(false)
		appendCurrentPublication(0, bootstrap.Current)
	case storageleveldbbootstrapassess.ProjectionCurrentTempPrefix:
		prefix := snapshot.CurrentTmp.Data
		appendVerify(bootstrap.ManifestName, bootstrap.Manifest)
		appendVerify(bootstrap.WALName, nil)
		appendVerify(storageleveldbbootstrappublish.CurrentTempName, prefix)
		appendExistingDataBarrier(false)
		appendWrite(storageleveldbbootstrappublish.CurrentTempName, len(prefix), bootstrap.Current[len(prefix):])
		appendSyncClose(storageleveldbbootstrappublish.CurrentTempName)
		plan.Actions = append(plan.Actions, Action{Kind: OperationPublishNoReplace, Name: storageleveldbbootstrappublish.CurrentTempName, Destination: bootstrap.CurrentName})
		appendNamespaceSync()
		plan.Actions = append(plan.Actions, Action{Kind: OperationValidateOpen})
	case storageleveldbbootstrapassess.ProjectionCurrentPublished:
		appendVerify(bootstrap.ManifestName, bootstrap.Manifest)
		appendVerify(bootstrap.WALName, nil)
		appendVerify(bootstrap.CurrentName, bootstrap.Current)
		appendExistingDataBarrier(true)
		plan.Actions = append(plan.Actions, Action{Kind: OperationValidateOpen})
	default:
		return Plan{}, ErrUnrecognized
	}
	return plan, nil
}
