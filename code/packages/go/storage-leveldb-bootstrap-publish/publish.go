// Package storageleveldbbootstrappublish publishes one checked minimal
// LevelDB namespace through an exclusively borrowed directory adapter.
package storageleveldbbootstrappublish

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"reflect"

	storageexactwriteat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-write-at"
	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
)

// CurrentTempName is LevelDB's staging basename for publishing CURRENT.
const CurrentTempName = "000001.dbtmp"

var (
	// ErrNilDirectory reports a missing borrowed directory adapter.
	ErrNilDirectory = errors.New("LevelDB bootstrap publish: nil directory")
	// ErrNilFile reports that exclusive creation returned no file handle.
	ErrNilFile = errors.New("LevelDB bootstrap publish: directory returned nil file")
	// ErrNilFileInfo reports that Lstat succeeded without metadata.
	ErrNilFileInfo = errors.New("LevelDB bootstrap publish: directory returned nil file info")
	// ErrNameReserved reports a pre-existing conventional bootstrap basename.
	ErrNameReserved = errors.New("LevelDB bootstrap publish: reserved name already exists")
)

// File is one newly created file opened for positioned writes and durability.
type File interface {
	io.WriterAt
	Sync() error
	Close() error
}

// Directory is one caller-owned namespace adapter. CreateExclusive must not
// replace existing names. PublishNoReplace must atomically move the source to
// the destination only if the destination is absent. Sync durably records
// namespace changes. Implementations must keep this namespace stable for the
// entire Publish call.
type Directory interface {
	Lstat(name string) (fs.FileInfo, error)
	CreateExclusive(name string, perm fs.FileMode) (File, error)
	PublishNoReplace(source, destination string) error
	Sync() error
}

// Stage is the most recent confirmed publisher milestone. A failed operation
// leaves Stage at the previous confirmed milestone and records its boundary in
// Receipt.FailureEffect.
type Stage uint8

const (
	// StageNoEffects means no file creation has been confirmed.
	StageNoEffects Stage = iota
	// StageManifestCreated means the manifest file handle was admitted.
	StageManifestCreated
	// StageManifestWritten means the exact manifest bytes were written.
	StageManifestWritten
	// StageManifestSynced means the manifest file Sync succeeded.
	StageManifestSynced
	// StageManifestClosed means the manifest Close succeeded.
	StageManifestClosed
	// StageWALCreated means the empty WAL file handle was admitted.
	StageWALCreated
	// StageWALSynced means the empty WAL file Sync succeeded.
	StageWALSynced
	// StageWALClosed means the WAL Close succeeded.
	StageWALClosed
	// StageInitialNamespaceSynced means directory Sync persisted both data names.
	StageInitialNamespaceSynced
	// StageCurrentTempCreated means the staging CURRENT file was admitted.
	StageCurrentTempCreated
	// StageCurrentWritten means the exact CURRENT bytes were written.
	StageCurrentWritten
	// StageCurrentSynced means the staging CURRENT file Sync succeeded.
	StageCurrentSynced
	// StageCurrentClosed means the staging CURRENT file Close succeeded.
	StageCurrentClosed
	// StageCurrentPublished means atomic no-replace publication succeeded.
	StageCurrentPublished
	// StageComplete means final directory Sync succeeded.
	StageComplete
)

// Effect identifies an attempted boundary. Receipt retains the first failed
// boundary even when the publisher later closes an opened file.
type Effect uint8

const (
	// EffectNone indicates that no effect boundary has been attempted.
	EffectNone Effect = iota
	// EffectCheckReservedName is one exact Lstat admission check.
	EffectCheckReservedName
	// EffectCreateManifest is exclusive creation of MANIFEST-000001.
	EffectCreateManifest
	// EffectWriteManifest is its exact positioned write.
	EffectWriteManifest
	// EffectSyncManifest is its file sync.
	EffectSyncManifest
	// EffectCloseManifest is its close.
	EffectCloseManifest
	// EffectCreateWAL is exclusive creation of 000002.log.
	EffectCreateWAL
	// EffectSyncWAL is the empty WAL file sync.
	EffectSyncWAL
	// EffectCloseWAL is the WAL close.
	EffectCloseWAL
	// EffectSyncInitialNamespace is the directory sync before CURRENT work.
	EffectSyncInitialNamespace
	// EffectCreateCurrentTemp is exclusive creation of the .dbtmp staging file.
	EffectCreateCurrentTemp
	// EffectWriteCurrent is the exact positioned CURRENT write.
	EffectWriteCurrent
	// EffectSyncCurrent is the staging file sync.
	EffectSyncCurrent
	// EffectCloseCurrent is the staging file close.
	EffectCloseCurrent
	// EffectPublishCurrent is atomic no-replace publication of CURRENT.
	EffectPublishCurrent
	// EffectSyncPublishedNamespace is the final directory sync.
	EffectSyncPublishedNamespace
)

// Receipt reports confirmed progress and uncertainty from the first failed
// effect boundary. CurrentMayBeVisible becomes true before the atomic publish
// call, because an adapter may report an error after the rename took effect.
type Receipt struct {
	Stage               Stage
	LastEffect          Effect
	FailureEffect       Effect
	CurrentMayBeVisible bool
}

// ReservedNameError identifies a bootstrap basename that already exists.
type ReservedNameError struct{ Name string }

type phase struct {
	effect Effect
	stage  Stage
}

type filePhases struct {
	create phase
	write  phase
	sync   phase
	close  phase
}

func (err *ReservedNameError) Error() string        { return fmt.Sprintf("%s: %s", ErrNameReserved, err.Name) }
func (err *ReservedNameError) Is(target error) bool { return target == ErrNameReserved }

