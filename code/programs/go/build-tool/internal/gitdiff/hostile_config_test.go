package gitdiff

// Issue #21793: the build tool's git commands must not run programs that the
// repository's own .git/config names. Each trap below is planted in a real
// repository and points at a script that leaves a marker file. A plain git
// command is the negative control: it must trip the trap, proving the trap
// is live. Then the build tool's own entry points run, and must not.

import (
	"bytes"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

type hostileRepo struct {
	t      *testing.T
	dir    string
	marker string
	env    []string
}

func (h hostileRepo) git(args ...string) string {
	h.t.Helper()
	cmd := exec.Command("git", append([]string{"-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"}, args...)...)
	cmd.Dir = h.dir
	cmd.Env = h.env
	out, err := cmd.CombinedOutput()
	if err != nil {
		h.t.Fatalf("git %v: %v\n%s", args, err, out)
	}
	return string(bytes.TrimSpace(out))
}

func (h hostileRepo) write(rel, body string) {
	h.t.Helper()
	path := filepath.Join(h.dir, filepath.FromSlash(rel))
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		h.t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(body), 0o644); err != nil {
		h.t.Fatal(err)
	}
}

func (h hostileRepo) tripped() bool {
	_, err := os.Stat(h.marker)
	if err == nil {
		if rmErr := os.Remove(h.marker); rmErr != nil {
			h.t.Fatal(rmErr)
		}
		return true
	}
	return false
}

// plainGit runs an unhardened git command (the negative control). Its
// result is ignored: only whether the trap fired matters.
func (h hostileRepo) plainGit(args ...string) {
	cmd := exec.Command("git", args...)
	cmd.Dir = h.dir
	cmd.Env = h.env
	_ = cmd.Run()
}

func newHostileRepo(t *testing.T) (hostileRepo, string) {
	t.Helper()
	if runtime.GOOS == "windows" {
		t.Skip("the planted traps are POSIX shell scripts; the hardening itself is platform-independent and covered by gitexec's argument tests")
	}
	if _, err := exec.LookPath("git"); err != nil {
		t.Skip("git is not installed")
	}
	root := t.TempDir()
	h := hostileRepo{
		t:      t,
		dir:    filepath.Join(root, "repo"),
		marker: filepath.Join(root, "trap-fired"),
		env:    append(os.Environ(), "GIT_CONFIG_NOSYSTEM=1", "GIT_CONFIG_GLOBAL=/dev/null"),
	}
	if err := os.MkdirAll(h.dir, 0o755); err != nil {
		t.Fatal(err)
	}
	trap := filepath.Join(root, "trap.sh")
	if err := os.WriteFile(trap, []byte("#!/bin/sh\ntouch '"+h.marker+"'\ncat \"$1\" 2>/dev/null\nexit 0\n"), 0o755); err != nil {
		t.Fatal(err)
	}
	h.git("init", "-q", "-b", "main")
	h.write("code/packages/go/demo/BUILD", "go test ./...\n")
	h.write("code/packages/go/demo/ci.txt", "one\n")
	h.git("add", "-A")
	h.git("commit", "-qm", "base")
	h.git("branch", "base")
	h.write("code/packages/go/demo/BUILD", "go test ./...\ngo vet ./...\n")
	h.write("code/packages/go/demo/ci.txt", "two\n")
	h.git("add", "-A")
	h.git("commit", "-qm", "change")
	// Plant after the commits, so only reads can trip a trap.
	h.git("config", "diff.external", trap)
	h.git("config", "core.fsmonitor", trap)
	h.git("config", "diff.trap.textconv", trap)
	h.write(".git/info/attributes", "* diff=trap\n")
	return h, trap
}

func TestBuildToolGitIgnoresRepositoryConfigPrograms(t *testing.T) {
	h, _ := newHostileRepo(t)

	// Negative controls: each kind of read the build tool does trips the
	// trap when run plainly.
	h.plainGit("diff", "--unified=0", "base...HEAD", "--", "code/packages/go/demo/ci.txt")
	if !h.tripped() {
		t.Fatal("negative control: a plain patch diff did not run diff.external")
	}
	h.plainGit("diff", "--no-ext-diff", "--name-only", "-G", "x", "base...HEAD", "--")
	if !h.tripped() {
		t.Fatal("negative control: a plain diff -G did not run the textconv driver")
	}

	// The build tool's own entry points.
	files, _, err := GetChangedFilesWithStatus(h.dir, "base")
	if err != nil {
		t.Fatal(err)
	}
	if strings.Join(files, ",") != "code/packages/go/demo/BUILD,code/packages/go/demo/ci.txt" {
		t.Fatalf("files = %v", files)
	}
	if h.tripped() {
		t.Fatal("GetChangedFilesWithStatus (name-status and the BUILD-front -G pass) ran a program named by the repository's config")
	}
	diff := getFileDiff(h.dir, "base", "code/packages/go/demo/ci.txt")
	if !strings.Contains(diff, "-one") || !strings.Contains(diff, "+two") {
		t.Fatalf("getFileDiff = %q", diff)
	}
	if h.tripped() {
		t.Fatal("getFileDiff ran a program named by the repository's config")
	}
}

func TestBuildToolGitDoesNotLazyFetch(t *testing.T) {
	h, trap := newHostileRepo(t)
	tree := h.git("rev-parse", "HEAD:code/packages/go/demo")
	h.git("config", "core.repositoryformatversion", "1")
	h.git("config", "extensions.partialClone", "origin")
	h.git("config", "remote.origin.promisor", "true")
	h.git("config", "remote.origin.url", h.dir)
	h.git("config", "remote.origin.uploadpack", trap)
	h.git("config", "protocol.file.allow", "always")
	h.git("config", "--unset", "diff.external")
	if err := os.Remove(filepath.Join(h.dir, ".git", "objects", tree[:2], tree[2:])); err != nil {
		t.Fatal(err)
	}

	// Negative control: a plain diff fetches the missing tree, running the
	// planted upload-pack.
	h.plainGit("diff", "--name-only", "base...HEAD", "--")
	if !h.tripped() {
		t.Fatal("negative control: a plain diff did not lazy-fetch")
	}
	// The build tool: no fetch. The diff fails, which callers already treat
	// as "no usable answer" and fall back conservatively.
	if _, _, err := GetChangedFilesWithStatus(h.dir, "base"); err == nil {
		t.Fatal("expected the diff to fail without the missing object")
	}
	if h.tripped() {
		t.Fatal("the build tool's git lazy-fetched, running remote.origin.uploadpack")
	}
	_ = getFileDiff(h.dir, "base", "code/packages/go/demo/ci.txt")
	if h.tripped() {
		t.Fatal("getFileDiff lazy-fetched")
	}
}
