// Package ftlmetadatareplayorder admits committed mapping and erase-intent
// records through typed observations or validated canonical frames. Applying
// accepted records to media ownership is handled by later transitions.
package ftlmetadatareplayorder

import (
	"encoding/binary"
	"errors"

	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
)

const canonicalFrameSize = 52

// OutcomeKind distinguishes advancing the stream from an exact retry.
type OutcomeKind uint8

const (
	// Accepted advances by exactly one sequence.
	Accepted OutcomeKind = iota + 1
	// Duplicate is an exact retry of the last canonical frame.
	Duplicate
)

// Outcome is zero on refusal and names one successful admission otherwise.
type Outcome struct {
	Kind OutcomeKind
}

// Cursor is an immutable value containing the last accepted sequence and its
// complete canonical frame. The zero value represents an empty stream.
type Cursor struct {
	sequence uint64
	frame    [canonicalFrameSize]byte
	hasLast  bool
}

// LastSequence returns the most recently accepted nonzero sequence, if any.
func (cursor Cursor) LastSequence() (uint64, bool) {
	return cursor.sequence, cursor.hasLast
}

// NextSequence returns the next mixed metadata rank without wrapping.
func (cursor Cursor) NextSequence() (uint64, error) {
	if !cursor.hasLast {
		return 1, nil
	}
	if cursor.sequence == ^uint64(0) {
		return 0, ErrSequenceExhausted
	}
	return cursor.sequence + 1, nil
}

// RestoreCheckpoint restores the last committed observation retained by a
// metadata checkpoint. The caller uses the zero Cursor directly when no last
// record exists. A supplied observation passes through the same codec
// validation and canonical frame construction as Admit, so the returned value
// retains exact duplicate identity without retaining caller-owned fields.
func RestoreCheckpoint(last ftlmetadatarecordslot.Observation) (Cursor, error) {
	frame, sequence, err := canonicalFrame(last)
	if err != nil {
		return Cursor{}, err
	}
	return restoreFrame(frame, sequence), nil
}

// RestoreValidatedFrame restores a fixed-width frame already validated by its
// family codec and known to come from a committed slot. This layer retains its
// exact bytes and rank. Family validity and committed provenance are caller
// preconditions. Rank zero returns a zero cursor and ErrShape.
func RestoreValidatedFrame(frame [canonicalFrameSize]byte) (Cursor, error) {
	sequence := binary.LittleEndian.Uint64(frame[8:16])
	if sequence == 0 {
		return Cursor{}, ErrShape
	}
	return restoreFrame(frame, sequence), nil
}

func restoreFrame(frame [canonicalFrameSize]byte, sequence uint64) Cursor {
	return Cursor{sequence: sequence, frame: frame, hasLast: true}
}

var (
	// ErrShape reports a slot that is not a well-shaped committed record.
	ErrShape = errors.New("metadata replay order: invalid committed slot shape")
	// ErrConflict reports a different canonical frame at the current sequence.
	ErrConflict = errors.New("metadata replay order: record conflicts at current sequence")
	// ErrOlder reports a valid frame behind the cursor.
	ErrOlder = errors.New("metadata replay order: record is older than cursor")
	// ErrGap reports a valid frame that skips the next required sequence.
	ErrGap = errors.New("metadata replay order: record skips the next sequence")
	// ErrSequenceExhausted reports that no successor can be represented.
	ErrSequenceExhausted = errors.New("metadata replay order: sequence exhausted")
)

// Admit validates an observed slot, encodes the selected record canonically,
// then checks its rank against the cursor. Refusals preserve cursor and return
// a zero outcome. Codec validation errors are returned unchanged.
func Admit(cursor Cursor, observation ftlmetadatarecordslot.Observation) (Cursor, Outcome, error) {
	frame, sequence, err := canonicalFrame(observation)
	if err != nil {
		return cursor, Outcome{}, err
	}

	return admitCanonicalFrame(cursor, sequence, frame)
}

// AdmitValidatedFrame advances an immutable cursor using one exact canonical
// 52-byte frame supplied by a family codec. Committed provenance and family
// validity are caller preconditions. This layer checks mixed-rank progression
// and exact retry identity. Rank zero returns the input cursor, zero Outcome,
// and ErrShape.
func AdmitValidatedFrame(cursor Cursor, frame [canonicalFrameSize]byte) (Cursor, Outcome, error) {
	sequence := binary.LittleEndian.Uint64(frame[8:16])
	if sequence == 0 {
		return cursor, Outcome{}, ErrShape
	}
	return admitCanonicalFrame(cursor, sequence, frame)
}

func admitCanonicalFrame(cursor Cursor, sequence uint64, frame [canonicalFrameSize]byte) (Cursor, Outcome, error) {
	if !cursor.hasLast {
		if sequence != 1 {
			return cursor, Outcome{}, ErrGap
		}
		return Cursor{sequence: sequence, frame: frame, hasLast: true}, Outcome{Kind: Accepted}, nil
	}

	switch {
	case sequence == cursor.sequence:
		if frame == cursor.frame {
			return cursor, Outcome{Kind: Duplicate}, nil
		}
		return cursor, Outcome{}, ErrConflict
	case sequence < cursor.sequence:
		return cursor, Outcome{}, ErrOlder
	case cursor.sequence < ^uint64(0) && sequence == cursor.sequence+1:
		return Cursor{sequence: sequence, frame: frame, hasLast: true}, Outcome{Kind: Accepted}, nil
	default:
		return cursor, Outcome{}, ErrGap
	}
}

func canonicalFrame(observation ftlmetadatarecordslot.Observation) ([canonicalFrameSize]byte, uint64, error) {
	if observation.State != ftlmappingrecordpage.Committed {
		return [canonicalFrameSize]byte{}, 0, ErrShape
	}

	switch observation.Family {
	case ftlmetadatarecordslot.Mapping:
		if !zeroIntent(observation.EraseIntent) {
			return [canonicalFrameSize]byte{}, 0, ErrShape
		}
		frame, err := ftlmappingrecord.Encode(observation.Mapping)
		if err != nil {
			return [canonicalFrameSize]byte{}, 0, err
		}
		return frame, observation.Mapping.Sequence, nil
	case ftlmetadatarecordslot.EraseIntent:
		if observation.Mapping != (ftlmappingrecord.Record{}) {
			return [canonicalFrameSize]byte{}, 0, ErrShape
		}
		frame, err := ftleraseintentrecord.Encode(observation.EraseIntent)
		if err != nil {
			return [canonicalFrameSize]byte{}, 0, err
		}
		return frame, observation.EraseIntent.Sequence, nil
	default:
		return [canonicalFrameSize]byte{}, 0, ErrShape
	}
}

func zeroIntent(intent ftleraseroleevidence.RetainedIntent) bool {
	return intent.Sequence == 0 && intent.Block == 0 && intent.CompletedErases == 0 && intent.Stale == nil
}