// Publish composes the canonical initial plan, confirms every reserved name
// is absent before the first create, then syncs manifest and empty WAL before
// publishing CURRENT via the caller's atomic no-replace operation.
func Publish(directory Directory, maxManifestRecordBytes int, maxFieldBytes uint32) (Receipt, error) {
	receipt := Receipt{}
	if absent(directory) {
		return receipt, ErrNilDirectory
	}
	plan, err := storageleveldbbootstrapplan.Compose(maxManifestRecordBytes, maxFieldBytes)
	if err != nil {
		return receipt, err
	}
	reserved := []string{plan.CurrentName, plan.ManifestName, plan.WALName, CurrentTempName}
	for _, name := range reserved {
		receipt.LastEffect = EffectCheckReservedName
		info, err := directory.Lstat(name)
		if err != nil {
			if errors.Is(err, fs.ErrNotExist) {
				continue
			}
			receipt.fail(EffectCheckReservedName)
			return receipt, err
		}
		if absent(info) {
			receipt.fail(EffectCheckReservedName)
			return receipt, ErrNilFileInfo
		}
		receipt.fail(EffectCheckReservedName)
		return receipt, &ReservedNameError{Name: name}
	}

	manifestPhases := filePhases{
		create: phase{EffectCreateManifest, StageManifestCreated},
		write:  phase{EffectWriteManifest, StageManifestWritten},
		sync:   phase{EffectSyncManifest, StageManifestSynced},
		close:  phase{EffectCloseManifest, StageManifestClosed},
	}
	if err := publishFile(directory, &receipt, plan.ManifestName, plan.Manifest, true, 0644, manifestPhases); err != nil {
		return receipt, err
	}
	walPhases := filePhases{
		create: phase{EffectCreateWAL, StageWALCreated},
		sync:   phase{EffectSyncWAL, StageWALSynced},
		close:  phase{EffectCloseWAL, StageWALClosed},
	}
	if err := publishFile(directory, &receipt, plan.WALName, nil, false, 0644, walPhases); err != nil {
		return receipt, err
	}
	receipt.LastEffect = EffectSyncInitialNamespace
	if err := directory.Sync(); err != nil {
		receipt.fail(EffectSyncInitialNamespace)
		return receipt, err
	}
	receipt.Stage = StageInitialNamespaceSynced

	currentPhases := filePhases{
		create: phase{EffectCreateCurrentTemp, StageCurrentTempCreated},
		write:  phase{EffectWriteCurrent, StageCurrentWritten},
		sync:   phase{EffectSyncCurrent, StageCurrentSynced},
		close:  phase{EffectCloseCurrent, StageCurrentClosed},
	}
	if err := publishFile(directory, &receipt, CurrentTempName, plan.Current, true, 0644, currentPhases); err != nil {
		return receipt, err
	}
	receipt.LastEffect = EffectPublishCurrent
	receipt.CurrentMayBeVisible = true
	if err := directory.PublishNoReplace(CurrentTempName, plan.CurrentName); err != nil {
		receipt.fail(EffectPublishCurrent)
		return receipt, err
	}
	receipt.Stage = StageCurrentPublished
	receipt.LastEffect = EffectSyncPublishedNamespace
	if err := directory.Sync(); err != nil {
		receipt.fail(EffectSyncPublishedNamespace)
		return receipt, err
	}
	receipt.Stage = StageComplete
	return receipt, nil
}

func publishFile(directory Directory, receipt *Receipt, name string, data []byte, writeData bool, mode fs.FileMode, phases filePhases) error {
	file, err := create(directory, receipt, name, mode, phases.create, phases.close)
	if err != nil {
		return err
	}
	if writeData {
		err = write(file, receipt, data, phases.write)
	}
	if err == nil {
		err = syncFile(file, receipt, phases.sync)
	}
	return closePreserving(file, receipt, err, phases.close)
}

func create(directory Directory, receipt *Receipt, name string, mode fs.FileMode, createPhase, closePhase phase) (File, error) {
	receipt.LastEffect = createPhase.effect
	file, err := directory.CreateExclusive(name, mode)
	if err != nil {
		receipt.fail(createPhase.effect)
		if !absent(file) {
			receipt.LastEffect = closePhase.effect
			_ = file.Close()
		}
		return nil, err
	}
	if absent(file) {
		receipt.fail(createPhase.effect)
		return nil, ErrNilFile
	}
	receipt.Stage = createPhase.stage
	return file, nil
}

func write(file File, receipt *Receipt, data []byte, currentPhase phase) error {
	receipt.LastEffect = currentPhase.effect
	if err := storageexactwriteat.Write(file, data, 0); err != nil {
		receipt.fail(currentPhase.effect)
		return err
	}
	receipt.Stage = currentPhase.stage
	return nil
}

func syncFile(file File, receipt *Receipt, currentPhase phase) error {
	receipt.LastEffect = currentPhase.effect
	if err := file.Sync(); err != nil {
		receipt.fail(currentPhase.effect)
		return err
	}
	receipt.Stage = currentPhase.stage
	return nil
}

func closePreserving(file File, receipt *Receipt, first error, currentPhase phase) error {
	receipt.LastEffect = currentPhase.effect
	err := file.Close()
	if err == nil {
		if first == nil {
			receipt.Stage = currentPhase.stage
		}
	} else {
		receipt.fail(currentPhase.effect)
	}
	if first != nil {
		return first
	}
	return err
}

func (receipt *Receipt) fail(effect Effect) {
	if receipt.FailureEffect == EffectNone {
		receipt.FailureEffect = effect
	}
}

func absent(value any) bool {
	if value == nil {
		return true
	}
	reflected := reflect.ValueOf(value)
	return (reflected.Kind() == reflect.Ptr || reflected.Kind() == reflect.Interface) && reflected.IsNil()
}
