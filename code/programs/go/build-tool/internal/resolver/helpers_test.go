package resolver

// The package's tests build fixtures in temporary directories and ask the
// resolver about them. These helpers give them what production gets from the
// command: the same bounded disk reader, here rooted at the volume that holds
// the temporary directory so that any fixture lies inside it.

import (
	"os"
	"path/filepath"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/validator"
)

var testRoot = filepath.VolumeName(os.TempDir()) + string(filepath.Separator)

func diskManifests() *manifests {
	return newManifests(testRoot, validator.DiskFiles(testRoot))
}

// ResolveDependencies is the build graph alone.
func ResolveDependencies(packages []discovery.Package) (*directedgraph.Graph, error) {
	graph, _, err := ResolveWithTestTriggers(packages)
	return graph, err
}

// ResolveWithTestTriggers resolves an unfiltered package list.
func ResolveWithTestTriggers(packages []discovery.Package) (*directedgraph.Graph, TestTriggers, error) {
	return ResolveWithTestTriggersAgainst(testRoot, validator.DiskFiles(testRoot), packages, packages)
}

// BuildKnownNames is the name table over every language at once.
func BuildKnownNames(packages []discovery.Package) map[string]string {
	return diskManifests().buildKnownNamesForLanguage(packages, "")
}

func newTriggerWalk(known []discovery.Package) *triggerWalk {
	return newTriggerWalkWithSnapshots(known, diskManifests().newCargoManifestSnapshots(nil))
}

func resolveTestTriggers(packages, known []discovery.Package) (TestTriggers, error) {
	snapshots := diskManifests().newCargoManifestSnapshots(nil)
	if err := snapshots.prepareSelected(packages); err != nil {
		return nil, err
	}
	return resolveTestTriggersWithSnapshots(packages, known, snapshots)
}
