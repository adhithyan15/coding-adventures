package ftlmetadatadevice

import (
	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

// ProgramEraseIntentSlot encodes and programs one retained erase intent in a
// reserved metadata page. The shared protection and read checks precede
// payload validation, and the lower device decides the exact write cut.
func ProgramEraseIntentSlot(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	block, page int64,
	intent ftleraseroleevidence.RetainedIntent,
	cut ftlnandrelocation.Cut,
) (ftlnandrelocation.Device, ftlnandrelocation.UnownedProgramReceipt, error) {
	if err := qualifyMetadataSlot(device, layout, ledger, profile, block, page); err != nil {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, err
	}
	if err := profile.CheckRead(int(block), int(page)); err != nil {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, err
	}
	payload, err := ftlmetadatarecordslot.EncodeEraseIntentSlot(intent)
	if err != nil {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, err
	}
	return device.ProgramUnownedPage(block, page, payload[:], cut)
}
