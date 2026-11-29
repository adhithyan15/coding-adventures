package ftlmetadatadevice

import (
	"errors"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

var ErrCheckpointPayloadSpent = errors.New("metadata device: checkpoint payload is not physically readable as committed")

// ProgramCheckpointSlot writes one already-encoded 53-byte checkpoint slot.
// Shared geometry, reservation, and owner checks precede protected
// readability; envelope validation then requires its terminal commit marker.
func ProgramCheckpointSlot(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	block, page int64,
	payload [53]byte,
	cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, ftlnandrelocation.UnownedProgramReceipt, error) {
	if err := qualifyMetadataSlot(device, layout, ledger, profile, block, page); err != nil {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, err
	}
	if err := profile.CheckRead(int(block), int(page)); err != nil {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, err
	}
	_, state, err := ftlmappingrecordpage.InspectEnvelope(nandpageprogramcuts.PageState{Bytes: payload[:], Programmed: true})
	if err != nil {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, err
	}
	if state != ftlmappingrecordpage.Committed {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, ErrCheckpointPayloadSpent
	}
	return device.ProgramUnownedPage(block, page, payload[:], cut)
}
