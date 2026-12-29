package validator

// The reads a pull request controls. Each hostile file below is paired with
// a control: the same check on an ordinary file in the same place. Nothing is
// patched; the filesystem the checks see is a temporary tree, or a fake passed
// in as their RepoFiles.

import (
	"errors"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"syscall"
	"testing"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// symlink makes a link at root/name, or skips where the host cannot.
func symlink(t *testing.T, root, name, target string) {
	t.Helper()
	path := filepath.Join(root, filepath.FromSlash(name))
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	_ = os.Remove(path)
	if err := os.Symlink(target, path); err != nil {
		t.Skipf("cannot create a symlink here: %v", err)
	}
}

// hostileEntries plant, at name, each thing a scan must refuse. outside holds
// text the scan would flag, so reading it would be visible.
func hostileEntries(outside string) map[string]func(t *testing.T, root, name string) {
	link := func(target string) func(*testing.T, string, string) {
		return func(t *testing.T, root, name string) { symlink(t, root, name, target) }
	}
	return map[string]func(t *testing.T, root, name string){
		"a link to /dev/zero":       link("/dev/zero"),
		"a link to an outside file": link(outside),
		"a symlink loop": func(t *testing.T, root, name string) {
			symlink(t, root, name, filepath.Base(name)+".loop")
			symlink(t, root, name+".loop", filepath.Base(name))
		},
		"a link to a directory": link("."),
		"an oversized file": func(t *testing.T, root, name string) {
			// One byte over the largest cap, and it starts with a violation:
			// a truncating reader would report that instead of the size.
			path := filepath.Join(root, filepath.FromSlash(name))
			writeTree(t, root, map[string]string{name: "sh evidence/run.sh\n"})
			if err := os.Truncate(path, maxRustSourceBytes+1); err != nil {
				t.Fatal(err)
			}
		},
	}
}

func outsideFile(t *testing.T) string {
	t.Helper()
	path := filepath.Join(t.TempDir(), "outside")
	text := "sh evidence/run.sh\ncd ../b && sh BUILD\nOUTSIDE-SECRET\n"
	if err := os.WriteFile(path, []byte(text), 0o644); err != nil {
		t.Fatal(err)
	}
	return path
}

// checkRefused asserts that err names the file as unreadable and shows nothing
// of what is behind it.
func checkRefused(t *testing.T, err error, name string) {
	t.Helper()
	if err == nil {
		t.Fatalf("%s passed a scan that could not read it", name)
	}
	text := err.Error()
	if !strings.Contains(text, name) || !strings.Contains(text, "could not be scanned") &&
		!strings.Contains(text, "cannot be read") {
		t.Errorf("the report does not say %s was not read: %s", name, text)
	}
	if strings.Contains(text, "OUTSIDE-SECRET") || strings.Contains(text, "executes") {
		t.Errorf("the refused file's content was scanned: %s", text)
	}
}

func TestScansRefuseHostileFiles(t *testing.T) {
	scans := map[string]struct {
		file, control string
		run           func(t *testing.T, root string) error
	}{
		"metadata execution": {
			file: "code/packages/lua/a/BUILD", control: "luarocks make\n",
			run: func(t *testing.T, root string) error {
				return ValidateNoExecutedMetadata(hostGit(t, root), root, DiskFiles(root))
			},
		},
		"BUILD-front script": {
			file: "code/packages/lua/a/tools/x.sh", control: "cargo test\n",
			run: func(t *testing.T, root string) error {
				return ValidateBuildFrontInvocations(hostGit(t, root), root, DiskFiles(root), nil)
			},
		},
		"BUILD front": {
			file: "code/packages/lua/a/BUILD", control: "luarocks make\n",
			run: func(t *testing.T, root string) error {
				return ValidateBuildFrontInvocations(hostGit(t, root), root, DiskFiles(root), frontPackages(root, "a"))
			},
		},
	}
	outside := outsideFile(t)
	for scan, c := range scans {
		for hostile, plant := range hostileEntries(outside) {
			t.Run(scan+"/"+hostile, func(t *testing.T) {
				root := t.TempDir()
				writeTree(t, root, map[string]string{c.file: c.control})
				gitAddAll(t, root)
				if err := c.run(t, root); err != nil {
					t.Fatalf("control: an ordinary file was rejected: %v", err)
				}
				plant(t, root, c.file)
				// The index names the path, as a commit of it would.
				checkRefused(t, c.run(t, root), c.file)
			})
		}
	}
}

// A link that stays inside the repository is what the build would run, so the
// scan reads it and reports what it finds; a deleted file is nothing to scan.
func TestScansFollowInternalLinksAndSkipDeletedFiles(t *testing.T) {
	root := t.TempDir()
	writeTree(t, root, map[string]string{
		"code/shared/run.sh":          "sh evidence/run.sh\n",
		"code/packages/lua/a/gone.sh": "cargo test\n",
	})
	symlink(t, root, "code/packages/lua/a/BUILD", "../../../shared/run.sh")
	gitAddAll(t, root)
	if err := os.Remove(filepath.Join(root, "code/packages/lua/a/gone.sh")); err != nil {
		t.Fatal(err)
	}
	err := ValidateNoExecutedMetadata(hostGit(t, root), root, DiskFiles(root))
	if err == nil || !strings.Contains(err.Error(), "code/packages/lua/a/BUILD: executes") ||
		strings.Contains(err.Error(), "gone.sh") {
		t.Fatalf("got %v", err)
	}
}

// fakeFiles answers from memory and records the cap each read was given.
type fakeFiles struct {
	errs   map[string]error
	limits map[string]int
}

func (f fakeFiles) ReadFile(name string, maxBytes int) ([]byte, error) {
	f.limits[name] = maxBytes
	return nil, f.errs[name]
}

// Every read is bounded, Rust sources get the larger cap, and an injected
// refusal is a finding beside whatever else the scan says.
func TestScansUseTheInjectedReader(t *testing.T) {
	root := t.TempDir()
	writeTree(t, root, map[string]string{
		"code/a/BUILD": "", "code/a/x.rs": "", "code/a/y.sh": "", "code/a/z.sh": "",
	})
	gitAddAll(t, root)
	files := fakeFiles{limits: map[string]int{}, errs: map[string]error{
		"code/a/y.sh": fs.ErrPermission,
		"code/a/z.sh": syscall.ENOTDIR,
	}}
	err := ValidateNoExecutedMetadata(hostGit(t, root), root, files)
	if err == nil || !strings.Contains(err.Error(), "code/a/y.sh") || strings.Contains(err.Error(), "z.sh") {
		t.Fatalf("got %v", err)
	}
	for name, want := range map[string]int{
		"code/a/BUILD": 1 << 20, "code/a/x.rs": 16 << 20, "code/a/y.sh": 1 << 20,
	} {
		if files.limits[name] != want {
			t.Errorf("%s was read with cap %d, want %d", name, files.limits[name], want)
		}
	}
}

// The design note on the BUILD lints: a BUILD linked to a sibling package is
// run, so it is linted; one that cannot be read fails instead of linting
// nothing.
func TestBuildLintsReadOrReport(t *testing.T) {
	const bad = "cpanm Test2::V0\n"
	for hostile, plant := range hostileEntries(outsideFile(t)) {
		t.Run(hostile, func(t *testing.T) {
			root := t.TempDir()
			build := "code/packages/perl/a/BUILD"
			writeTree(t, root, map[string]string{build: "prove -l t\n"})
			pkgs := []discovery.Package{{Name: "perl/a", Language: "perl",
				Path: filepath.Join(root, filepath.FromSlash("code/packages/perl/a"))}}
			if err := ValidateBuildFiles(pkgs, emptyGraph(pkgs)); err != nil {
				t.Fatalf("control: %v", err)
			}
			plant(t, root, build)
			checkRefused(t, ValidateBuildFiles(pkgs, emptyGraph(pkgs)), "perl/a/BUILD")
		})
	}

	root := t.TempDir()
	writeTree(t, root, map[string]string{"code/packages/perl/b/BUILD": bad})
	symlink(t, root, "code/packages/perl/a/BUILD", "../b/BUILD")
	pkgs := []discovery.Package{{Name: "perl/a", Language: "perl",
		Path: filepath.Join(root, filepath.FromSlash("code/packages/perl/a"))}}
	err := ValidateBuildFiles(pkgs, emptyGraph(pkgs))
	if err == nil || !strings.Contains(err.Error(), "without --notest") {
		t.Fatalf("a BUILD linked to a sibling was not linted: %v", err)
	}
}

// Manifests the metadata parsers read are refused the same way, once each.
func TestMetadataReadsAreRefused(t *testing.T) {
	root := t.TempDir()
	symlink(t, root, "code/packages/rust/Cargo.toml", "/dev/zero")
	symlink(t, root, ".github/workflows/ci.yml", "/dev/zero")
	symlink(t, root, "code/packages/python/a/pyproject.toml", "/dev/zero")
	symlink(t, root, "code/packages/perl/b/Makefile.PL", "/dev/zero")
	symlink(t, root, "code/packages/perl/b/cpanfile", "/dev/zero")
	var pkgs []discovery.Package
	for _, name := range []string{"rust/a", "rust/b", "python/a", "perl/b"} {
		pkgs = append(pkgs, discovery.Package{Name: name, Language: strings.Split(name, "/")[0],
			Path: filepath.Join(root, "code", "packages", filepath.FromSlash(name))})
	}
	err := ValidateBuildFiles(pkgs, emptyGraph(pkgs))
	if err == nil {
		t.Fatal("unreadable manifests passed")
	}
	for _, name := range []string{"rust/Cargo.toml", "ci.yml", "pyproject.toml", "Makefile.PL", "cpanfile"} {
		if got := strings.Count(err.Error(), name+": cannot be read"); got != 1 {
			t.Errorf("%s reported %d times in: %v", name, got, err)
		}
	}
}

func TestOrphanScanAndNegctlRefuseEscapingBuildFiles(t *testing.T) {
	outside := outsideFile(t)
	root := t.TempDir()
	build := "code/packages/rust/a/BUILD"
	writeTree(t, root, map[string]string{build: "cargo test\n", "code/packages/rust/a/Cargo.toml": "[package]\n"})
	pkgs := []discovery.Package{{Name: "rust/a", Path: filepath.Join(root, "code", "packages", "rust", "a")}}
	if err := errors.Join(ValidateNoOrphanCrates(root), ValidateNegctlUsersDeclarePython(root, pkgs)); err != nil {
		t.Fatalf("control: %v", err)
	}
	symlink(t, root, build, outside)
	for name, err := range map[string]error{
		"orphans": ValidateNoOrphanCrates(root),
		"negctl":  ValidateNegctlUsersDeclarePython(root, pkgs),
	} {
		if err == nil || !strings.Contains(err.Error(), "escapes") {
			t.Errorf("%s: got %v", name, err)
		}
	}
}

// A package may hold a directory called "code"; reads stay rooted at the
// repository. Without any "code" directory, at the packages' common parent.
func TestValidationRoot(t *testing.T) {
	at := func(paths ...string) string {
		var pkgs []discovery.Package
		for _, path := range paths {
			pkgs = append(pkgs, discovery.Package{Path: filepath.FromSlash(path)})
		}
		return filepath.ToSlash(validationRoot(pkgs))
	}
	for name, c := range map[string]struct{ got, want string }{
		"nested code":    {at("/r/code/programs/x/code/y", "/r/code/packages/go/z"), "/r"},
		"no code at all": {at("/t/one/a", "/t/two/b"), "/t"},
		"one package":    {at("/t/one/a"), "/t/one"},
	} {
		if c.got != c.want {
			t.Errorf("%s: got %q, want %q", name, c.got, c.want)
		}
	}
}

func emptyGraph(packages []discovery.Package) *directedgraph.Graph {
	graph := directedgraph.New()
	for _, pkg := range packages {
		graph.AddNode(pkg.Name)
	}
	return graph
}

// gitAddAll makes root a repository whose index names everything in it.
func gitAddAll(t *testing.T, root string) {
	t.Helper()
	for _, args := range [][]string{{"init", "-q"}, {"add", "."}} {
		cmd := exec.Command("git", args...)
		cmd.Dir = root
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v: %s", args, err, out)
		}
	}
}
