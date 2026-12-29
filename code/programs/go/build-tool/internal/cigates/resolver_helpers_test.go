package cigates

import (
	"os"
	"path/filepath"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/validator"
)

// The resolver reads through the repository reader it is given. Tests work in
// temporary directories as well as the checkout, so these helpers give it the
// production disk reader rooted at the volume that holds both.
var resolverTestRoot = filepath.VolumeName(os.TempDir()) + string(filepath.Separator)

func resolveAgainst(packages, known []discovery.Package) (*directedgraph.Graph, resolver.TestTriggers, error) {
	return resolver.ResolveWithTestTriggersAgainst(resolverTestRoot, validator.DiskFiles(resolverTestRoot), packages, known)
}

func resolveDependencies(packages []discovery.Package) (*directedgraph.Graph, error) {
	graph, _, err := resolveAgainst(packages, packages)
	return graph, err
}
