package ftlmetadatadevice

import (
	"errors"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

// ErrMetadataSlotAfterErased reports a spent or committed metadata page after
// the first erased page in physical append order.
var ErrMetadataSlotAfterErased = errors.New("metadata device: metadata slot follows erased append position")

// MetadataSlotAddress names one physical slot in the reserved metadata area.
type MetadataSlotAddress struct {
	Block int64
	Page  int64
}

// MetadataAppendWindow is the accepted committed prefix and its next physical
// append position. Accepted observations and their masks are caller-owned.
type MetadataAppendWindow struct {
	Accepted []ftlmetadatarecordreader.Observation
	Cursor   ftlmetadatareplayorder.Cursor
	Next     MetadataSlotAddress
	HasNext  bool
}

// ReadAppendOnlyMetadataWindow scans every reserved slot in ascending physical
// order, accepting the committed sequence prefix and retaining its first gap.
// Spent pages consume positions without advancing the record cursor.
func ReadAppendOnlyMetadataWindow(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
) (MetadataAppendWindow, error) {
	fences, err := observeDeviceFences(device, layout, ledger)
	if err != nil {
		return MetadataAppendWindow{}, err
	}

	return scanMetadataWindow(fences.Metadata, fences.PagesPerBlock, func(block, page int64) (ftlmetadatarecordreader.Observation, error) {
		return ObserveMetadataRecord(device, layout, ledger, profile, block, page)
	})
}

// scanMetadataWindow holds the ordered append rules shared by live-device and
// captured-media readers. The callback performs only the selected physical
// read and record classification for one reserved coordinate.
func scanMetadataWindow(
	metadata []bool,
	pagesPerBlock int64,
	read func(block, page int64) (ftlmetadatarecordreader.Observation, error),
) (MetadataAppendWindow, error) {
	var window MetadataAppendWindow
	for block, reserved := range metadata {
		if !reserved {
			continue
		}
		for page := int64(0); page < pagesPerBlock; page++ {
			address := MetadataSlotAddress{Block: int64(block), Page: page}
			observation, readErr := read(address.Block, address.Page)
			if readErr != nil {
				return MetadataAppendWindow{}, readErr
			}

			switch observation.Slot.State {
			case ftlmappingrecordpage.Erased:
				if !window.HasNext {
					window.Next = address
					window.HasNext = true
				}
			case ftlmappingrecordpage.Spent:
				if window.HasNext {
					return MetadataAppendWindow{}, ErrMetadataSlotAfterErased
				}
			case ftlmappingrecordpage.Committed:
				if window.HasNext {
					return MetadataAppendWindow{}, ErrMetadataSlotAfterErased
				}
				cursor, outcome, admitErr := ftlmetadatareplayorder.Admit(window.Cursor, observation.Slot)
				if admitErr != nil {
					return MetadataAppendWindow{}, admitErr
				}
				window.Cursor = cursor
				if outcome.Kind == ftlmetadatareplayorder.Accepted {
					window.Accepted = append(window.Accepted, observation)
				}
			}
		}
	}
	return window, nil
}
