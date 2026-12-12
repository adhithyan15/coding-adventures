// Package ftlmetadataleadcheckpointrecord encodes version-two FTLC checkpoints
// whose final mixed record is a checkpoint-lead erase intent.
package ftlmetadataleadcheckpointrecord

import (
	"encoding/binary"
	"hash/crc32"

	ftlcheckpointleaderaseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-lead-erase-intent-record"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
)

const (
	ftlcVersion   = byte(2)
	minFrameSize  = ftlmetadatacheckpointrecord.HeaderSize + ftlcheckpointleaderaseintentrecord.FrameSize + ftlmetadatacheckpointrecord.ChecksumSize
	maxOwnerCount = ftlmetadatacheckpointrecord.MaxLogicalPages
)

var castagnoli = crc32.MakeTable(crc32.Castagnoli)

// Record stores geometry, the exact terminal FTLR frame, and its detached
// current mapping owners.
type Record struct {
	LogicalPages, PhysicalPages int64
	Last                        ftlcheckpointleaderaseintentrecord.Record
	Owners                      []ftlmappingreplayowners.Owner
}

// Encode returns the canonical version-two FTLC frame. Refusals return nil
// and preserve the exact lower error identity.
func Encode(record Record) ([]byte, error) {
	if _, err := ftlpagemap.New(record.LogicalPages, record.PhysicalPages); err != nil {
		return nil, err
	}
	lastFrame, err := ftlcheckpointleaderaseintentrecord.Encode(record.Last)
	if err != nil {
		return nil, err
	}
	owners, err := ftlmappingreplayowners.ReplayMappingSuffix(
		record.LogicalPages,
		record.PhysicalPages,
		record.Last.Sequence,
		record.Owners,
		nil,
	)
	if err != nil {
		return nil, err
	}
	if ownerAtWatermark(owners, record.Last.Sequence) {
		return nil, ftlmetadatacheckpointrecord.ErrOwnerConsistency
	}

	length := minFrameSize + ftlmetadatacheckpointrecord.OwnerSize*len(owners)
	frame := make([]byte, length)
	copy(frame[:4], "FTLC")
	frame[4] = ftlcVersion
	frame[5] = 1
	frame[6] = byte(record.LogicalPages)
	frame[7] = byte(record.PhysicalPages)
	frame[8] = byte(len(owners))
	copy(frame[ftlmetadatacheckpointrecord.HeaderSize:], lastFrame[:])

	at := ftlmetadatacheckpointrecord.HeaderSize + ftlcheckpointleaderaseintentrecord.FrameSize
	for _, owner := range owners {
		frame[at] = byte(owner.Logical)
		frame[at+1] = byte(owner.Physical)
		binary.LittleEndian.PutUint64(frame[at+2:at+10], owner.PublicationSequence)
		binary.LittleEndian.PutUint64(frame[at+10:at+18], owner.CompletedErases)
		at += ftlmetadatacheckpointrecord.OwnerSize
	}
	binary.LittleEndian.PutUint32(frame[at:], crc32.Checksum(frame[:at], castagnoli))
	return frame, nil
}

// DeclaredLength validates the fixed header and returns the bounded frame
// width. Bytes following the 12-byte header are ignored.
func DeclaredLength(prefix []byte) (int64, error) {
	count, err := parseHeader(prefix)
	if err != nil {
		return 0, err
	}
	return int64(minFrameSize + ftlmetadatacheckpointrecord.OwnerSize*count), nil
}

// Decode checks exact frame shape and outer CRC before admitting geometry,
// the terminal FTLR record, and the owner projection.
func Decode(frame []byte) (Record, error) {
	if len(frame) < minFrameSize || len(frame) > ftlmetadatacheckpointrecord.MaxFrameSize {
		return Record{}, ftlmetadatacheckpointrecord.ErrLength
	}
	count, err := parseHeader(frame[:ftlmetadatacheckpointrecord.HeaderSize])
	if err != nil {
		return Record{}, err
	}
	expected := minFrameSize + ftlmetadatacheckpointrecord.OwnerSize*count
	if len(frame) != expected {
		return Record{}, ftlmetadatacheckpointrecord.ErrLength
	}
	checksumAt := len(frame) - ftlmetadatacheckpointrecord.ChecksumSize
	if binary.LittleEndian.Uint32(frame[checksumAt:]) != crc32.Checksum(frame[:checksumAt], castagnoli) {
		return Record{}, ftlmetadatacheckpointrecord.ErrChecksum
	}

	logicalPages, physicalPages := int64(frame[6]), int64(frame[7])
	if _, err := ftlpagemap.New(logicalPages, physicalPages); err != nil {
		return Record{}, err
	}
	lastAt := ftlmetadatacheckpointrecord.HeaderSize
	last, err := ftlcheckpointleaderaseintentrecord.Decode(frame[lastAt : lastAt+ftlcheckpointleaderaseintentrecord.FrameSize])
	if err != nil {
		return Record{}, err
	}

	owners := make([]ftlmappingreplayowners.Owner, count)
	at := lastAt + ftlcheckpointleaderaseintentrecord.FrameSize
	for index := range owners {
		owners[index] = ftlmappingreplayowners.Owner{
			Logical:             int64(frame[at]),
			Physical:            int64(frame[at+1]),
			PublicationSequence: binary.LittleEndian.Uint64(frame[at+2 : at+10]),
			CompletedErases:     binary.LittleEndian.Uint64(frame[at+10 : at+18]),
		}
		at += ftlmetadatacheckpointrecord.OwnerSize
	}
	owners, err = ftlmappingreplayowners.ReplayMappingSuffix(logicalPages, physicalPages, last.Sequence, owners, nil)
	if err != nil {
		return Record{}, err
	}
	if ownerAtWatermark(owners, last.Sequence) {
		return Record{}, ftlmetadatacheckpointrecord.ErrOwnerConsistency
	}
	return Record{LogicalPages: logicalPages, PhysicalPages: physicalPages, Last: last, Owners: owners}, nil
}

func parseHeader(prefix []byte) (int, error) {
	if len(prefix) < ftlmetadatacheckpointrecord.HeaderSize {
		return 0, ftlmetadatacheckpointrecord.ErrLength
	}
	if string(prefix[:4]) != "FTLC" {
		return 0, ftlmetadatacheckpointrecord.ErrMagic
	}
	if prefix[4] != ftlcVersion {
		return 0, ftlmetadatacheckpointrecord.ErrVersion
	}
	if prefix[5] != 1 {
		return 0, ftlmetadatacheckpointrecord.ErrFlags
	}
	if prefix[9] != 0 || prefix[10] != 0 || prefix[11] != 0 {
		return 0, ftlmetadatacheckpointrecord.ErrReserved
	}
	count := int(prefix[8])
	if count > maxOwnerCount {
		return 0, ftlmetadatacheckpointrecord.ErrLength
	}
	return count, nil
}

func ownerAtWatermark(owners []ftlmappingreplayowners.Owner, watermark uint64) bool {
	for _, owner := range owners {
		if owner.PublicationSequence == watermark {
			return true
		}
	}
	return false
}
