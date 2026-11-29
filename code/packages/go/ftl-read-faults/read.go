// Package ftlreadfaults reports when a logical page's current physical owner
// has become permanently unreadable in service.
package ftlreadfaults

import (
	"errors"
	"fmt"

	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

var (
	ErrGeometryMismatch  = errors.New("read-fault profile does not match an erase-block device")
	ErrLossClaimStale    = errors.New("loss claim no longer identifies the current owner")
	ErrLossBlockReadable = errors.New("loss claim owner is currently readable")
)

// UnavailableOwner identifies the logical value and current physical page
// whose erase block is permanently unavailable for reads.
type UnavailableOwner struct {
	Logical  int64
	Physical int64
}

// BlockFaultReport describes the current logical owners affected by an
// unavailable physical block. An unavailable block may have no current owners.
type BlockFaultReport struct {
	Unavailable bool
	Owners      []UnavailableOwner
}

// LossClaim binds one unavailable owner to its exact process-local
// publication identity. The identity cannot be constructed or altered by
// callers.
type LossClaim struct {
	observation ftlnandrelocation.OwnerObservation
}

// Owner returns the logical and physical coordinates captured by the claim.
func (claim LossClaim) Owner() UnavailableOwner {
	return UnavailableOwner{
		Logical:  claim.observation.Owner.Logical,
		Physical: claim.observation.Owner.Physical,
	}
}

func (owner UnavailableOwner) Error() string {
	return fmt.Sprintf("logical page %d is owned by unavailable physical page %d", owner.Logical, owner.Physical)
}

func (UnavailableOwner) Unwrap() error {
	return nandinservicereadfaults.ErrBlockUnavailable
}

// Read checks the current owner against the in-service failure profile. It
// leaves both immutable inputs untouched and returns the device's detached
// bytes when the owner remains readable.
func Read(
	device ftlnandrelocation.Device,
	faults nandinservicereadfaults.Profile,
	logical int64,
) ([]byte, bool, error) {
	_, pagesPerBlock, err := matchingGeometry(device, faults)
	if err != nil {
		return nil, false, err
	}

	physical, present, err := device.Lookup(logical)
	if err != nil {
		return nil, false, err
	}
	if !present {
		return nil, false, nil
	}

	if err := checkPhysicalRead(faults, physical, pagesPerBlock); err != nil {
		if errors.Is(err, nandinservicereadfaults.ErrBlockUnavailable) {
			return nil, false, UnavailableOwner{Logical: logical, Physical: physical}
		}
		return nil, false, err
	}

	return device.Read(logical)
}

// ReportBlock returns the current logical owners of a permanently unreadable
// block. It queries metadata only and does not read page payloads.
func ReportBlock(
	device ftlnandrelocation.Device,
	faults nandinservicereadfaults.Profile,
	block int64,
) (BlockFaultReport, error) {
	blocks, _, err := matchingGeometry(device, faults)
	if err != nil {
		return BlockFaultReport{}, err
	}
	if block < 0 || block >= int64(blocks) {
		return BlockFaultReport{}, ftlnandrelocation.ErrInvalidBlockIndex
	}
	checkErr := faults.CheckRead(int(block), 0)
	if checkErr == nil {
		return BlockFaultReport{}, nil
	}
	if !errors.Is(checkErr, nandinservicereadfaults.ErrBlockUnavailable) {
		return BlockFaultReport{}, checkErr
	}

	// The paired geometry and signed-range checks above make this safe to
	// narrow and query against the device's metadata map.
	pageOwners, err := device.OwnersInBlock(block)
	if err != nil {
		return BlockFaultReport{}, err
	}
	owners := make([]UnavailableOwner, len(pageOwners))
	for index, owner := range pageOwners {
		owners[index] = UnavailableOwner{Logical: owner.Logical, Physical: owner.Physical}
	}
	return BlockFaultReport{Unavailable: true, Owners: owners}, nil
}

// PrepareLoss captures the exact current owner when its physical block is
// marked permanently unavailable. It queries only owner and fault metadata.
func PrepareLoss(
	device ftlnandrelocation.Device,
	faults nandinservicereadfaults.Profile,
	logical int64,
) (LossClaim, bool, error) {
	_, pagesPerBlock, err := matchingGeometry(device, faults)
	if err != nil {
		return LossClaim{}, false, err
	}
	observation, present, err := device.ObserveOwner(logical)
	if err != nil || !present {
		return LossClaim{}, false, err
	}
	owner := observation.Owner
	if err := checkPhysicalRead(faults, owner.Physical, pagesPerBlock); err != nil {
		if errors.Is(err, nandinservicereadfaults.ErrBlockUnavailable) {
			return LossClaim{observation: observation}, true, nil
		}
		return LossClaim{}, false, err
	}
	return LossClaim{}, false, nil
}

// ValidateLoss rechecks the exact current publication before checking whether
// its current physical block remains unavailable.
func ValidateLoss(
	device ftlnandrelocation.Device,
	faults nandinservicereadfaults.Profile,
	claim LossClaim,
) error {
	_, pagesPerBlock, err := matchingGeometry(device, faults)
	if err != nil {
		return err
	}
	if !device.MatchesOwner(claim.observation) {
		return ErrLossClaimStale
	}
	owner := claim.observation.Owner
	if err := checkPhysicalRead(faults, owner.Physical, pagesPerBlock); err != nil {
		if errors.Is(err, nandinservicereadfaults.ErrBlockUnavailable) {
			return nil
		}
		return err
	}
	return ErrLossBlockReadable
}

// ApplyLoss validates one sealed claim against these exact immutable inputs,
// then invalidates only that publication in the returned device value.
func ApplyLoss(
	device ftlnandrelocation.Device,
	faults nandinservicereadfaults.Profile,
	claim LossClaim,
) (ftlnandrelocation.Device, error) {
	if err := ValidateLoss(device, faults, claim); err != nil {
		return device, err
	}
	return device.InvalidateOwner(claim.observation)
}

// matchingGeometry preserves the shared profile-before-device validation
// order used by Read and ReportBlock.
func matchingGeometry(
	device ftlnandrelocation.Device,
	faults nandinservicereadfaults.Profile,
) (blocks, pagesPerBlock int, err error) {
	blocks, pagesPerBlock = faults.Geometry()
	if blocks == 0 || pagesPerBlock == 0 {
		return 0, 0, nandinservicereadfaults.ErrUnconfigured
	}
	geometry := device.ReclamationSnapshot()
	if geometry.PagesPerBlock != int64(pagesPerBlock) || len(geometry.Blocks) != blocks {
		return 0, 0, ErrGeometryMismatch
	}
	return blocks, pagesPerBlock, nil
}

// checkPhysicalRead derives the fault-profile address from a validated
// current physical owner and its matching positive geometry.
func checkPhysicalRead(
	faults nandinservicereadfaults.Profile,
	physical int64,
	pagesPerBlock int,
) error {
	block := int(physical / int64(pagesPerBlock))
	page := int(physical % int64(pagesPerBlock))
	return faults.CheckRead(block, page)
}
