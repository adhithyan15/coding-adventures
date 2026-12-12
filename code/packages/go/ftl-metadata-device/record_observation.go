package ftlmetadatadevice

import (
	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

// ObserveMetadataRecord qualifies one installed metadata slot and reads its
// mixed FTLM or FTLE record without changing device state.
func ObserveMetadataRecord(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	block, page int64,
) (ftlmetadatarecordreader.Observation, error) {
	if err := qualifyMetadataSlot(device, layout, ledger, profile, block, page); err != nil {
		return ftlmetadatarecordreader.Observation{}, err
	}
	evidence, err := device.ObserveBlock(block)
	if err != nil {
		return ftlmetadatarecordreader.Observation{}, err
	}
	return ftlmetadatarecordreader.ObserveSlot(evidence, profile, block, page)
}
