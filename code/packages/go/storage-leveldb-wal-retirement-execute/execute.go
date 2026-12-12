// Package storageleveldbwalretirementexecute executes validated flush
// retirement and cold cleanup plans through distinct caller-owned boundaries.
package storageleveldbwalretirementexecute

import (
	"errors"
	"io/fs"
	"reflect"

	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalcoldcleanupplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-cold-cleanup-plan"
	storageleveldbwalretirementplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-retirement-plan"
)

// ErrNilEffects reports that a nonempty plan has no effect boundary.
var ErrNilEffects = errors.New("LevelDB WAL retirement execute: nil effects")

// Effects removes one exact WAL basename and acknowledges directory metadata
// with Sync. The caller owns this boundary and must serialize it with all
// same-name operations under the database lease. RemoveWAL must operate on a
// single basename in the held directory and return fs.ErrNotExist when the
// name is already absent.
type Effects interface {
	RemoveWAL(name string) error
	Sync() error
}

// ColdEffects removes one exact observed WAL basename classified by the cold
// cleanup planner. It is intentionally distinct from Effects so a positive-
// number-only flush adapter cannot satisfy this boundary; cold LevelDB cleanup
// can classify parsed zero-number names as obsolete. Wrapped fs.ErrNotExist
// means the exact name was already absent. The caller must hold the same
// database lease and serialize same-name operations for the pass.
type ColdEffects interface {
	RemoveObservedWAL(name string) error
	Sync() error
}

// Disposition records the direct result of one ordered WAL-removal callback.
type Disposition uint8

const (
	// DispositionRemoved means RemoveWAL returned nil; directory durability still awaits Sync.
	DispositionRemoved Disposition = iota + 1
	// DispositionAbsent means RemoveWAL returned an error matching fs.ErrNotExist.
	DispositionAbsent
	// DispositionUncertain means RemoveWAL returned another error and may have changed the name.
	DispositionUncertain
)

// Attempt pairs one exact captured identity with its removal result.
type Attempt struct {
	Log         storageleveldbwalcatalog.Log
	Disposition Disposition
}

// Stage describes the final acknowledged boundary. A sync-uncertain stage
// means all removal callbacks reported success or absence, but directory
// durability was not acknowledged.
type Stage uint8

const (
	// StageNoEffects means no removal or sync was attempted.
	StageNoEffects Stage = iota
	// StageRemovalsIncomplete means a non-absence removal error stopped the pass; earlier removals are not sync-acknowledged.
	StageRemovalsIncomplete
	// StageDirectorySyncUncertain means Sync was attempted but did not acknowledge success.
	StageDirectorySyncUncertain
	// StageDurable means all removals were handled and directory Sync succeeded.
	StageDurable
)

// Receipt contains an ordered detached attempt prefix. On removal refusal,
// the last attempt has DispositionUncertain and no later name is attempted.
// On StageDirectorySyncUncertain, each removal was reported removed or absent,
// but the complete set is not known durable. The returned error is always the
// exact first effect error.
type Receipt struct {
	Attempts []Attempt
	Stage    Stage
}

// Execute composes and validates input before invoking any effects. It removes
// each planned WAL in ascending order, treating wrapped fs.ErrNotExist as an
// observed absence. Any other removal error stops immediately and skips Sync.
// Every nonempty completed pass performs exactly one Sync, including a retry
// where all names were already absent. Empty plans return success without
// inspecting effects. The caller must use the same owner-attested input and
// hold one serialization lease across retries.
func Execute(input storageleveldbwalretirementplan.Input, effects Effects) (Receipt, error) {
	plan, err := storageleveldbwalretirementplan.Compose(input)
	if err != nil {
		return Receipt{}, err
	}
	if len(plan.Retire) == 0 {
		return Receipt{Stage: StageNoEffects}, nil
	}
	if isNil(effects) {
		return Receipt{}, ErrNilEffects
	}
	return executeRemovals(plan.Retire, effects.RemoveWAL, effects.Sync)
}

// ExecuteCold composes the successful cold-discovery name/counter projection
// internally before invoking any callbacks. It removes each exact obsolete
// spelling in the planner's deterministic order, including distinct aliases
// and parsed zero-number names. It has the same absent/error/sync receipts as
// Execute but creates no flush metadata claims or flush retirement ticket.
func ExecuteCold(input storageleveldbwalcoldcleanupplan.Input, effects ColdEffects) (Receipt, error) {
	plan, err := storageleveldbwalcoldcleanupplan.Compose(input)
	if err != nil {
		return Receipt{}, err
	}
	if len(plan.Obsolete) == 0 {
		return Receipt{Stage: StageNoEffects}, nil
	}
	if isNil(effects) {
		return Receipt{}, ErrNilEffects
	}
	return executeRemovals(plan.Obsolete, effects.RemoveObservedWAL, effects.Sync)
}

func executeRemovals(logs []storageleveldbwalcatalog.Log, remove func(string) error, sync func() error) (Receipt, error) {
	receipt := Receipt{Attempts: make([]Attempt, 0, len(logs)), Stage: StageRemovalsIncomplete}
	for _, log := range logs {
		attempt := Attempt{Log: log}
		err := remove(log.Name)
		switch {
		case err == nil:
			attempt.Disposition = DispositionRemoved
		case errors.Is(err, fs.ErrNotExist):
			attempt.Disposition = DispositionAbsent
		default:
			attempt.Disposition = DispositionUncertain
			receipt.Attempts = append(receipt.Attempts, attempt)
			return receipt, err
		}
		receipt.Attempts = append(receipt.Attempts, attempt)
	}

	receipt.Stage = StageDirectorySyncUncertain
	if err := sync(); err != nil {
		return receipt, err
	}
	receipt.Stage = StageDurable
	return receipt, nil
}

func isNil(value any) bool {
	if value == nil {
		return true
	}
	reflected := reflect.ValueOf(value)
	switch reflected.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return reflected.IsNil()
	default:
		return false
	}
}
