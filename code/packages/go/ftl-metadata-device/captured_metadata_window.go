package ftlmetadatadevice

import (
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

// ReadCapturedMetadataWindow reads the append-ordered mixed metadata stream
// directly from a detached physical capture before any page-map restoration.
// The capture, layout and profile must remain stable during the call.
func ReadCapturedMetadataWindow(
	media ftlnandrelocation.MediaObservation,
	layout ftlmetadatalayout.Layout,
	profile nandinservicereadfaults.Profile,
) (MetadataAppendWindow, error) {
	pagesPerBlock, metadata, err := layout.BlockFence()
	if err != nil {
		return MetadataAppendWindow{}, err
	}
	if len(media.Blocks) != len(metadata) || media.PagesPerBlock != pagesPerBlock {
		return MetadataAppendWindow{}, ErrGeometryMismatch
	}
	profileBlocks, profilePages := profile.Geometry()
	if profileBlocks == 0 || profilePages == 0 {
		return MetadataAppendWindow{}, nandinservicereadfaults.ErrUnconfigured
	}
	if profileBlocks != len(metadata) || int64(profilePages) != pagesPerBlock {
		return MetadataAppendWindow{}, ErrFaultProfileGeometryMismatch
	}
	return scanMetadataWindow(metadata, pagesPerBlock, func(block, page int64) (ftlmetadatarecordreader.Observation, error) {
		return ftlmetadatarecordreader.ObserveSlot(media.Blocks[int(block)], profile, block, page)
	})
}
