package resolver

import (
	"errors"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"strings"
	"syscall"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/validator"
)

// refusing is a RepoFiles that answers err for every file named base, and
// reads everything else from disk.
type refusing struct {
	RepoFiles
	base string
	err  error
}

func (r refusing) ReadFile(name string, maxBytes int) ([]byte, error) {
	if path.Base(name) == r.base {
		return nil, r.err
	}
	return r.RepoFiles.ReadFile(name, maxBytes)
}

// Every manifest the resolver reads must fail the resolution when it is there
// and refused, and must still count as absent when it is not there.
func TestARefusedManifestIsNotAnAbsentOne(t *testing.T) {
	for _, c := range []struct{ language, manifest string }{
		{"python", "pyproject.toml"},
		{"ruby", "demo.gemspec"},
		{"go", "go.mod"},
		{"typescript", "package.json"},
		{"dart", "pubspec.yaml"},
		{"rust", "Cargo.toml"},
		{"elixir", "mix.exs"},
		{"lua", "demo.rockspec"},
		{"perl", "cpanfile"},
		{"perl", "Makefile.PL"},
		{"swift", "Package.swift"},
		{"haskell", "demo.cabal"},
		{"ocaml", "demo.opam"},
		{"ocaml", "dune"},
		{"java", "settings.gradle.kts"},
		{"csharp", "demo.csproj"},
		{"mosaic", "mosaic-package.toml"},
	} {
		t.Run(c.manifest, func(t *testing.T) {
			root := t.TempDir()
			directory := filepath.Join(root, "code", "packages", c.language, "demo")
			if err := os.MkdirAll(directory, 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(directory, c.manifest), nil, 0o644); err != nil {
				t.Fatal(err)
			}
			packages := []discovery.Package{{Name: c.language + "/demo", Path: directory, Language: c.language}}
			resolve := func(err error) error {
				files := refusing{validator.DiskFiles(root), c.manifest, err}
				_, _, got := ResolveWithTestTriggersAgainst(root, files, packages, packages)
				return got
			}
			for _, refusal := range []error{fs.ErrPermission, syscall.ELOOP, errors.New("path escapes from parent")} {
				got := resolve(refusal)
				if got == nil || !strings.Contains(got.Error(), c.manifest) || !strings.Contains(got.Error(), refusal.Error()) {
					t.Errorf("refused with %v: got %v", refusal, got)
				}
			}
			for _, missing := range []error{fs.ErrNotExist, syscall.ENOTDIR} {
				// Cargo and Mosaic look for themselves before reading, so a
				// file that vanishes between the two is an error there.
				if c.language == "rust" || c.language == "mosaic" {
					continue
				}
				if got := resolve(missing); got != nil {
					t.Errorf("absent (%v): got %v", missing, got)
				}
			}
		})
	}
}

// The same through the real reader: what a pull request can actually commit.
func TestResolutionRefusesHostileManifests(t *testing.T) {
	outside := filepath.Join(t.TempDir(), "secret")
	if err := os.WriteFile(outside, []byte("[project]\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	for name, plant := range map[string]func(manifest string) error{
		"a way out of the repository": func(manifest string) error { return os.Symlink(outside, manifest) },
		"a loop":                      func(manifest string) error { return os.Symlink("pyproject.toml", manifest) },
		"a directory":                 func(manifest string) error { return os.Mkdir(manifest, 0o755) },
		"one byte too many": func(manifest string) error {
			return os.WriteFile(manifest, make([]byte, maxManifestBytes+1), 0o644)
		},
	} {
		t.Run(name, func(t *testing.T) {
			root := t.TempDir()
			directory := filepath.Join(root, "code", "packages", "python", "demo")
			if err := os.MkdirAll(directory, 0o755); err != nil {
				t.Fatal(err)
			}
			if err := plant(filepath.Join(directory, "pyproject.toml")); err != nil {
				t.Skipf("cannot create this here: %v", err)
			}
			packages := []discovery.Package{{Name: "python/demo", Path: directory, Language: "python"}}
			_, _, err := ResolveWithTestTriggersAgainst(root, validator.DiskFiles(root), packages, packages)
			var refused *MetadataReadError
			if !errors.As(err, &refused) || refused.Code != metadataUnreadable ||
				refused.Manifest != "code/packages/python/demo/pyproject.toml" || errors.Unwrap(refused) == nil {
				t.Fatalf("got %v", err)
			}
		})
	}
}

// The exemption ledger is read by the Cargo trigger walk, not by a parser.
func TestARefusedExemptionLedgerFailsTheResolution(t *testing.T) {
	root := t.TempDir()
	for name, text := range map[string]string{
		".git/HEAD":                          "",
		"code/packages/rust/demo/Cargo.toml": "[package]\nname = \"demo\"\n[dev-dependencies]\nhelper = { path = \"../../../helper\" }\n",
		"code/helper/Cargo.toml":             "[package]\nname = \"helper\"\n",
		"code/" + "BUILD-EXEMPTIONS":         "EXCLUDED code/helper # a fixture\n",
	} {
		file := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(file), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(file, []byte(text), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	packages := []discovery.Package{{Name: "rust/demo", Path: filepath.Join(root, "code", "packages", "rust", "demo"), Language: "rust"}}
	if _, _, err := ResolveWithTestTriggersAgainst(root, validator.DiskFiles(root), packages, packages); err != nil {
		t.Fatalf("control: %v", err)
	}
	files := refusing{validator.DiskFiles(root), "BUILD-EXEMPTIONS", fs.ErrPermission}
	_, _, err := ResolveWithTestTriggersAgainst(root, files, packages, packages)
	if err == nil {
		t.Fatal("a refused ledger was accepted")
	}
}

// Cargo path dependencies are followed through physical directories, which lie
// outside the spelling of a root that is itself a symlink.
func TestManifestsAreFoundUnderASymlinkedRoot(t *testing.T) {
	real := t.TempDir()
	link := filepath.Join(t.TempDir(), "checkout")
	if err := os.Symlink(real, link); err != nil {
		t.Skipf("cannot create a symlink here: %v", err)
	}
	if err := os.WriteFile(filepath.Join(real, "go.mod"), []byte("module m\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	m := newManifests(link, validator.DiskFiles(link))
	physical, err := realDirectory(real)
	if err != nil {
		t.Fatal(err)
	}
	for _, spelling := range []string{link, physical} {
		if data, found := m.read(filepath.Join(spelling, "go.mod")); !found || string(data) != "module m\n" {
			t.Errorf("%s: got %q, %v, %v", spelling, data, found, m.err())
		}
	}
	if _, found := m.read(filepath.Join(physical, "..", "elsewhere")); found || m.err() == nil {
		t.Errorf("a path outside the repository: %v", m.err())
	}
}
