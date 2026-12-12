package ftlmetadatadevice

import (
	"errors"

	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

// ErrCheckpointUnsettledErase reports that a block still has an erase in
// progress or an intent for its current erase generation.
var ErrCheckpointUnsettledErase = errors.New("metadata device: erase authority is not quiet for checkpoint")

// CheckpointState contains current logical owners and the last unique mixed
// metadata observation needed to continue replay after a quiet checkpoint.
type CheckpointState struct {
	Owners  []ftlmappingreplayowners.Owner
	HasLast bool
	Last    ftlmetadatarecordslot.Observation
}

// CaptureQuietCheckpoint admits one stable raw image, then rejects current
// erase work that must remain in the durable metadata window.
func CaptureQuietCheckpoint(
	media ftlnandrelocation.MediaObservation,
	layout ftlmetadatalayout.Layout,
	profile nandinservicereadfaults.Profile,
) (CheckpointState, error) {
	prepared, owners, err := prepareCapturedRecovery(media, layout, profile)
	if err != nil {
		return CheckpointState{}, err
	}
	for blockIndex, block := range media.Blocks {
		if block.IncompleteErase {
			return CheckpointState{}, ErrCheckpointUnsettledErase
		}
		for _, accepted := range prepared.Window.Accepted {
			intent := accepted.Slot.EraseIntent
			if accepted.Slot.Family == ftlmetadatarecordslot.EraseIntent &&
				intent.Block == int64(blockIndex) && intent.CompletedErases == block.CompletedErases {
				return CheckpointState{}, ErrCheckpointUnsettledErase
			}
		}
	}

	state := CheckpointState{Owners: owners}
	if len(prepared.Window.Accepted) == 0 {
		return state, nil
	}
	last := prepared.Window.Accepted[len(prepared.Window.Accepted)-1].Slot
	if last.Family == ftlmetadatarecordslot.EraseIntent {
	}
	state.HasLast = true
	state.Last = last
	return state, nil
}
