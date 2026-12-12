// Package ftlcheckpointcapturedmount mounts checkpoints from one captured NAND image.
package ftlcheckpointcapturedmount

import (
	"errors"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankmount "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-mount"
	ftlcheckpointbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-selection"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

var (
	ErrGeometryMismatch        = errors.New("captured checkpoint mount: media and metadata geometry differ")
	ErrPageWidth               = errors.New("captured checkpoint mount: media page width is not 53 bytes")
	ErrMountedGeometryMismatch = errors.New("captured checkpoint mount: checkpoint dimensions differ from captured media")
)

// Result owns the admitted bank partition and the decoded mounted state.
type Result struct {
	Area    ftlcheckpointlayout.Layout
	Mounted ftlcheckpointbankmount.VersionedState
}

// Mount selects and mounts a versioned checkpoint from one stable detached
// capture. The capture, metadata layout, profile, and bank lists must remain
// unchanged for the duration of the call.
func Mount(
	media ftlnandrelocation.MediaObservation,
	metadata ftlmetadatalayout.Layout,
	profile nandinservicereadfaults.Profile,
	bankA, bankB []int64,
) (Result, error) {
	var zero Result
	pagesPerBlock, metadataBlocks, err := metadata.BlockFence()
	if err != nil {
		return zero, err
	}
	if len(media.Blocks) != len(metadataBlocks) || media.PagesPerBlock != pagesPerBlock {
		return zero, ErrGeometryMismatch
	}
	if media.PageBytes != ftlcheckpointauthoritypage.SlotSize {
		return zero, ErrPageWidth
	}
	profileBlocks, profilePages := profile.Geometry()
	if profileBlocks == 0 || profilePages == 0 {
		return zero, nandinservicereadfaults.ErrUnconfigured
	}
	if profileBlocks != len(media.Blocks) || int64(profilePages) != media.PagesPerBlock {
		return zero, ftlmetadataslotreader.ErrGeometryMismatch
	}

	area, err := ftlcheckpointlayout.New(metadata, bankA, bankB)
	if err != nil {
		return zero, err
	}

	read := func(slot ftlcheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if slot.Block < 0 || slot.Block >= int64(len(media.Blocks)) {
			return nandpageprogramcuts.PageState{}, nandinservicereadfaults.ErrBlock
		}
		block := media.Blocks[int(slot.Block)]
		raw, readErr := ftlmetadataslotreader.ObserveRawSlot(block, profile, slot.Block, slot.Page)
		if readErr != nil {
			return nandpageprogramcuts.PageState{}, readErr
		}
		return nandpageprogramcuts.PageState{Bytes: raw.Bytes[:], Programmed: raw.Programmed}, nil
	}
	observe := func(slot ftlcheckpointlayout.Slot) (ftlcheckpointbankselection.LeadEraseObservation, error) {
		if slot.Block < 0 || slot.Block >= int64(len(media.Blocks)) {
			return ftlcheckpointbankselection.LeadEraseObservation{}, nandinservicereadfaults.ErrBlock
		}
		if slot.Page < 0 || slot.Page >= media.PagesPerBlock {
			return ftlcheckpointbankselection.LeadEraseObservation{}, nandinservicereadfaults.ErrPage
		}
		block := media.Blocks[int(slot.Block)]
		return ftlcheckpointbankselection.LeadEraseObservation{
			CompletedErases: block.CompletedErases,
			IncompleteErase: block.IncompleteErase,
		}, nil
	}

	mounted, err := ftlcheckpointbankmount.MountVersioned(area, read, observe)
	if err != nil {
		return zero, err
	}
	physicalPages := int64(len(media.Blocks)) * media.PagesPerBlock
	if mounted.LogicalPages != media.LogicalPages || mounted.PhysicalPages != physicalPages {
		return zero, ErrMountedGeometryMismatch
	}
	return Result{Area: area, Mounted: mounted}, nil
}
