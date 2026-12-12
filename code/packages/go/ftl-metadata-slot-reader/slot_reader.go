// Package ftlmetadataslotreader observes one selected page in a detached metadata block.
package ftlmetadataslotreader

import (
	"errors"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

var (
	ErrGeometryMismatch = errors.New("metadata slot reader: block width does not match fault profile")
	ErrIncompleteErase  = errors.New("metadata slot reader: block erase is incomplete")
)

// Observation ties one selected slot to the coordinates and erase generation
// supplied by its caller.
type Observation struct {
	Block           int64
	Page            int64
	CompletedErases uint64
	State           ftlmappingrecordpage.SlotState
	Record          ftlmappingrecord.Record
}

// RawSlot contains the fixed detached bytes and physical fields of one
// admitted protected-page read. It does not interpret marker or frame bytes.
type RawSlot struct {
	Block           int64
	Page            int64
	CompletedErases uint64
	Bytes           [ftlmappingrecord.FrameSize + 1]byte
	Programmed      bool
}

// ObserveRawSlot checks the read-fault profile and block evidence in protocol
// order, then returns a detached copy of the selected width-correct page.
func ObserveRawSlot(
	block nandblockerasecuts.Block,
	profile nandinservicereadfaults.Profile,
	blockIndex, pageIndex int64,
) (RawSlot, error) {
	blockCount, pagesPerBlock := profile.Geometry()
	if blockCount == 0 || pagesPerBlock == 0 {
		return RawSlot{}, nandinservicereadfaults.ErrUnconfigured
	}
	if blockIndex < 0 || blockIndex >= int64(blockCount) {
		return RawSlot{}, nandinservicereadfaults.ErrBlock
	}
	if pageIndex < 0 || pageIndex >= int64(pagesPerBlock) {
		return RawSlot{}, nandinservicereadfaults.ErrPage
	}
	if err := profile.CheckRead(int(blockIndex), int(pageIndex)); err != nil {
		return RawSlot{}, err
	}
	if len(block.Pages) != pagesPerBlock {
		return RawSlot{}, ErrGeometryMismatch
	}
	if block.CompletedErases > ftlmappingrecord.MaxCompletedErases {
		return RawSlot{}, nandblockerasecuts.ErrInvalidEraseCount
	}
	if block.IncompleteErase {
		return RawSlot{}, ErrIncompleteErase
	}
	page := block.Pages[int(pageIndex)]
	if len(page.Bytes) != ftlmappingrecord.FrameSize+1 {
		return RawSlot{}, nandpageprogramcuts.ErrInvalidPageState
	}
	raw := RawSlot{
		Block: blockIndex, Page: pageIndex, CompletedErases: block.CompletedErases,
		Programmed: page.Programmed,
	}
	copy(raw.Bytes[:], page.Bytes)
	return raw, nil
}

// ObserveSlot performs the same protected read as ObserveRawSlot and then
// classifies the detached envelope as a mapping record.
func ObserveSlot(
	block nandblockerasecuts.Block,
	profile nandinservicereadfaults.Profile,
	blockIndex, pageIndex int64,
) (Observation, error) {
	raw, err := ObserveRawSlot(block, profile, blockIndex, pageIndex)
	if err != nil {
		return Observation{}, err
	}
	record, state, err := ftlmappingrecordpage.Inspect(nandpageprogramcuts.PageState{
		Bytes: raw.Bytes[:], Programmed: raw.Programmed,
	})
	if err != nil {
		return Observation{}, err
	}
	return Observation{
		Block: raw.Block, Page: raw.Page, CompletedErases: raw.CompletedErases,
		State: state, Record: record,
	}, nil
}
