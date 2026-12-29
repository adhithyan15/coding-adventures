package adjpkg

import (
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func tree(t *testing.T, files ...string) string {
	t.Helper()
	root := t.TempDir()
	for _, name := range files {
		path := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("{}\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	return root
}

func TestBuildableManifestsPass(t *testing.T) {
	root := tree(t,
		"code/packages/adj/facts/physics/BUILD",
		"code/packages/adj/facts/physics/adj-package.json",
		"code/packages/adj/medicine/cns/infection/BUILD_windows",
		"code/packages/adj/medicine/cns/infection/BUILD_mac_and_linux",
		"code/packages/adj/medicine/cns/infection/adj-package.json",
	)
	if err := CheckLocations(root, nil); err != nil {
		t.Fatal(err)
	}
}

// Each case is a manifest discovery would pass over or misname without a word.
func TestUnbuildableManifestsAreRefused(t *testing.T) {
	const build = "BUILD"
	for _, test := range []struct{ manifest, extra, reason string }{
		{"code/packages/adj/facts/build/adj-package.json", "code/packages/adj/facts/build/" + build, `skips "build"`},
		{"code/packages/adj/facts/target/adj-package.json", "", `skips "target"`},
		{"code/packages/adj/vendor/x/adj-package.json", "", `skips "vendor"`},
		{"code/packages/adj/facts/specs/adj-package.json", "", `skips "specs"`},
		{"code/specs/data/x/adj-package.json", "", `skips "specs"`},
		{"code/packages/adj/facts/programs/adj-package.json", "code/packages/adj/facts/programs/" + build, `"programs" is read`},
		{"code/packages/adj/packages/x/adj-package.json", "code/packages/adj/packages/x/" + build, `"packages" is read`},
		{"code/programs/adj/x/adj-package.json", "code/programs/adj/x/" + build, "only below"},
		{"code/packages/rust/x/adj-package.json", "code/packages/rust/x/" + build, "only below"},
		{"code/packages/adj/adj-package.json", "code/packages/adj/" + build, "only below"},
		{"code/packages/adj/facts/a/adj-package.json", "code/packages/adj/facts/" + build, "nested inside the package at code/packages/adj/facts"},
		{"code/packages/adj/facts/a/adj-package.json", "", "no BUILD file"},
		{"code/packages/adj/facts/a/adj-package.json", "code/packages/adj/facts/a/BUILD_windows", "linux would run"},
		{"code/packages/adj/facts/a/adj-package.json", "code/packages/adj/facts/a/BUILD_mac", "linux would run"},
		{"code/packages/adj/facts/a/adj-package.json", "code/packages/adj/facts/a/BUILD_mac_and_linux", "windows would run"},
		{"code/packages/adj/facts/a/Adj-Package.json", "code/packages/adj/facts/a/" + build, "must be spelled"},
	} {
		t.Run(test.manifest+" "+test.reason, func(t *testing.T) {
			files := []string{test.manifest}
			if test.extra != "" {
				files = append(files, test.extra)
			}
			root := tree(t, files...)
			listed := func() ([]string, error) {
				// The list covers only what lies outside the walked ADJ tree
				// in these cases, as git would report it.
				return []string{test.manifest, "code/deleted/adj-package.json"}, nil
			}
			for label, list := range map[string]Lister{"walk": nil, "listed": listed} {
				err := CheckLocations(root, list)
				var unbuildable *UnbuildableError
				if !errors.As(err, &unbuildable) || len(unbuildable.Problems) != 1 {
					t.Fatalf("%s: err = %v, want one problem", label, err)
				}
				for _, want := range []string{UnbuildableCode, test.manifest, test.reason} {
					if !strings.Contains(err.Error(), want) {
						t.Errorf("%s: %q lacks %q", label, err, want)
					}
				}
			}
		})
	}
}

// Without a version-control view the check must still see everything.
func TestFailingListerFallsBackToAFullWalk(t *testing.T) {
	root := tree(t, "code/specs/data/x/adj-package.json")
	broken := func() ([]string, error) { return nil, errors.New("no git") }
	if err := CheckLocations(root, broken); err == nil {
		t.Fatal("a broken lister hid the manifest")
	}
}

// With a list, dependency and build output outside the ADJ tree is not source.
func TestUnlistedOutputOutsideTheAdjTreeIsIgnored(t *testing.T) {
	root := tree(t, "code/packages/rust/x/target/debug/adj-package.json")
	empty := func() ([]string, error) { return nil, nil }
	if err := CheckLocations(root, empty); err != nil {
		t.Fatal(err)
	}
}

func TestSymlinkInTheAdjTreeIsRefused(t *testing.T) {
	root := tree(t, "elsewhere/BUILD", "code/packages/adj/facts/keep")
	if err := os.Symlink(filepath.Join(root, "elsewhere"), filepath.Join(root, "code", "packages", "adj", "facts", "linked")); err != nil {
		t.Skipf("symbolic links unavailable: %v", err)
	}
	err := CheckLocations(root, nil)
	if err == nil || !strings.Contains(err.Error(), "code/packages/adj/facts/linked") {
		t.Fatalf("err = %v", err)
	}
}

// With no listing the tree is walked, and a walk does not enter a linked
// directory: a linked root, or a linked code/, must not mean "nothing found".
func TestLinkedRootAndLinkedCodeDirectoryAreStillChecked(t *testing.T) {
	const manifest = "code/packages/adj/facts/a/adj-package.json"
	real := tree(t, manifest)
	for _, linked := range []string{"", "code"} {
		link := filepath.Join(t.TempDir(), "link")
		if linked != "" {
			link = filepath.Join(t.TempDir(), linked)
		}
		if err := os.Symlink(filepath.Join(real, linked), link); err != nil {
			t.Skipf("cannot create a symbolic link: %v", err)
		}
		root := link
		if linked != "" {
			root = filepath.Dir(link)
		}
		var unbuildable *UnbuildableError
		if err := CheckLocations(root, nil); !errors.As(err, &unbuildable) || !strings.Contains(err.Error(), manifest) {
			t.Fatalf("linked %q: err = %v, want a refusal naming %s", linked, err, manifest)
		}
	}
}

func TestMissingRootIsAnError(t *testing.T) {
	if err := CheckLocations(filepath.Join(t.TempDir(), "absent"), nil); err == nil {
		t.Fatal("want an error")
	}
}
