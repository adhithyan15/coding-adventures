package main

// Type changes through the port (change_kinds.go). The port reports git's
// T as Modified; the host's work-tree check must keep a metadata file that
// became a symlink propagating, as git's T did.

import (
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"runtime"
	"slices"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitdiff"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
)

func symlinkOrSkip(t *testing.T, target, link string) {
	t.Helper()
	if runtime.GOOS == "windows" {
		t.Skip("symlinks need a privilege on Windows")
	}
	if err := os.Symlink(target, link); err != nil {
		t.Skipf("symlink: %v", err)
	}
}

func TestModifiedNonRegular(t *testing.T) {
	root := t.TempDir()
	for _, dir := range []string{"p", "p/sub"} {
		if err := os.MkdirAll(filepath.Join(root, dir), 0o755); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.WriteFile(filepath.Join(root, "p", "file"), []byte("x"), 0o644); err != nil {
		t.Fatal(err)
	}
	symlinkOrSkip(t, "file", filepath.Join(root, "p", "link"))
	symlinkOrSkip(t, "missing", filepath.Join(root, "p", "dangling"))

	changed := []string{"p/file", "p/link", "p/dangling", "p/sub", "p/absent", "p/added-link"}
	statuses := gitdiff.ChangeStatuses{
		"p/file": 'M', "p/link": 'M', "p/dangling": 'M', "p/sub": 'M', "p/absent": 'M',
		"p/added-link": 'A', // only M is examined
	}
	symlinkOrSkip(t, "file", filepath.Join(root, "p", "added-link"))
	got := modifiedNonRegular(changed, statuses, root)
	want := map[string]bool{"p/link": true, "p/dangling": true, "p/sub": true, "p/absent": true}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("vetoed = %v, want %v", got, want)
	}
	if got := modifiedNonRegular([]string{"p/file"}, statuses, root); got != nil {
		t.Fatalf("a regular file was vetoed: %v", got)
	}
	if got := modifiedNonRegular(changed, nil, root); got != nil {
		t.Fatalf("unknown statuses examined: %v", got)
	}
}

// TestUnknownEntriesAreVetoed: a modified path whose work-tree entry the
// host cannot show to be a regular file is vetoed, whatever the reason:
// missing, or an Lstat error such as a parent that is a file or a name the
// OS refuses. The veto only adds work, so not knowing must propagate.
// (No symlinks here, so this also runs on Windows.)
func TestUnknownEntriesAreVetoed(t *testing.T) {
	root := t.TempDir()
	if err := os.MkdirAll(filepath.Join(root, "p"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "p", "file"), []byte("x"), 0o644); err != nil {
		t.Fatal(err)
	}
	unknown := []string{"p/absent", "p/file/under-a-file", "p/nul\x00name"}
	for _, path := range unknown[1:] {
		if _, err := os.Lstat(filepath.Join(root, filepath.FromSlash(path))); err == nil {
			t.Fatalf("control: Lstat(%q) = %v; want an error", path, err)
		}
	}
	changed := append([]string{"p/file"}, unknown...)
	statuses := gitdiff.ChangeStatuses{}
	for _, path := range changed {
		statuses[path] = 'M'
	}
	got := modifiedNonRegular(changed, statuses, root)
	want := map[string]bool{}
	for _, path := range unknown {
		want[path] = true
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("vetoed = %v, want %v (and never the regular p/file)", got, want)
	}
}

// End to end: a real commit turns a capability manifest into a symlink.
// The port says Modified; without the veto (the negative control) the
// classifier would keep the change local and skip the dependents; with it,
// the package's dependents are selected, as git's T selected them.
func TestTypeChangeThroughThePortStillPropagates(t *testing.T) {
	if _, err := exec.LookPath("git"); err != nil {
		t.Skip("git is not installed")
	}
	root, packages := metadataWorld(t)
	manifest := "code/packages/rust/meta/required_capabilities.json"
	changelog := "code/packages/rust/meta/CHANGELOG.md"
	write := func(rel, body string) {
		t.Helper()
		if err := os.WriteFile(filepath.Join(root, filepath.FromSlash(rel)), []byte(body), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	git := func(args ...string) {
		t.Helper()
		cmd := exec.Command("git", append([]string{"-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"}, args...)...)
		cmd.Dir = root
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v: %s", args, err, out)
		}
	}
	write(manifest, "{}\n")
	write(changelog, "one\n")
	git("init", "-q")
	git("add", "-A")
	git("commit", "-qm", "base")
	git("branch", "base")
	if err := os.Remove(filepath.Join(root, filepath.FromSlash(manifest))); err != nil {
		t.Fatal(err)
	}
	symlinkOrSkip(t, "../../../../outside.json", filepath.Join(root, filepath.FromSlash(manifest)))
	write(changelog, "two\n")
	git("add", "-A")
	git("commit", "-qm", "retype the manifest")

	changed, statuses, err := detectChanges(newChangeSource(newHostGit(root), root, io.Discard), root, "base")
	if err != nil {
		t.Fatal(err)
	}
	if !slices.Equal(changed, []string{changelog, manifest}) || statuses[manifest] != 'M' || statuses[changelog] != 'M' {
		t.Fatalf("the port's answer = %v %v; want both modified (a type change arrives as M)", changed, statuses)
	}

	// Negative control: the classifier alone, given the port's statuses,
	// keeps the retyped manifest local.
	if propagating, local := gitdiff.ClassifyChangedFiles(changed, packages, root, statuses); propagating["rust/meta"] || !local["rust/meta"] {
		t.Fatalf("negative control: without the veto the change was not local (%v %v), so this test proves nothing", propagating, local)
	}

	roots, local, err := selectPackageRoots(changed, statuses, packages, root, "linux", "all")
	if err != nil {
		t.Fatal(err)
	}
	if !roots["rust/meta"] || local["rust/meta"] {
		t.Fatalf("roots = %v local = %v: the retyped manifest must propagate", roots, local)
	}
	graph, _, err := resolver.ResolveWithTestTriggersAgainst(packages, packages)
	if err != nil {
		t.Fatal(err)
	}
	if affected := graph.AffectedNodes(roots); !affected["rust/dep"] {
		t.Fatalf("affected = %v, want the dependent rust/dep", affected)
	}

	// The changelog edit alone stays local, as before.
	roots, local, err = selectPackageRoots([]string{changelog}, statuses, packages, root, "linux", "all")
	if err != nil || roots["rust/meta"] || !local["rust/meta"] {
		t.Fatalf("changelog only: roots %v local %v %v", roots, local, err)
	}
}
