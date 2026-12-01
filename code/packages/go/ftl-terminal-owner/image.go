package ftlterminalowner

import (
	"errors"
	"fmt"

	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

var (
	// ErrLogicalOwnerOrder reports owners not supplied in strictly increasing logical order.
	ErrLogicalOwnerOrder = errors.New("terminal image: logical owners are not strictly increasing")
	// ErrDuplicatePhysicalOwner reports two admitted logical owners selecting one physical page.
	ErrDuplicatePhysicalOwner = errors.New("terminal image: physical page has multiple owners")
)

// PageRoleKind records the disposition of one physical page in a terminal image.
type PageRoleKind uint8

const (
	MetadataPage PageRoleKind = iota + 1
	ReadableOwnedPage
	UnreadableOwnedPage
	ErasedUnownedPage
	ProgrammedUnownedPage
)

// PageRoles records a page role and the block state that must travel with it
// into a later reopen decision.
type PageRoles struct {
	Role                   PageRoleKind
	IncompleteErase        bool
	PermanentlyUnavailable bool
}

// BlockRoles retains independent block fences and physical-order page roles.
type BlockRoles struct {
	Block                  int64
	MetadataReserved       bool
	IncompleteErase        bool
	PermanentlyUnavailable bool
	Pages                  []PageRoles
}

// Image is an immutable, privately owned terminal capture. Accessors return
// detached copies; its zero value has empty observations.
type Image struct {
	media  ftlnandrelocation.MediaObservation
	owners []QualifiedOwner
	blocks []BlockRoles
}

// QualifyImage validates the complete physical capture before admitting any
// replay owner, then records every page's terminal role. Inputs must remain
// stable for the duration of the call.
func QualifyImage(
	media ftlnandrelocation.MediaObservation,
	layout ftlmetadatalayout.Layout,
	profile nandinservicereadfaults.Profile,
	owners []ftlmappingreplayowners.Owner,
) (Image, error) {
	pagesPerBlock, metadataBlocks, err := layout.BlockFence()
	if err != nil {
		return Image{}, err
	}
	if _, err := validateMediaGeometry(media, pagesPerBlock, len(metadataBlocks)); err != nil {
		return Image{}, err
	}
	if err := validateProfileGeometry(profile, len(media.Blocks), pagesPerBlock); err != nil {
		return Image{}, err
	}
	if err := validateCompleteMedia(media, pagesPerBlock); err != nil {
		return Image{}, err
	}

	ownerCapacity := len(owners)
	if ownerCapacity > int(media.LogicalPages) {
		ownerCapacity = int(media.LogicalPages)
	}
	qualifiedOwners := make([]QualifiedOwner, 0, ownerCapacity)
	ownerByPhysical := make(map[int64]OwnerKind, ownerCapacity)
	var previousLogical int64
	havePrevious := false
	for index, owner := range owners {
		qualified, err := QualifyOwner(media, layout, profile, owner)
		if err != nil {
			return Image{}, fmt.Errorf("owner %d: %w", index, err)
		}
		if havePrevious && owner.Logical <= previousLogical {
			return Image{}, fmt.Errorf("owner %d: %w", index, ErrLogicalOwnerOrder)
		}
		if _, duplicate := ownerByPhysical[owner.Physical]; duplicate {
			return Image{}, fmt.Errorf("owner %d: %w", index, ErrDuplicatePhysicalOwner)
		}
		previousLogical = owner.Logical
		havePrevious = true
		ownerByPhysical[owner.Physical] = qualified.Kind
		qualifiedOwners = append(qualifiedOwners, qualified)
	}

	unavailable := make([]bool, len(media.Blocks))
	for _, block := range profile.UnavailableBlocks() {
		if block >= 0 && block < len(unavailable) {
			unavailable[block] = true
		}
	}
	blockRoles := make([]BlockRoles, len(media.Blocks))
	for blockIndex, block := range media.Blocks {
		roles := BlockRoles{
			Block:                  int64(blockIndex),
			MetadataReserved:       metadataBlocks[blockIndex],
			IncompleteErase:        block.IncompleteErase,
			PermanentlyUnavailable: unavailable[blockIndex],
			Pages:                  make([]PageRoles, len(block.Pages)),
		}
		for pageIndex, page := range block.Pages {
			role := PageRoles{
				IncompleteErase:        block.IncompleteErase,
				PermanentlyUnavailable: unavailable[blockIndex],
			}
			physical := int64(blockIndex)*pagesPerBlock + int64(pageIndex)
			switch {
			case metadataBlocks[blockIndex]:
				role.Role = MetadataPage
			case ownerByPhysical[physical] == ReadableOwner:
				role.Role = ReadableOwnedPage
			case ownerByPhysical[physical] == UnreadableOwner:
				role.Role = UnreadableOwnedPage
			case !page.Programmed:
				role.Role = ErasedUnownedPage
			default:
				role.Role = ProgrammedUnownedPage
			}
			roles.Pages[pageIndex] = role
		}
		blockRoles[blockIndex] = roles
	}
	return Image{
		media:  cloneMediaObservation(media),
		owners: qualifiedOwners,
		blocks: blockRoles,
	}, nil
}

// Media returns a detached ordered physical capture.
func (image Image) Media() ftlnandrelocation.MediaObservation {
	return cloneMediaObservation(image.media)
}

// Owners returns the ascending, detached qualified owner list.
func (image Image) Owners() []QualifiedOwner {
	return cloneQualifiedOwners(image.owners)
}

// Blocks returns physical-order page roles with independent block evidence.
func (image Image) Blocks() []BlockRoles {
	return cloneBlockRoles(image.blocks)
}

func validateCompleteMedia(media ftlnandrelocation.MediaObservation, pagesPerBlock int64) error {
	for blockIndex, block := range media.Blocks {
		if len(block.Pages) != int(pagesPerBlock) || block.CompletedErases > media.MaxCompletedErases {
			return fmt.Errorf("%w at block %d page -1", ErrMalformedPhysicalEvidence, blockIndex)
		}
		for pageIndex, page := range block.Pages {
			if len(page.Bytes) != media.PageBytes {
				return fmt.Errorf("%w at block %d page %d: byte width", ErrMalformedPhysicalEvidence, blockIndex, pageIndex)
			}
			if !page.Programmed && !allErased(page.Bytes) {
				return fmt.Errorf("%w at block %d page %d: clear marker with non-erased bytes", ErrMalformedPhysicalEvidence, blockIndex, pageIndex)
			}
		}
	}
	return nil
}

func allErased(data []byte) bool {
	for _, value := range data {
		if value != 0xff {
			return false
		}
	}
	return true
}

func cloneMediaObservation(media ftlnandrelocation.MediaObservation) ftlnandrelocation.MediaObservation {
	copyMedia := media
	if media.Blocks == nil {
		return copyMedia
	}
	copyMedia.Blocks = make([]nandblockerasecuts.Block, len(media.Blocks))
	for blockIndex, block := range media.Blocks {
		copyMedia.Blocks[blockIndex] = block
		copyMedia.Blocks[blockIndex].Pages = make([]nandblockerasecuts.Page, len(block.Pages))
		for pageIndex, page := range block.Pages {
			copyMedia.Blocks[blockIndex].Pages[pageIndex] = page
			copyMedia.Blocks[blockIndex].Pages[pageIndex].Bytes = append([]byte(nil), page.Bytes...)
		}
	}
	return copyMedia
}

func cloneQualifiedOwners(owners []QualifiedOwner) []QualifiedOwner {
	if owners == nil {
		return nil
	}
	result := make([]QualifiedOwner, len(owners))
	for index, owner := range owners {
		result[index] = owner
		result[index].Bytes = append([]byte(nil), owner.Bytes...)
	}
	return result
}

func cloneBlockRoles(blocks []BlockRoles) []BlockRoles {
	if blocks == nil {
		return nil
	}
	result := make([]BlockRoles, len(blocks))
	for index, block := range blocks {
		result[index] = block
		result[index].Pages = append([]PageRoles(nil), block.Pages...)
	}
	return result
}
