// Package ftlmetadatarecordslot dispatches committed NAND metadata records.
package ftlmetadatarecordslot

import (
	"errors"

	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

// Family identifies which record, if any, a committed slot contains.
type Family uint8

const (
	// NoRecord indicates that the envelope is not committed.
	NoRecord Family = iota
	// Mapping identifies a decoded FTLM mapping record.
	Mapping
	// EraseIntent identifies a decoded FTLE erase-intent record.
	EraseIntent
)

// Observation contains the envelope state and at most one selected record.
// EraseIntent.Stale is detached from the input NAND page.
type Observation struct {
	State       ftlmappingrecordpage.SlotState
	Family      Family
	Mapping     ftlmappingrecord.Record
	EraseIntent ftleraseroleevidence.RetainedIntent
}

// ErrUnknownFamily reports a committed frame with neither supported magic.
var ErrUnknownFamily = errors.New("metadata record slot: unknown committed record family")

// EncodeEraseIntentSlot returns one canonical FTLE frame followed by its
// zero commit marker. Codec refusals preserve their identity and return zeros.
func EncodeEraseIntentSlot(intent ftleraseroleevidence.RetainedIntent) ([ftleraseintentrecord.FrameSize + 1]byte, error) {
	var slot [ftleraseintentrecord.FrameSize + 1]byte
	frame, err := ftleraseintentrecord.Encode(intent)
	if err != nil {
		return slot, err
	}
	copy(slot[:ftleraseintentrecord.FrameSize], frame[:])
	slot[ftleraseintentrecord.FrameSize] = 0
	return slot, nil
}

// Inspect classifies the physical envelope before dispatching a committed
// frame. Refusals return the exact zero Observation and preserve decoder errors.
func Inspect(page nandpageprogramcuts.PageState) (Observation, error) {
	frame, state, err := ftlmappingrecordpage.InspectEnvelope(page)
	if err != nil {
		return Observation{}, err
	}
	observation := Observation{State: state}
	if state != ftlmappingrecordpage.Committed {
		return observation, nil
	}

	switch string(frame[:4]) {
	case "FTLM":
		record, decodeErr := ftlmappingrecord.Decode(frame[:])
		if decodeErr != nil {
			return Observation{}, decodeErr
		}
		observation.Family = Mapping
		observation.Mapping = record
	case "FTLE":
		intent, decodeErr := ftleraseintentrecord.Decode(frame[:])
		if decodeErr != nil {
			return Observation{}, decodeErr
		}
		observation.Family = EraseIntent
		observation.EraseIntent = intent
	default:
		return Observation{}, ErrUnknownFamily
	}
	return observation, nil
}
