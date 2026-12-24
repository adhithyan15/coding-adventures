package discovery

import (
	"errors"
	"slices"
	"testing"
)

// ADJ rulebook packages (code/specs/ADJ-PACKAGES.md §7) live two or more
// directories below code/packages/adj, and the same last segment recurs across
// namespaces. These tests use stub packages only.

func packageNames(packages []Package) []string {
	names := make([]string, 0, len(packages))
	for _, pkg := range packages {
		names = append(names, pkg.Name)
	}
	return names
}

func TestDiscoverAdjPackagesNamedByWholePath(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"code/packages/adj/facts/physics/BUILD":          "echo facts",
		"code/packages/adj/formulas/physics/BUILD":       "echo formulas",
		"code/packages/adj/medicine/cns/infection/BUILD": "echo three segments",
		// A namespace or name that spells another language must not change
		// the bucket.
		"code/packages/adj/facts/python/BUILD": "echo still adj",
		// A library package in another bucket keeps its basename identity.
		"code/packages/python/physics/BUILD": "echo python",
	})

	packages := mustDiscoverPackages(t, root)
	want := []string{
		"adj/facts/physics",
		"adj/facts/python",
		"adj/formulas/physics",
		"adj/medicine/cns/infection",
		"python/physics",
	}
	if got := packageNames(packages); !slices.Equal(got, want) {
		t.Fatalf("names = %v, want %v", got, want)
	}
	for _, pkg := range packages {
		wantLanguage := "adj"
		if pkg.Name == "python/physics" {
			wantLanguage = "python"
		}
		if pkg.Language != wantLanguage {
			t.Errorf("%s language = %q, want %q", pkg.Name, pkg.Language, wantLanguage)
		}
	}
}

// Negative control: the identical nested layout in a bucket that is still named
// by basename collides. This is what every adj/<ns>/<name> pair sharing a last
// segment would do without whole-path naming.
func TestBasenameNamingCollidesOnTheSameNestedLayout(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"code/packages/python/facts/physics/BUILD":    "echo facts",
		"code/packages/python/formulas/physics/BUILD": "echo formulas",
	})

	_, err := DiscoverPackages(root)
	var duplicate *DuplicatePackageIdentityError
	if !errors.As(err, &duplicate) || duplicate.Package != "python/physics" {
		t.Fatalf("err = %v, want DUPLICATE_PACKAGE_IDENTITY for python/physics", err)
	}
}
