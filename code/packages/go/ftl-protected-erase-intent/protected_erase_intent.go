// Package ftlprotectederaseintent binds one selected durable erase intent to
// its observed interrupted target. Selecting records and applying media roles
// remain separate recovery transitions.
package ftlprotectederaseintent

import (
	"errors"

	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
)

// ErrIntentRequired reports an observation that is not a committed erase
// intent with an inactive mapping record at its zero value.
var ErrIntentRequired = errors.New("protected erase intent: committed erase-intent record required")

// ErrStaleMaskMismatch reports that the installed intent and the supplied
// successful capture disagree about at least one pre-erase page role.
var ErrStaleMaskMismatch = errors.New("protected erase intent: captured stale mask does not match installed intent")

// CheckCapturedIntent verifies that one committed installed erase intent still
// describes the caller's successful capture. It checks sequence, target block,
// and target generation before the mask shape and ordered stale bits.
func CheckCapturedIntent(
	record ftlmetadatarecordreader.Observation,
	capture ftleraseroleevidence.RetainedIntent,
) error {
	if !isSelectedEraseIntent(record.Slot) {
		return ErrIntentRequired
	}
	intent := record.Slot.EraseIntent
	if intent.Sequence != capture.Sequence {
		return ftleraseroleevidence.ErrIntentSequenceMismatch
	}
	if intent.Block != capture.Block {
		return ftleraseroleevidence.ErrIntentBlockMismatch
	}
	if intent.CompletedErases != capture.CompletedErases {
		return ftleraseroleevidence.ErrIntentGenerationMismatch
	}
	if len(intent.Stale) != len(capture.Stale) {
		return ftleraseroleevidence.ErrInvalidEvidenceShape
	}
	for page, stale := range intent.Stale {
		if stale != capture.Stale[page] {
			return ErrStaleMaskMismatch
		}
	}
	return nil
}

// Binding keeps metadata-page provenance distinct from the target block's
// physical erase generation and the sequence selected by stream recovery.
type Binding struct {
	MetadataBlock           int64
	MetadataPage            int64
	MetadataCompletedErases uint64
	TargetBlock             int64
	TargetCompletedErases   uint64
	Sequence                uint64
	Roles                   []ftlpagemap.PhysicalStatus
}

// Bind checks the selected protected observation's shape, then delegates
// target geometry, sequence, generation, prefix-marker and stale-mask checks
// to the existing role qualifier. Refusals return a zero binding and preserve
// the qualifier's exact error identity.
func Bind(
	geometry ftleraseroleevidence.Geometry,
	sequence uint64,
	record ftlmetadatarecordreader.Observation,
	target ftleraseroleevidence.BlockObservation,
) (Binding, error) {
	if !isSelectedEraseIntent(record.Slot) {
		return Binding{}, ErrIntentRequired
	}
	roles, err := ftleraseroleevidence.Qualify(geometry, sequence, record.Slot.EraseIntent, target)
	if err != nil {
		return Binding{}, err
	}
	return Binding{
		MetadataBlock:           record.Block,
		MetadataPage:            record.Page,
		MetadataCompletedErases: record.CompletedErases,
		TargetBlock:             target.Block,
		TargetCompletedErases:   target.CompletedErases,
		Sequence:                sequence,
		Roles:                   roles,
	}, nil
}

func isSelectedEraseIntent(slot ftlmetadatarecordslot.Observation) bool {
	return slot.State == ftlmappingrecordpage.Committed &&
		slot.Family == ftlmetadatarecordslot.EraseIntent &&
		slot.Mapping == (ftlmappingrecord.Record{})
}
