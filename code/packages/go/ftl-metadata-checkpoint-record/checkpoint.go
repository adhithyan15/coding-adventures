// Package ftlmetadatacheckpointrecord encodes portable FTL recovery checkpoints.
package ftlmetadatacheckpointrecord

import (
	"encoding/binary"
	"errors"
	"hash/crc32"

	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
)

const (
	HeaderSize       = 12
	ChecksumSize     = 4
	OwnerSize        = 18
	MaxLogicalPages  = 64
	MaxPhysicalPages = 128
	MaxFrameSize     = HeaderSize + ftlmappingrecord.FrameSize + MaxLogicalPages*OwnerSize + ChecksumSize
)

var (
	ErrLength           = errors.New("metadata checkpoint: invalid frame length")
	ErrMagic            = errors.New("metadata checkpoint: invalid magic")
	ErrVersion          = errors.New("metadata checkpoint: unsupported version")
	ErrFlags            = errors.New("metadata checkpoint: invalid flags")
	ErrReserved         = errors.New("metadata checkpoint: reserved bytes must be zero")
	ErrChecksum         = errors.New("metadata checkpoint: checksum mismatch")
	ErrLast             = errors.New("metadata checkpoint: invalid last observation")
	ErrOwnerConsistency = errors.New("metadata checkpoint: last record conflicts with checkpoint owners")
)

var castagnoli = crc32.MakeTable(crc32.Castagnoli)

// Record stores geometry, the exact final committed mixed record, and its
// detached current mapping-owner set.
type Record struct {
	LogicalPages, PhysicalPages int64
	Last                        ftlmetadatarecordslot.Observation
	HasLast                     bool
	Owners                      []ftlmappingreplayowners.Owner
}

// Encode returns a canonical FTLC frame. Refusals return a nil byte slice.
func Encode(record Record) ([]byte, error) {
	if _, err := ftlpagemap.New(record.LogicalPages, record.PhysicalPages); err != nil {
		return nil, err
	}
	var lastFrame [ftlmappingrecord.FrameSize]byte
	var sequence uint64
	if record.HasLast {
		var err error
		lastFrame, sequence, err = observationFrame(record.Last)
		if err != nil {
			return nil, err
		}
	} else if !zeroObservation(record.Last) {
		return nil, ErrLast
	}
	owners, err := ftlmappingreplayowners.ReplayMappingSuffix(record.LogicalPages, record.PhysicalPages, sequence, record.Owners, nil)
	if err != nil {
		return nil, err
	}
	if err := validateLastOwners(record.Last, record.HasLast, owners, record.LogicalPages, record.PhysicalPages); err != nil {
		return nil, err
	}

	length := HeaderSize + OwnerSize*len(owners) + ChecksumSize
	if record.HasLast {
		length += ftlmappingrecord.FrameSize
	}
	frame := make([]byte, length)
	copy(frame[:4], "FTLC")
	frame[4] = 1
	if record.HasLast {
		frame[5] = 1
		copy(frame[HeaderSize:HeaderSize+ftlmappingrecord.FrameSize], lastFrame[:])
	}
	frame[6] = byte(record.LogicalPages)
	frame[7] = byte(record.PhysicalPages)
	frame[8] = byte(len(owners))
	at := HeaderSize
	if record.HasLast {
		at += ftlmappingrecord.FrameSize
	}
	for _, owner := range owners {
		frame[at] = byte(owner.Logical)
		frame[at+1] = byte(owner.Physical)
		binary.LittleEndian.PutUint64(frame[at+2:at+10], owner.PublicationSequence)
		binary.LittleEndian.PutUint64(frame[at+10:at+18], owner.CompletedErases)
		at += OwnerSize
	}
	binary.LittleEndian.PutUint32(frame[at:at+ChecksumSize], crc32.Checksum(frame[:at], castagnoli))
	return frame, nil
}

// DeclaredLength validates only the fixed header and returns its bounded
// declared width. Bytes after HeaderSize are ignored.
func DeclaredLength(prefix []byte) (int64, error) {
	_, length, err := parseHeader(prefix)
	if err != nil {
		return 0, err
	}
	return length, nil
}

func parseHeader(prefix []byte) (bool, int64, error) {
	if len(prefix) < HeaderSize {
		return false, 0, ErrLength
	}
	if string(prefix[:4]) != "FTLC" {
		return false, 0, ErrMagic
	}
	if prefix[4] != 1 {
		return false, 0, ErrVersion
	}
	if prefix[5]&^byte(1) != 0 {
		return false, 0, ErrFlags
	}
	if prefix[9] != 0 || prefix[10] != 0 || prefix[11] != 0 {
		return false, 0, ErrReserved
	}
	hasLast := prefix[5]&1 != 0
	declared := int64(HeaderSize + ChecksumSize + int(prefix[8])*OwnerSize)
	if hasLast {
		declared += ftlmappingrecord.FrameSize
	}
	if declared > MaxFrameSize {
		return false, 0, ErrLength
	}
	return hasLast, declared, nil
}

