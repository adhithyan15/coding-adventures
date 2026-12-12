package ftlmetadatadevice

import (
	"errors"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

// ErrUnreachableMappingCut reports a mapping cut for a data command that
// cannot acknowledge completion and therefore cannot reach metadata.
var ErrUnreachableMappingCut = errors.New("metadata device: mapping cut is unreachable after data refusal")

// DurableWriteCut gives the data-page and metadata-page power-loss points for
// one host write.
type DurableWriteCut struct {
	Data    ftlnandrelocation.Cut
	Mapping ftlnandrelocation.Cut
}

// DurableWriteReceipt separates physical data consumption, durable mapping
// publication, and host acknowledgement.
type DurableWriteReceipt struct {
	DataPhysical   int64
	DataProgrammed bool
	Metadata       MetadataSlotAddress
	Sequence       uint64
	Durable        bool
	Acknowledged   bool
}

// Write programs a data page under the installed allocation fences, appends
// its mapping publication, then reconstructs state from the exact media result.
// The caller must keep payload stable until this synchronous operation returns.
func (device RecoveredDevice) Write(
	logical int64,
	payload []byte,
	cut DurableWriteCut,
) (RecoveredDevice, DurableWriteReceipt, error) {
	if cut.Data.Kind != nandpageprogramcuts.Complete && cut.Mapping != (ftlnandrelocation.Cut{}) {
		return device, DurableWriteReceipt{}, ErrUnreachableMappingCut
	}
	window, err := ReadAppendOnlyMetadataWindow(device.device, device.layout, device.ledger, device.profile)
	if err != nil {
		return device, DurableWriteReceipt{}, err
	}
	dataDevice, result, err := device.writeWithAdmittedWindow(window, logical, payload, cut)
	if err != nil {
		return device, DurableWriteReceipt{}, err
	}
	next, err := reopenExactWriteResult(dataDevice, device.layout, device.ledger, device.profile)
	if err != nil {
		return device, DurableWriteReceipt{}, err
	}
	return next, result, nil
}

// writeWithAdmittedWindow applies a command only after the already-validated
// append window proves both a physical slot and a representable sequence.
func (device RecoveredDevice) writeWithAdmittedWindow(
	window MetadataAppendWindow,
	logical int64,
	payload []byte,
	cut DurableWriteCut,
) (ftlnandrelocation.Device, DurableWriteReceipt, error) {
	if !window.HasNext {
		return device.device, DurableWriteReceipt{}, ErrMetadataWindowFull
	}
	sequence, err := window.Cursor.NextSequence()
	if err != nil {
		return device.device, DurableWriteReceipt{}, err
	}
	metadataAddress := window.Next
	dataDevice, dataReceipt, err := WriteData(device.device, device.layout, device.ledger, logical, payload, cut.Data)
	if err != nil {
		return device.device, DurableWriteReceipt{}, err
	}
	result := DurableWriteReceipt{
		DataPhysical:   dataReceipt.Physical,
		DataProgrammed: cut.Data.Kind != nandpageprogramcuts.BeforeAccept,
	}
	if !dataReceipt.Acknowledged {
		return dataDevice, result, nil
	}

	priorPublication := durablePublicationForLogical(window, logical)
	media, err := dataDevice.ObserveMedia()
	if err != nil {
		return device.device, DurableWriteReceipt{}, err
	}
	block := dataReceipt.Physical / media.PagesPerBlock
	record := ftlmappingrecord.Record{
		Kind: ftlmappingrecord.Publish, Sequence: sequence,
		Logical: logical, Physical: dataReceipt.Physical,
		CompletedErases:  media.Blocks[int(block)].CompletedErases,
		PriorPublication: priorPublication,
	}
	metadataDevice, programReceipt, err := ProgramMetadataSlot(
		dataDevice, device.layout, device.ledger, device.profile,
		metadataAddress.Block, metadataAddress.Page, record, cut.Mapping,
	)
	if err != nil {
		return device.device, DurableWriteReceipt{}, err
	}
	result.Metadata = metadataAddress
	result.Sequence = sequence
	result.Durable = cut.Mapping.Kind == nandpageprogramcuts.AfterMedia || cut.Mapping.Kind == nandpageprogramcuts.Complete
	result.Acknowledged = programReceipt.Acknowledged
	return metadataDevice, result, nil
}

func reopenExactWriteResult(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
) (RecoveredDevice, error) {
	media, err := device.ObserveMedia()
	if err != nil {
		return RecoveredDevice{}, err
	}
	return ReopenCaptured(media, layout, ledger, profile)
}

func durablePublicationForLogical(
	window MetadataAppendWindow,
	logical int64,
) uint64 {
	for index := len(window.Accepted) - 1; index >= 0; index-- {
		accepted := window.Accepted[index]
		if accepted.Slot.Family != ftlmetadatarecordslot.Mapping || accepted.Slot.Mapping.Logical != logical {
			continue
		}
		if accepted.Slot.Mapping.Kind == ftlmappingrecord.Publish {
			return accepted.Slot.Mapping.Sequence
		}
		return 0
	}
	return 0
}
