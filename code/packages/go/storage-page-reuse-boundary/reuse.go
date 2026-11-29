// Package storagepagereuseboundary joins durable checkpoint evidence to a
// retired page's lifecycle before later effects may clear its physical bytes.
package storagepagereuseboundary

import (
	"errors"

	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
)

// These errors distinguish reuse-boundary failures from the lifecycle and
// checkpoint record errors whose identity is preserved by Prepare.
var (
	ErrCheckpointResetting = errors.New("checkpoint is not ready for page reuse")
	ErrRetirementEpoch     = errors.New("ready checkpoint does not advance beyond retirement epoch")
	ErrRetirementRank      = errors.New("checkpoint previous WAL boundary precedes retirement commit")
)

// Prepare admits a retired page for reuse only after a valid Ready checkpoint
// has advanced past its retirement. On every refusal it returns the exact
// lifecycle or checkpoint error, or one of this package's boundary errors,
// paired with the zero lifecycle State.
func Prepare(current storagepagelifecycle.State, expectedGeneration uint64, checkpoint storagewalcheckpointrecord.Record) (storagepagelifecycle.State, error) {
	zero := storagepagelifecycle.State{}
	reusable, err := storagepagelifecycle.Apply(current, storagepagelifecycle.Command{
		Action:             storagepagelifecycle.MakeReusable,
		ExpectedGeneration: expectedGeneration,
	})
	if err != nil {
		return zero, err
	}

	if _, err := storagewalcheckpointrecord.Encode(checkpoint); err != nil {
		return zero, err
	}
	if checkpoint.Phase != storagewalcheckpointrecord.Ready {
		return zero, ErrCheckpointResetting
	}
	if checkpoint.Epoch <= current.Epoch {
		return zero, ErrRetirementEpoch
	}
	if checkpoint.Epoch == current.Epoch+1 && checkpoint.PreviousLSN < current.CommitLSN {
		return zero, ErrRetirementRank
	}
	return reusable, nil
}
