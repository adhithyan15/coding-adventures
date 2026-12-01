// Package ftlmetadatamixedcheckpoint selects and decodes the admitted FTLC
// checkpoint codec from its version byte.
package ftlmetadatamixedcheckpoint

import (
	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadataleadcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-lead-checkpoint-record"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
)

// Version identifies the selected FTLC frame version.
type Version uint8

const (
	Legacy     Version = 1
	LeadIntent Version = 2
)

// Checkpoint contains the selected typed record and its exact final mixed
// sequence. Only the field corresponding to Version is populated.
type Checkpoint struct {
	Version       Version
	Legacy        ftlmetadatacheckpointrecord.Record
	Lead          ftlmetadataleadcheckpointrecord.Record
	MixedSequence uint64
}

// DeclaredLength selects the lower codec using byte 4 when it is present.
// Every refusal and its precedence come from the selected codec.
func DeclaredLength(prefix []byte) (int64, error) {
	if len(prefix) > 4 && prefix[4] == byte(LeadIntent) {
		return ftlmetadataleadcheckpointrecord.DeclaredLength(prefix)
	}
	return ftlmetadatacheckpointrecord.DeclaredLength(prefix)
}

// Decode selects by byte 4 when present and returns the lower codec's exact
// refusal. The returned typed projection owns any decoded slices.
func Decode(frame []byte) (Checkpoint, error) {
	if len(frame) > 4 && frame[4] == byte(LeadIntent) {
		record, err := ftlmetadataleadcheckpointrecord.Decode(frame)
		if err != nil {
			return Checkpoint{}, err
		}
		return Checkpoint{
			Version:       LeadIntent,
			Lead:          record,
			MixedSequence: record.Last.Sequence,
		}, nil
	}

	record, err := ftlmetadatacheckpointrecord.Decode(frame)
	if err != nil {
		return Checkpoint{}, err
	}
	sequence := uint64(0)
	if record.HasLast {
		cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(record.Last)
		if err != nil {
			return Checkpoint{}, err
		}
		sequence, _ = cursor.LastSequence()
	}
	return Checkpoint{Version: Legacy, Legacy: record, MixedSequence: sequence}, nil
}
