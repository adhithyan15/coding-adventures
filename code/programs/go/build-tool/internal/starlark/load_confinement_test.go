package starlark

import (
	"errors"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/buildfile"
)

// confinedRepo makes <tmp>/repo, with secret.star beside it, outside.
func confinedRepo(t *testing.T) (root string) {
	t.Helper()
	top := t.TempDir()
	root = filepath.Join(top, "repo")
	if err := os.Mkdir(root, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(top, "secret.star"), []byte("v = \"SECRET\"\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	return root
}

// loadFails evaluates a BUILD file that loads label and wants a PanicError
// (the run must stop) mentioning want. It guards against a blocking open.
func loadFails(t *testing.T, root, label, want string) {
	t.Helper()
	path := filepath.Join(root, "BUILD")
	if err := os.WriteFile(path, []byte("load(\""+label+"\", \"v\")\n_targets = [{\"rule\": v, \"name\": v}]\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	done := make(chan error, 1)
	go func() {
		_, err := EvaluateBuildFile(path, root, root, nil)
		done <- err
	}()
	select {
	case err := <-done:
		var stop *PanicError
		if !errors.As(err, &stop) || !strings.Contains(stop.Value, want) {
			t.Errorf("load(%q): got %v, want a PanicError containing %q", label, err, want)
		}
	case <-time.After(10 * time.Second):
		t.Fatalf("load(%q) did not return", label)
	}
}

func symlink(t *testing.T, target, name string) {
	t.Helper()
	if err := os.Symlink(target, name); err != nil {
		if runtime.GOOS == "windows" {
			t.Skip("symlinks need a privilege on Windows:", err)
		}
		t.Fatal(err)
	}
}

func TestLoadDoesNotFollowADirectorySymlinkOutOfTheRepository(t *testing.T) {
	root := confinedRepo(t)
	symlink(t, "..", filepath.Join(root, "up"))
	loadFails(t, root, "up/secret.star", "load(")
}

func TestLoadDoesNotFollowAFileSymlinkOutOfTheRepository(t *testing.T) {
	root := confinedRepo(t)
	symlink(t, filepath.Join("..", "secret.star"), filepath.Join(root, "relative.star"))
	symlink(t, filepath.Join(filepath.Dir(root), "secret.star"), filepath.Join(root, "absolute.star"))
	loadFails(t, root, "relative.star", "load(")
	loadFails(t, root, "absolute.star", "load(")
}

// A symlink that stays inside the repository is an ordinary file.
func TestLoadFollowsASymlinkInsideTheRepository(t *testing.T) {
	root := confinedRepo(t)
	if err := os.WriteFile(filepath.Join(root, "real.star"), []byte("v = \"x\"\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	symlink(t, "real.star", filepath.Join(root, "alias.star"))
	path := filepath.Join(root, "BUILD")
	if err := os.WriteFile(path, []byte("load(\"alias.star\", \"v\")\n_targets = []\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := EvaluateBuildFile(path, root, root, nil); err != nil {
		t.Fatal(err)
	}
}

func TestLoadRefusesWhatIsNotARegularFile(t *testing.T) {
	root := confinedRepo(t)
	if err := os.Mkdir(filepath.Join(root, "dir.star"), 0o755); err != nil {
		t.Fatal(err)
	}
	loadFails(t, root, "dir.star", "not a regular file")
}

func TestLoadRefusesAnOversizedFile(t *testing.T) {
	root := confinedRepo(t)
	big := filepath.Join(root, "big.star")
	if err := os.WriteFile(big, nil, 0o600); err != nil {
		t.Fatal(err)
	}
	// Sparse: a gigabyte that would be read whole if nothing bounded it.
	if err := os.Truncate(big, 1<<30); err != nil {
		t.Fatal(err)
	}
	var before, after runtime.MemStats
	runtime.ReadMemStats(&before)
	loadFails(t, root, "big.star", "larger than")
	runtime.ReadMemStats(&after)
	if grew := after.TotalAlloc - before.TotalAlloc; grew > 64<<20 {
		t.Errorf("read allocated %d bytes", grew)
	}
}

func TestReadRepositoryFileRefusals(t *testing.T) {
	root := confinedRepo(t)
	for name, c := range map[string]struct{ root, label, want string }{
		"lexical escape": {root, "../secret.star", "stay inside"},
		"absolute":       {root, "/etc/passwd", "stay inside"},
		"missing file":   {root, "none.star", "none.star"},
		"missing root":   {filepath.Join(root, "none"), "a.star", "none"},
	} {
		if _, err := buildfile.Read(c.root, c.label, 10); err == nil || !strings.Contains(err.Error(), c.want) {
			t.Errorf("%s: %v", name, err)
		}
	}
}
