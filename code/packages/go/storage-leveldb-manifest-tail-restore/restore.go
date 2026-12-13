// Package storageleveldbmanifesttailrestore composes checked VersionEdit
// recovery with a durable repair of an incomplete physical manifest tail.
package storageleveldbmanifesttailrestore

import (
	"io"
	"reflect"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"
	storageleveldblogtailrepair "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-tail-repair"
	storageleveldbversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-recovery"
)

// Device is one stable caller-owned file view that supports manifest replay
// and the physical truncate-and-sync effects applied after replay.
type Device interface {
	io.ReaderAt
	storageleveldblogtailrepair.Device
}

// Restore replays one stable captured manifest extent, requires clean semantic
// recovery, then repairs and syncs its admitted physical end. The descriptor
// remains owned by the caller. No snapshot is returned unless both recovery
// and the durability barrier succeed. Lower errors are returned unchanged.
func Restore(device Device, fileSize int64, comparatorName string, limits storageleveldbheldversionrecovery.Limits) (storageleveldbversionrecovery.Snapshot, storageleveldblogtailrepair.Receipt, error) {
	if isNilDevice(device) {
		return storageleveldbversionrecovery.Snapshot{}, storageleveldblogtailrepair.Receipt{Stage: storageleveldblogtailrepair.StageNoEffects}, storageexactreadat.ErrNilReader
	}

	snapshot, admittedEnd, err := storageleveldbheldversionrecovery.RecoverView(device, fileSize, comparatorName, limits)
	if err != nil {
		return storageleveldbversionrecovery.Snapshot{}, storageleveldblogtailrepair.Receipt{Stage: storageleveldblogtailrepair.StageNoEffects}, err
	}
	receipt, err := storageleveldblogtailrepair.Repair(device, fileSize, admittedEnd)
	if err != nil {
		return storageleveldbversionrecovery.Snapshot{}, receipt, err
	}
	return snapshot, receipt, nil
}

func isNilDevice(device Device) bool {
	if device == nil {
		return true
	}
	value := reflect.ValueOf(device)
	switch value.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return value.IsNil()
	default:
		return false
	}
}
