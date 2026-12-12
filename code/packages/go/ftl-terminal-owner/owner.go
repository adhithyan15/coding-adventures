// Package ftlterminalowner qualifies one replayed logical owner against its
// selected row in an ordered physical NAND observation.
package ftlterminalowner

import (
	"errors"

	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

const maxSafeCompletedErases = uint64(9_007_199_254_740_991)

var (
	// ErrInvalidMediaGeometry reports an impossible or unsupported media shape.
	ErrInvalidMediaGeometry = errors.New("terminal owner: invalid media geometry")
	// ErrReadFaultGeometryMismatch reports a configured profile with other dimensions.
	ErrReadFaultGeometryMismatch = errors.New("terminal owner: read-fault profile geometry mismatch")
	// ErrInvalidLogicalOwner reports a logical page outside the replay geometry.
	ErrInvalidLogicalOwner = errors.New("terminal owner: logical owner address out of range")
	// ErrInvalidPhysicalOwner reports an ordinal outside the physical image.
	ErrInvalidPhysicalOwner = errors.New("terminal owner: physical owner ordinal out of range")
	// ErrZeroPublicationSequence reports an owner without a durable publication.
	ErrZeroPublicationSequence = errors.New("terminal owner: publication sequence must be nonzero")
	// ErrMetadataOwner reports a replay owner placed in a metadata-reserved block.
	ErrMetadataOwner = errors.New("terminal owner: owner is in a metadata block")
	// ErrMalformedPhysicalEvidence reports a malformed selected block or page.
	ErrMalformedPhysicalEvidence = errors.New("terminal owner: malformed selected physical evidence")
	// ErrIncompleteErase reports a valid selected block whose erase is unfinished.
	ErrIncompleteErase = errors.New("terminal owner: selected block has an incomplete erase")
	// ErrEraseGenerationMismatch reports an owner from a different block generation.
	ErrEraseGenerationMismatch = errors.New("terminal owner: erase generation does not match owner")
	// ErrPageNotProgrammed reports a selected page whose program marker is clear.
	ErrPageNotProgrammed = errors.New("terminal owner: selected page has no program marker")
)

// OwnerKind is zero on refusal and otherwise describes read qualification.
type OwnerKind uint8

const (
	// ReadableOwner identifies a matching owner whose selected page is readable.
	ReadableOwner OwnerKind = iota + 1
	// UnreadableOwner identifies a matching owner on permanently unreadable media.
	UnreadableOwner
)

// QualifiedOwner is the scalar replay owner and its selected page evidence.
// Bytes is detached for ReadableOwner and nil for UnreadableOwner.
type QualifiedOwner struct {
	Owner ftlmappingreplayowners.Owner
	Kind  OwnerKind
	Bytes []byte
}

// QualifyOwner validates the composition, owner scalars and selected physical
// row before applying the permanent read-fault profile. Refusals return the
// zero QualifiedOwner. Caller-owned inputs must remain stable during the call.
func QualifyOwner(
	media ftlnandrelocation.MediaObservation,
	layout ftlmetadatalayout.Layout,
	profile nandinservicereadfaults.Profile,
	owner ftlmappingreplayowners.Owner,
) (QualifiedOwner, error) {
	pagesPerBlock, metadataBlocks, err := layout.BlockFence()
	if err != nil {
		return QualifiedOwner{}, err
	}
	physicalPages, err := validateMediaGeometry(media, pagesPerBlock, len(metadataBlocks))
	if err != nil {
		return QualifiedOwner{}, err
	}
	if err := validateProfileGeometry(profile, len(media.Blocks), pagesPerBlock); err != nil {
		return QualifiedOwner{}, err
	}
	if owner.Logical < 0 || owner.Logical >= media.LogicalPages {
		return QualifiedOwner{}, ErrInvalidLogicalOwner
	}
	if owner.Physical < 0 || owner.Physical >= physicalPages {
		return QualifiedOwner{}, ErrInvalidPhysicalOwner
	}
	if owner.PublicationSequence == 0 {
		return QualifiedOwner{}, ErrZeroPublicationSequence
	}
	block := owner.Physical / pagesPerBlock
	page := owner.Physical % pagesPerBlock
	if metadataBlocks[int(block)] {
		return QualifiedOwner{}, ErrMetadataOwner
	}

	selected := media.Blocks[int(block)]
	if len(selected.Pages) != int(pagesPerBlock) || selected.CompletedErases > media.MaxCompletedErases {
		return QualifiedOwner{}, ErrMalformedPhysicalEvidence
	}
	selectedPage := selected.Pages[int(page)]
	if len(selectedPage.Bytes) != media.PageBytes {
		return QualifiedOwner{}, ErrMalformedPhysicalEvidence
	}
	if selected.IncompleteErase {
		return QualifiedOwner{}, ErrIncompleteErase
	}
	if owner.CompletedErases != selected.CompletedErases {
		return QualifiedOwner{}, ErrEraseGenerationMismatch
	}
	if !selectedPage.Programmed {
		return QualifiedOwner{}, ErrPageNotProgrammed
	}

	readErr := profile.CheckRead(int(block), int(page))
	if errors.Is(readErr, nandinservicereadfaults.ErrBlockUnavailable) {
		return QualifiedOwner{Owner: owner, Kind: UnreadableOwner}, nil
	}
	if readErr != nil {
		return QualifiedOwner{}, readErr
	}
	return QualifiedOwner{
		Owner: owner,
		Kind:  ReadableOwner,
		Bytes: append([]byte(nil), selectedPage.Bytes...),
	}, nil
}

func validateMediaGeometry(media ftlnandrelocation.MediaObservation, pagesPerBlock int64, layoutBlocks int) (int64, error) {
	if media.LogicalPages < 1 || media.LogicalPages > 64 ||
		media.PagesPerBlock < 1 || media.PagesPerBlock != pagesPerBlock ||
		len(media.Blocks) != layoutBlocks ||
		media.PageBytes < 1 || media.PageBytes > 65_536 ||
		media.MaxCompletedErases > maxSafeCompletedErases {
		return 0, ErrInvalidMediaGeometry
	}
	blocks := int64(len(media.Blocks))
	// A configured Layout limits its complete physical extent to 128 pages.
	physicalPages := blocks * media.PagesPerBlock
	if media.LogicalPages >= physicalPages {
		return 0, ErrInvalidMediaGeometry
	}
	return physicalPages, nil
}

func validateProfileGeometry(
	profile nandinservicereadfaults.Profile,
	blocks int,
	pagesPerBlock int64,
) error {
	profileBlocks, profileWidth := profile.Geometry()
	if profileBlocks == 0 {
		return nandinservicereadfaults.ErrUnconfigured
	}
	if profileBlocks != blocks || int64(profileWidth) != pagesPerBlock {
		return ErrReadFaultGeometryMismatch
	}
	return nil
}
