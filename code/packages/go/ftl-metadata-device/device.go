// Package ftlmetadatadevice applies metadata and retirement fences to data
// writes, copies, and erases, and protects metadata-slot operations while
// preserving device value semantics.
package ftlmetadatadevice

import (
	"errors"
	"fmt"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatafences "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-fences"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlretirementcontroller "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-retirement-controller"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

var (
	ErrGeometryMismatch             = errors.New("metadata device: layout, ledger, and device geometry mismatch")
	ErrFaultProfileGeometryMismatch = errors.New("metadata device: fault profile geometry mismatch")
	ErrNotMetadataBlock             = errors.New("metadata device: selected block is not reserved for metadata")
	ErrMetadataBlockHasOwners       = errors.New("metadata device: reserved metadata block has live data owners")
	ErrDataReclamationBlockExcluded = errors.New("metadata device: block is excluded from data reclamation")
)

// MetadataBlockHasOwners identifies the first reserved block that still has
// a live logical data owner. It unwraps to ErrMetadataBlockHasOwners.
type MetadataBlockHasOwners struct {
	Block int64
}

// EraseDataBlock applies the current metadata and retirement fence before a
// physical data-block erase. The raw erase remains available to callers that
// implement a separate metadata compaction protocol.
func EraseDataBlock(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	block int64,
	cut ftlnandrelocation.EraseCut,
) (ftlnandrelocation.Device, ftlnandrelocation.EraseReceipt, error) {
	if err := qualifyDataErase(device, layout, ledger, block); err != nil {
		return device, ftlnandrelocation.EraseReceipt{}, err
	}
	return device.EraseBlock(block, cut)
}

// qualifyDataErase preserves the shared fence, signed target and exclusion
// order used by both ordinary and intent-authorized data erases.
func qualifyDataErase(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	block int64,
) error {
	fences, err := observeDeviceFences(device, layout, ledger)
	if err != nil {
		return err
	}
	if block < 0 || block >= int64(len(fences.DataExcluded)) {
		return ftlnandrelocation.ErrInvalidBlockIndex
	}
	if fences.DataExcluded[int(block)] {
		return ErrDataReclamationBlockExcluded
	}
	return nil
}

func (failure MetadataBlockHasOwners) Error() string {
	return fmt.Sprintf("%v: block %d", ErrMetadataBlockHasOwners, failure.Block)
}

func (failure MetadataBlockHasOwners) Unwrap() error { return ErrMetadataBlockHasOwners }

// WriteData applies the composed metadata and ledger fences to one host write.
// Composition refusals precede device geometry checks. The accepted page mask
// is expanded once and passed to the relocation device, which adds its own
// evacuation and incomplete-erase constraints.
func WriteData(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	logical int64,
	payload []byte,
	cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, ftlnandrelocation.Receipt, error) {
	fences, err := observeDeviceFences(device, layout, ledger)
	if err != nil {
		return device, ftlnandrelocation.Receipt{}, err
	}
	pageCount := int64(len(fences.DataExcluded)) * fences.PagesPerBlock
	pageFence := make([]bool, int(pageCount))
	for block, excluded := range fences.DataExcluded {
		if !excluded {
			continue
		}
		first := block * int(fences.PagesPerBlock)
		end := first + int(fences.PagesPerBlock)
		for page := first; page < end; page++ {
			pageFence[page] = true
		}
	}
	return device.WriteExcluding(logical, payload, cut, pageFence)
}

// CopyNextData performs the controller's next retirement copy while fencing
// metadata blocks as destinations. The controller adds ledger and device
// lifecycle fences. Refusals return the original device and zero receipt.
func CopyNextData(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	block int64,
	cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, ftlnandrelocation.EvacuationCopyReceipt, error) {
	fences, err := observeDeviceFences(device, layout, ledger)
	if err != nil {
		return device, ftlnandrelocation.EvacuationCopyReceipt{}, err
	}
	return ftlretirementcontroller.CopyNextExcluding(device, ledger, block, cut, fences.Metadata)
}

// ObserveMetadataSlot qualifies one metadata reservation, verifies that no
// reserved block owns live data, and observes the selected raw slot through
// the admitted reader. Refusals return the reader's zero observation.
func ObserveMetadataSlot(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	block, page int64,
) (ftlmetadataslotreader.Observation, error) {
	if err := qualifyMetadataSlot(device, layout, ledger, profile, block, page); err != nil {
		return ftlmetadataslotreader.Observation{}, err
	}
	evidence, err := device.ObserveBlock(block)
	if err != nil {
		return ftlmetadataslotreader.Observation{}, err
	}
	return ftlmetadataslotreader.ObserveSlot(evidence, profile, block, page)
}

// ProgramMetadataSlot encodes and programs one record in a reserved physical
// metadata page. Shared protection checks precede readability, record
// validation, and lower-layer program errors, in that order.
func ProgramMetadataSlot(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	block, page int64,
	record ftlmappingrecord.Record,
	cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, ftlnandrelocation.UnownedProgramReceipt, error) {
	if err := qualifyMetadataSlot(device, layout, ledger, profile, block, page); err != nil {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, err
	}
	if err := profile.CheckRead(int(block), int(page)); err != nil {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, err
	}
	payload, err := ftlmappingrecordpage.EncodeSlot(record)
	if err != nil {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, err
	}
	return device.ProgramUnownedPage(block, page, payload[:], cut)
}

// qualifyMetadataSlot is the single ordered guard for observation and
// publication: composed profile/device geometry, read-profile geometry,
// signed coordinates, reservation membership, then no live data owners in
// any reserved block. Readability intentionally follows this shared gate.
func qualifyMetadataSlot(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	block, page int64,
) error {
	fences, err := observeDeviceFences(device, layout, ledger)
	if err != nil {
		return err
	}
	profileBlocks, profileWidth := profile.Geometry()
	if profileBlocks == 0 || profileWidth == 0 {
		return nandinservicereadfaults.ErrUnconfigured
	}
	if int64(profileWidth) != fences.PagesPerBlock || profileBlocks != len(fences.Metadata) {
		return ErrFaultProfileGeometryMismatch
	}
	if block < 0 || block >= int64(profileBlocks) {
		return nandinservicereadfaults.ErrBlock
	}
	if page < 0 || page >= int64(profileWidth) {
		return nandinservicereadfaults.ErrPage
	}
	if !fences.Metadata[int(block)] {
		return ErrNotMetadataBlock
	}
	for reservedBlock, reserved := range fences.Metadata {
		if !reserved {
			continue
		}
		live, err := device.LivePagesInBlock(int64(reservedBlock))
		if err != nil {
			return err
		}
		if live != 0 {
			return MetadataBlockHasOwners{Block: int64(reservedBlock)}
		}
	}
	return nil
}

func observeDeviceFences(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
) (ftlmetadatafences.Fences, error) {
	fences, err := ftlmetadatafences.ObserveFences(layout, ledger)
	if err != nil {
		return ftlmetadatafences.Fences{}, err
	}
	geometry := device.ReclamationSnapshot()
	if geometry.PagesPerBlock != fences.PagesPerBlock || len(geometry.Blocks) != len(fences.DataExcluded) {
		return ftlmetadatafences.Fences{}, ErrGeometryMismatch
	}
	return fences, nil
}
