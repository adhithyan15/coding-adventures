package hasher

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// adjFixture writes a stub ADJ package inside a throwaway repository and
// returns the discovered-package value for it.
func adjFixture(t *testing.T) discovery.Package {
	t.Helper()
	root := makeFixture(t, map[string]string{
		".git/HEAD":                                                  "ref: refs/heads/main\n",
		"code/packages/adj/facts/physics/BUILD":                      "echo ok\n",
		"code/packages/adj/facts/physics/adj-package.json":           "{}\n",
		"code/packages/adj/facts/physics/adj-lock.json":              "{}\n",
		"code/packages/adj/facts/physics/required_capabilities.json": "[]\n",
		"code/packages/adj/facts/physics/units.adj":                  "% units\n",
		"code/packages/adj/facts/physics/units.query.adj":            "% query\n",
		"code/packages/adj/facts/physics/tests/bad/adj-lock.json":    "{}\n",
		"code/packages/adj/facts/physics/README.md":                  "readme\n",
		"code/packages/adj/facts/physics/CHANGELOG.d/_meta.md":       "log\n",
	})
	return discovery.Package{
		Name:     "adj/facts/physics",
		Path:     filepath.Join(root, "code", "packages", "adj", "facts", "physics"),
		Language: "adj",
	}
}

func rewrite(t *testing.T, pkg discovery.Package, name, content string) {
	t.Helper()
	path := filepath.Join(pkg.Path, filepath.FromSlash(name))
	if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
		t.Fatal(err)
	}
}

func TestAdjPackageHashTracksItsInputs(t *testing.T) {
	for _, name := range []string{
		"BUILD",
		"adj-package.json",
		"adj-lock.json",
		"required_capabilities.json",
		"units.adj",
		"units.query.adj",
		"tests/bad/adj-lock.json",
		"added.adj",
	} {
		t.Run(name, func(t *testing.T) {
			pkg := adjFixture(t)
			before := mustHashPackage(t, pkg)
			content := "changed\n"
			if name == "adj-package.json" {
				content = `{"version":"2"}` // an unreadable manifest is refused
			}
			rewrite(t, pkg, name, content)
			if after := mustHashPackage(t, pkg); after == before {
				t.Fatalf("hash did not change when %s changed", name)
			}
		})
	}
}

func TestAdjPackageHashIgnoresUnrelatedFiles(t *testing.T) {
	for _, name := range []string{"README.md", "CHANGELOG.d/_meta.md"} {
		t.Run(name, func(t *testing.T) {
			pkg := adjFixture(t)
			before := mustHashPackage(t, pkg)
			rewrite(t, pkg, name, "changed\n")
			if after := mustHashPackage(t, pkg); after != before {
				t.Fatalf("hash changed when unrelated %s changed", name)
			}
		})
	}
}

func TestAdjSourceEvidenceAndPackageRoot(t *testing.T) {
	const root = "code/packages/adj/facts/physics"
	for _, name := range []string{"units.adj", "adj-package.json", "adj-lock.json"} {
		if !MatchesGovernedSourceEvidence("adj", root, root+"/"+name) {
			t.Errorf("%s is not source evidence", name)
		}
	}
	if MatchesGovernedSourceEvidence("adj", root, root+"/README.md") {
		t.Error("README.md is source evidence")
	}

	// A package outside a canonical checkout derives its root from the whole
	// identity, not from two segments.
	got, err := repositoryRelativePackagePath(discovery.Package{
		Name: "adj/facts/physics", Path: t.TempDir(), Language: "adj",
	})
	if err != nil || got != root {
		t.Fatalf("path = %q, %v; want %q", got, err, root)
	}
	if _, err := repositoryRelativePackagePath(discovery.Package{
		Name: "adj/../physics", Path: t.TempDir(), Language: "adj",
	}); err == nil {
		t.Fatal("traversing identity was accepted")
	}
	// The whole-path fallback belongs to adj alone.
	if _, err := repositoryRelativePackagePath(discovery.Package{
		Name: "python/facts/physics", Path: t.TempDir(), Language: "python",
	}); err == nil {
		t.Fatal("three-segment python identity was accepted")
	}
}

// Golden files are inputs whether or not the manifest lists them, and listed
// files are inputs wherever they sit.
func TestAdjPackageHashTracksGoldenAndListedFiles(t *testing.T) {
	const manifest = `{"files":["units.adj","expected.json","README.md","target/table.txt"]}`
	for _, name := range []string{
		"expected.json",          // listed golden file
		"units.query.out.txt",    // unlisted golden file
		"tests/golden/units.csv", // unlisted, nested, another suffix
		"README.md",              // documentation, but listed
		"target/table.txt",       // listed, below a skipped directory name
	} {
		t.Run(name, func(t *testing.T) {
			pkg := adjFixture(t)
			for _, file := range []string{"expected.json", "units.query.out.txt", "tests/golden/units.csv", "target/table.txt"} {
				path := filepath.Join(pkg.Path, filepath.FromSlash(file))
				if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
					t.Fatal(err)
				}
				rewrite(t, pkg, file, "golden\n")
			}
			rewrite(t, pkg, "adj-package.json", manifest)
			before := mustHashPackage(t, pkg)
			rewrite(t, pkg, name, "changed\n")
			if after := mustHashPackage(t, pkg); after == before {
				t.Fatalf("hash did not change when %s changed", name)
			}
		})
	}
}

// A manifest that cannot be honoured stops the hash instead of shortening it.
func TestAdjPackageHashRefusesBadManifest(t *testing.T) {
	for label, manifest := range map[string]string{
		"missing listed file": `{"files":["gone.json"]}`,
		"escaping path":       `{"files":["../../secret.json"]}`,
		"absolute path":       `{"files":["/etc/hosts"]}`,
		"directory":           `{"files":["tests"]}`,
		"duplicate key":       `{"files":["gone.json"],"files":[]}`,
		"not a list":          `{"files":"units.adj"}`,
		"not json":            `files`,
		"trailing data":       `{} {}`,
	} {
		t.Run(label, func(t *testing.T) {
			pkg := adjFixture(t)
			rewrite(t, pkg, "adj-package.json", manifest)
			if _, err := HashPackage(pkg); err == nil {
				t.Fatalf("manifest %s was accepted", manifest)
			}
		})
	}
}
