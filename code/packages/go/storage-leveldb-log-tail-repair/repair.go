// Package storageleveldblogtailrepair applies an admitted physical tail
// truncation and its required durability sync to one stable caller-owned file.
package storageleveldblogtailrepair

import (
	"errors"
	"reflect"
)

var (
	// ErrNilDevice reports a missing or typed-nil repair device.
	ErrNilDevice = errors.New("LevelDB log tail repair: nil device")
	// ErrInvalidExtent reports a file size or admitted end outside [0, size].
	ErrInvalidExtent = errors.New("LevelDB log tail repair: invalid extent")
)

// Device supplies only the physical effects performed after replay has
// admitted an end. The caller owns its lifetime and serializes access.
type Device interface {
	Truncate(size int64) error
	Sync() error
}

// Stage records the furthest repair effect reached or attempted.
type Stage uint8

const (
	// StageNoEffects means preflight refused before Truncate or Sync.
	StageNoEffects Stage = iota
	// StageTruncateAttempted means Truncate was called and returned an error;
	// whether it changed the file is unknown.
	StageTruncateAttempted
	// StageSyncUncertain means Sync was called and returned an error after any
	// required truncate; durability is unknown.
	StageSyncUncertain
	// StageReady means any required shrink and the required Sync succeeded.
	StageReady
)

// Receipt describes the admitted end and physical repair progress. AppendEnd
// is set after input validation, even if a later effect refuses. Truncated is
// true only when this call's Truncate returned success.
type Receipt struct {
	Stage     Stage
	AppendEnd int64
	Truncated bool
}

// Repair truncates an admitted tail only when admittedEnd is below fileSize,
// then requires exactly one successful Sync even when no truncate was needed.
// It never reads, closes, replaces, or retries the device. Effect errors are
// returned unchanged. Callers must supply a stable exclusive file view and
// decide whether to publish their recovered value only after StageReady.
func Repair(device Device, fileSize, admittedEnd int64) (Receipt, error) {
	if isNilDevice(device) {
		return Receipt{Stage: StageNoEffects}, ErrNilDevice
	}
	if fileSize < 0 || admittedEnd < 0 || admittedEnd > fileSize {
		return Receipt{Stage: StageNoEffects}, ErrInvalidExtent
	}

	receipt := Receipt{Stage: StageNoEffects, AppendEnd: admittedEnd}
	if admittedEnd < fileSize {
		receipt.Stage = StageTruncateAttempted
		if err := device.Truncate(admittedEnd); err != nil {
			return receipt, err
		}
		receipt.Truncated = true
	}

	receipt.Stage = StageSyncUncertain
	if err := device.Sync(); err != nil {
		return receipt, err
	}
	receipt.Stage = StageReady
	return receipt, nil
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
