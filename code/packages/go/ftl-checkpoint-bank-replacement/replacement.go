// Package ftlcheckpointbankreplacement prepares the next quiet checkpoint bank.
package ftlcheckpointbankreplacement

import (
	"errors"

	ftlcheckpointbankmount "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-mount"
	ftlcheckpointcapturedmount "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-captured-mount"
	ftleraseintentselector "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-selector"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatadevice "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-device"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlterminalowner "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-terminal-owner"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

var (
	ErrMountedGeometry     = errors.New("checkpoint replacement: mounted geometry does not match capture")
	ErrMountedAuthority    = errors.New("checkpoint replacement: invalid mounted authority")
	ErrGenerationExhausted = errors.New("checkpoint replacement: bank generation exhausted")
)

// Replacement identifies the alternate bank and exact snapshot to publish.
type Replacement struct {
	Target     ftlcheckpointlayout.Bank
	Generation uint64
	Snapshot   ftlcheckpointrecord.Record
}

// Successor binds a quiet replacement to the predecessor selected from the
// same captured physical image.
type Successor struct {
	Replacement
	Area                  ftlcheckpointlayout.Layout
	PredecessorGeneration uint64
	PredecessorLeadErases uint64
}

// PrepareCapturedSuccessor mounts the predecessor from media, applies the
// existing quiet preparation rules, and records the selected bank's actual
// leading-block erase count. The caller keeps media stable for the duration.
func PrepareCapturedSuccessor(
	media ftlnandrelocation.MediaObservation,
	metadata ftlmetadatalayout.Layout,
	profile nandinservicereadfaults.Profile,
	bankA, bankB []int64,
) (Successor, error) {
	var zero Successor

	captured, err := ftlcheckpointcapturedmount.Mount(media, metadata, profile, bankA, bankB)
	if err != nil {
		return zero, err
	}
	replacement, err := Prepare(captured.Mounted.State, media, metadata, profile)
	if err != nil {
		return zero, err
	}
	selectedBank := ftlcheckpointlayout.Bank(captured.Mounted.Authority.Bank)
	reservation, err := captured.Area.Reserve(selectedBank, int64(captured.Mounted.Authority.CheckpointLength), 0)
	if err != nil {
		return zero, err
	}
	leadingBlock := reservation.Fragments[0].Block
	return Successor{
		Replacement:           replacement,
		Area:                  captured.Area,
		PredecessorGeneration: captured.Mounted.Authority.Generation,
		PredecessorLeadErases: media.Blocks[int(leadingBlock)].CompletedErases,
	}, nil
}

// Prepare validates that the mounted snapshot has no erase authority that
// still needs the metadata suffix, then prepares the next generation in the
// opposite bank. It performs no I/O and leaves all inputs unchanged.
func Prepare(
	mounted ftlcheckpointbankmount.State,
	media ftlnandrelocation.MediaObservation,
	metadata ftlmetadatalayout.Layout,
	profile nandinservicereadfaults.Profile,
) (Replacement, error) {
	var zero Replacement
	image, err := ftlterminalowner.QualifyImage(media, metadata, profile, mounted.Owners)
	if err != nil {
		return zero, err
	}
	physicalPages := int64(len(media.Blocks)) * media.PagesPerBlock
	if mounted.LogicalPages != media.LogicalPages || mounted.PhysicalPages != physicalPages {
		return zero, ErrMountedGeometry
	}
	for _, owner := range image.Owners() {
		if owner.Kind == ftlterminalowner.UnreadableOwner {
			return zero, ftlmetadatadevice.UnsettledOwnerError{Logical: owner.Owner.Logical}
		}
	}
	if mounted.Authority.Bank > 1 || mounted.Authority.Generation == 0 {
		return zero, ErrMountedAuthority
	}
	_, reserved, err := metadata.BlockFence()
	if err != nil {
		return zero, err
	}
	for _, block := range media.Blocks {
		if block.IncompleteErase {
			return zero, ftlmetadatadevice.ErrCheckpointUnsettledErase
		}
	}
	if mounted.HasLast && mounted.Last.Family == ftlmetadatarecordslot.EraseIntent && mounted.Last.EraseIntent.Sequence == mounted.Authority.MixedSequence {
		if err := checkIntent(mounted.Last.EraseIntent, media, reserved); err != nil {
			return zero, err
		}
	}
	for _, retained := range mounted.SuffixIntents {
		if err := checkIntent(retained, media, reserved); err != nil {
			return zero, err
		}
	}
	if mounted.Authority.Generation == ^uint64(0) {
		return zero, ErrGenerationExhausted
	}

	bank := ftlcheckpointlayout.BankA
	if mounted.Authority.Bank == uint8(ftlcheckpointlayout.BankA) {
		bank = ftlcheckpointlayout.BankB
	}
	snapshot := ftlcheckpointrecord.Record{
		LogicalPages:  mounted.LogicalPages,
		PhysicalPages: mounted.PhysicalPages,
		HasLast:       mounted.HasLast,
		Last:          cloneLast(mounted.Last),
		Owners:        append([]ftlmappingreplayowners.Owner(nil), mounted.Owners...),
	}
	if _, err := ftlcheckpointrecord.Encode(snapshot); err != nil {
		return zero, err
	}
	return Replacement{Target: bank, Generation: mounted.Authority.Generation + 1, Snapshot: snapshot}, nil
}

func checkIntent(intent ftleraseroleevidence.RetainedIntent, media ftlnandrelocation.MediaObservation, reserved []bool) error {
	if intent.Block < 0 || intent.Block >= int64(len(media.Blocks)) || reserved[int(intent.Block)] {
		return ftleraseintentselector.ErrInvalidTarget
	}
	completed := media.Blocks[int(intent.Block)].CompletedErases
	if intent.CompletedErases > completed {
		return ftleraseintentselector.ErrFutureIntentGeneration
	}
	if intent.CompletedErases == completed {
		return ftlmetadatadevice.ErrCheckpointUnsettledErase
	}
	return nil
}

func cloneLast(observation ftlmetadatarecordslot.Observation) ftlmetadatarecordslot.Observation {
	if observation.Family == ftlmetadatarecordslot.EraseIntent {
		observation.EraseIntent.Stale = append([]bool(nil), observation.EraseIntent.Stale...)
	}
	return observation
}
