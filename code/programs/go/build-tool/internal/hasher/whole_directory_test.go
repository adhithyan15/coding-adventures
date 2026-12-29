package hasher

import (
	"os"
	"path/filepath"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

func wholeDirectoryPackage(t *testing.T, root, relative, language, name string) discovery.Package {
	t.Helper()
	dir := filepath.Join(root, filepath.FromSlash(relative))
	writeWhole(t, dir, "BUILD", "echo ok\n")
	return discovery.Package{Name: name, Language: language, Path: dir}
}

func writeWhole(t *testing.T, dir, relative, text string) {
	t.Helper()
	path := filepath.Join(dir, filepath.FromSlash(relative))
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
		t.Fatal(err)
	}
}

// Every file of an AWK or fixture package counts, whatever its suffix.
func TestAwkAndFixturePackagesHashEveryFile(t *testing.T) {
	root := t.TempDir()
	if err := os.Mkdir(filepath.Join(root, ".git"), 0o755); err != nil {
		t.Fatal(err)
	}
	for _, pkg := range []discovery.Package{
		wholeDirectoryPackage(t, root, "code/packages/awk/demo", "awk", "awk/demo"),
		wholeDirectoryPackage(t, root, "code/programs/awk/demo", "awk", "awk/programs/demo"),
		wholeDirectoryPackage(t, root, "code/fixtures/area/demo", "unknown", "unknown/demo"),
	} {
		hash := func() string {
			got, err := HashPackage(pkg)
			if err != nil {
				t.Fatalf("%s: %v", pkg.Name, err)
			}
			return got
		}
		previous := hash()
		for _, file := range []string{"src/a.awk", "tests/data.bin", "vectors.json"} {
			writeWhole(t, pkg.Path, file, pkg.Name)
			if next := hash(); next == previous {
				t.Fatalf("%s: adding %s did not change the hash", pkg.Name, file)
			} else {
				previous = next
			}
		}
		// Build output is not input.
		writeWhole(t, pkg.Path, "target/out", "x")
		if hash() != previous {
			t.Fatalf("%s: build output changed the hash", pkg.Name)
		}
	}
}

// A link is refused rather than skipped.
func TestWholeDirectoryPackagesRefuseSymlinks(t *testing.T) {
	root := t.TempDir()
	if err := os.Mkdir(filepath.Join(root, ".git"), 0o755); err != nil {
		t.Fatal(err)
	}
	pkg := wholeDirectoryPackage(t, root, "code/fixtures/area/demo", "unknown", "unknown/demo")
	writeWhole(t, root, "elsewhere/data", "x")
	// Control: a linked build output directory is not an input.
	if err := os.Symlink(filepath.Join(root, "elsewhere"), filepath.Join(pkg.Path, "target")); err != nil {
		t.Skipf("symlinks are unavailable: %v", err)
	}
	if _, err := HashPackage(pkg); err != nil {
		t.Fatal(err)
	}
	// The package itself is a self-link, `linked -> .`: a walk that followed
	// it would never end.
	for _, target := range []string{"elsewhere", "elsewhere/data", "code/fixtures/area/demo"} {
		link := filepath.Join(pkg.Path, "linked")
		if err := os.Symlink(filepath.Join(root, filepath.FromSlash(target)), link); err != nil {
			t.Fatal(err)
		}
		if got, err := HashPackage(pkg); err == nil {
			t.Fatalf("a link to %s hashed to %s", target, got)
		}
		if err := os.Remove(link); err != nil {
			t.Fatal(err)
		}
	}
}

// The negative control: anything else unclassified is still refused.
func TestUnclassifiedPackagesAreStillRefused(t *testing.T) {
	root := t.TempDir()
	if err := os.Mkdir(filepath.Join(root, ".git"), 0o755); err != nil {
		t.Fatal(err)
	}
	outside := t.TempDir() // a fixtures-like path with no repository
	for _, pkg := range []discovery.Package{
		wholeDirectoryPackage(t, root, "code/packages/cobol/demo", "unknown", "unknown/demo"),
		wholeDirectoryPackage(t, root, "code/other/demo", "unknown", "unknown/demo"),
		wholeDirectoryPackage(t, root, "tools/code-fixtures/demo", "unknown", "unknown/demo"),
		wholeDirectoryPackage(t, outside, "code/fixtures/demo", "unknown", "unknown/demo"),
		wholeDirectoryPackage(t, root, "code/packages/python/demo", "awk", "awk/demo"),
	} {
		if got, err := HashPackage(pkg); err == nil {
			t.Fatalf("%s hashed to %s", pkg.Path, got)
		}
	}
}
