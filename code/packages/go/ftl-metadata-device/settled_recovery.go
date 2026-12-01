package ftlmetadatadevice

import (
	"errors"
	"fmt"

	ftleraseintentselector "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-selector"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	ftlterminalowner "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-terminal-owner"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

// ErrUnsettledOwner reports a surviving logical mapping whose terminal page is
// permanently unreadable under the configured recovery profile.
var ErrUnsettledOwner = errors.New("metadata device: unreadable current owner has no durable disposition")

// UnsettledOwnerError retains the logical address that blocks recovery.
type UnsettledOwnerError struct {
	Logical int64
}

func (failure UnsettledOwnerError) Error() string {
	return fmt.Sprintf("%v: logical %d", ErrUnsettledOwner, failure.Logical)
}

func (failure UnsettledOwnerError) Unwrap() error { return ErrUnsettledOwner }

// PreparedRecovery is a detached settled page map and its accepted metadata
// append window. The associated physical image remains a separate input to the
// later reopen operation.
type PreparedRecovery struct {
	PageMap ftlpagemap.Snapshot
	Window  MetadataAppendWindow
}

// PrepareCapturedRecovery validates and composes a raw capture, accepted mixed
// metadata, current mapping owners, and interrupted erase roles before making
// a settled page-map snapshot. Inputs must remain stable during the call.
func PrepareCapturedRecovery(
	media ftlnandrelocation.MediaObservation,
	layout ftlmetadatalayout.Layout,
	profile nandinservicereadfaults.Profile,
) (PreparedRecovery, error) {
	prepared, _, err := prepareCapturedRecovery(media, layout, profile)
	return prepared, err
}

func prepareCapturedRecovery(
	media ftlnandrelocation.MediaObservation,
	layout ftlmetadatalayout.Layout,
	profile nandinservicereadfaults.Profile,
) (PreparedRecovery, []ftlmappingreplayowners.Owner, error) {
	window, err := ReadCapturedMetadataWindow(media, layout, profile)
	if err != nil {
		return PreparedRecovery{}, nil, err
	}

	mappingRecords := make([]ftlmappingrecord.Record, 0, len(window.Accepted))
	for _, observation := range window.Accepted {
		if observation.Slot.Family == ftlmetadatarecordslot.Mapping {
			mappingRecords = append(mappingRecords, observation.Slot.Mapping)
		}
	}
	physicalCount := int64(len(media.Blocks)) * media.PagesPerBlock
	owners, err := ftlmappingreplayowners.ReplayMappingProjection(media.LogicalPages, physicalCount, mappingRecords)
	if err != nil {
		return PreparedRecovery{}, nil, err
	}

	image, err := ftlterminalowner.QualifyImage(media, layout, profile, owners)
	if err != nil {
		return PreparedRecovery{}, nil, err
	}
	qualifiedOwners := image.Owners()
	for _, qualified := range qualifiedOwners {
		if qualified.Kind == ftlterminalowner.UnreadableOwner {
			return PreparedRecovery{}, nil, UnsettledOwnerError{Logical: qualified.Owner.Logical}
		}
	}

	geometry := ftleraseroleevidence.Geometry{
		BlockCount:         int64(len(media.Blocks)),
		PagesPerBlock:      media.PagesPerBlock,
		MaxCompletedErases: media.MaxCompletedErases,
	}
	bindings, err := ftleraseintentselector.BindWindow(geometry, media.Blocks, window.Accepted)
	if err != nil {
		return PreparedRecovery{}, nil, err
	}
	snapshot := ftlpagemap.Snapshot{
		LogicalToPhysical: make([]int64, int(media.LogicalPages)),
		PhysicalStatus:    make([]ftlpagemap.PhysicalStatus, int(physicalCount)),
	}
	for logical := range snapshot.LogicalToPhysical {
		snapshot.LogicalToPhysical[logical] = -1
	}
	bindingIndex := 0
	for blockIndex, block := range media.Blocks {
		first := blockIndex * int(media.PagesPerBlock)
		if block.IncompleteErase {
			roles := bindings[bindingIndex].Roles
			bindingIndex++
			copy(snapshot.PhysicalStatus[first:first+len(roles)], roles)
			continue
		}
		for pageIndex, page := range block.Pages {
			status := ftlpagemap.Free
			if page.Programmed {
				status = ftlpagemap.Stale
			}
			snapshot.PhysicalStatus[first+pageIndex] = status
		}
	}
	for _, qualified := range qualifiedOwners {
		owner := qualified.Owner
		snapshot.LogicalToPhysical[int(owner.Logical)] = owner.Physical
		snapshot.PhysicalStatus[int(owner.Physical)] = ftlpagemap.Live
	}

	table, err := ftlpagemap.Restore(media.LogicalPages, physicalCount, snapshot)
	if err != nil {
		return PreparedRecovery{}, nil, err
	}
	return PreparedRecovery{
		PageMap: table.Snapshot(),
		Window:  window,
	}, owners, nil
}