// Decode preserves its full-frame length check before parsing any header fields,
// then validates checksum and record fields. Refusals return the zero Record.
func Decode(frame []byte) (Record, error) {
	if len(frame) < HeaderSize+ChecksumSize || len(frame) > MaxFrameSize {
		return Record{}, ErrLength
	}
	hasLast, expected, err := parseHeader(frame[:HeaderSize])
	if err != nil {
		return Record{}, err
	}
	if int64(len(frame)) != expected {
		return Record{}, ErrLength
	}
	checksumAt := len(frame) - ChecksumSize
	if binary.LittleEndian.Uint32(frame[checksumAt:]) != crc32.Checksum(frame[:checksumAt], castagnoli) {
		return Record{}, ErrChecksum
	}

	logicalPages, physicalPages := int64(frame[6]), int64(frame[7])
	if _, err := ftlpagemap.New(logicalPages, physicalPages); err != nil {
		return Record{}, err
	}
	result := Record{LogicalPages: logicalPages, PhysicalPages: physicalPages, HasLast: hasLast}
	sequence := uint64(0)
	at := HeaderSize
	if hasLast {
		var err error
		result.Last, sequence, err = decodeObservation(frame[at : at+ftlmappingrecord.FrameSize])
		if err != nil {
			return Record{}, err
		}
		at += ftlmappingrecord.FrameSize
	}
	count := int(frame[8])
	result.Owners = make([]ftlmappingreplayowners.Owner, count)
	for i := range result.Owners {
		result.Owners[i] = ftlmappingreplayowners.Owner{
			Logical: int64(frame[at]), Physical: int64(frame[at+1]),
			PublicationSequence: binary.LittleEndian.Uint64(frame[at+2 : at+10]),
			CompletedErases:     binary.LittleEndian.Uint64(frame[at+10 : at+18]),
		}
		at += OwnerSize
	}
	owners, err := ftlmappingreplayowners.ReplayMappingSuffix(logicalPages, physicalPages, sequence, result.Owners, nil)
	if err != nil {
		return Record{}, err
	}
	if err := validateLastOwners(result.Last, hasLast, owners, logicalPages, physicalPages); err != nil {
		return Record{}, err
	}
	result.Owners = owners
	return result, nil
}

func decodeObservation(frame []byte) (ftlmetadatarecordslot.Observation, uint64, error) {
	// Decode calls this with the fixed-width embedded frame after the outer
	// length check, so the lower codec owns every reachable inner refusal.
	observation := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed}
	switch string(frame[:4]) {
	case "FTLM":
		mapping, err := ftlmappingrecord.Decode(frame)
		if err != nil {
			return ftlmetadatarecordslot.Observation{}, 0, err
		}
		observation.Family = ftlmetadatarecordslot.Mapping
		observation.Mapping = mapping
		return observation, mapping.Sequence, nil
	case "FTLE":
		intent, err := ftleraseintentrecord.Decode(frame)
		if err != nil {
			return ftlmetadatarecordslot.Observation{}, 0, err
		}
		observation.Family = ftlmetadatarecordslot.EraseIntent
		observation.EraseIntent = intent
		return observation, intent.Sequence, nil
	default:
		return ftlmetadatarecordslot.Observation{}, 0, ftlmetadatarecordslot.ErrUnknownFamily
	}
}

func observationFrame(observation ftlmetadatarecordslot.Observation) ([ftlmappingrecord.FrameSize]byte, uint64, error) {
	cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(observation)
	if err != nil {
		return [ftlmappingrecord.FrameSize]byte{}, 0, err
	}
	sequence, ok := cursor.LastSequence()
	if !ok {
		return [ftlmappingrecord.FrameSize]byte{}, 0, ErrLast
	}
	var frame [ftlmappingrecord.FrameSize]byte
	switch observation.Family {
	case ftlmetadatarecordslot.Mapping:
		frame, err = ftlmappingrecord.Encode(observation.Mapping)
	case ftlmetadatarecordslot.EraseIntent:
		frame, err = ftleraseintentrecord.Encode(observation.EraseIntent)
	default:
		return [ftlmappingrecord.FrameSize]byte{}, 0, ErrLast
	}
	if err != nil {
		return [ftlmappingrecord.FrameSize]byte{}, 0, err
	}
	return frame, sequence, nil
}

func validateLastOwners(last ftlmetadatarecordslot.Observation, hasLast bool, owners []ftlmappingreplayowners.Owner, logicalPages, physicalPages int64) error {
	if !hasLast {
		return nil
	}
	sequence := uint64(0)
	switch last.Family {
	case ftlmetadatarecordslot.Mapping:
		sequence = last.Mapping.Sequence
		if last.Mapping.Logical < 0 || last.Mapping.Logical >= logicalPages {
			return ftlpagemap.ErrInvalidLogicalPage
		}
		if last.Mapping.Physical < 0 || last.Mapping.Physical >= physicalPages {
			return ftlpagemap.ErrInvalidPhysicalPage
		}
		if last.Mapping.Kind == ftlmappingrecord.Publish {
			for _, owner := range owners {
				if owner.Logical == last.Mapping.Logical {
					if owner.Physical != last.Mapping.Physical || owner.PublicationSequence != sequence || owner.CompletedErases != last.Mapping.CompletedErases {
						return ErrOwnerConsistency
					}
					return nil
				}
			}
			return ErrOwnerConsistency
		}
		for _, owner := range owners {
			if owner.Logical == last.Mapping.Logical || owner.Physical == last.Mapping.Physical || owner.PublicationSequence == sequence {
				return ErrOwnerConsistency
			}
		}
		return nil
	case ftlmetadatarecordslot.EraseIntent:
		sequence = last.EraseIntent.Sequence
	default:
		return ErrLast
	}
	for _, owner := range owners {
		if owner.PublicationSequence == sequence {
			return ErrOwnerConsistency
		}
	}
	return nil
}

func zeroObservation(observation ftlmetadatarecordslot.Observation) bool {
	return observation.State == 0 && observation.Family == 0 && observation.Mapping == (ftlmappingrecord.Record{}) &&
		observation.EraseIntent.Sequence == 0 && observation.EraseIntent.Block == 0 && observation.EraseIntent.CompletedErases == 0 && observation.EraseIntent.Stale == nil
}
