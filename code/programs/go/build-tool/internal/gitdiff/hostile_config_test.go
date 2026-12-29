package gitdiff

// Issue #21793: the build tool's git commands must not run programs that the
// repository's own .git/config names. Each trap below is planted in a real
// repository and points at a script that leaves a marker file. A plain git
// command is the negative control: it must trip the trap, proving the trap
// is live. Then the build tool's own entry points run, and must not.

import (
	"bytes"
	"encoding/hex"
	"errors"
	"fmt"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"sync/atomic"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitexec"
)

// gitRedirects are variables that redirect what git reads: its grafts
// file, its replace refs, its repository, object store, index or work tree.
// The fixtures and negative controls run git without them. One inherited
// from the test process (GIT_GRAFT_FILE=/dev/null, say) would disarm a
// forgery, so the unprotected command looks as safe as the hardened one and
// the test proves nothing (#22526). A test that wants one appends it.
var gitRedirects = []string{
	"GIT_GRAFT_FILE",
	"GIT_NO_REPLACE_OBJECTS",
	"GIT_REPLACE_REF_BASE",
	"GIT_DIR",
	"GIT_COMMON_DIR",
	"GIT_OBJECT_DIRECTORY",
	"GIT_ALTERNATE_OBJECT_DIRECTORIES",
	"GIT_INDEX_FILE",
	"GIT_WORK_TREE",
	"GIT_SHALLOW_FILE",
}

// probeEnv is the environment of the fixtures and negative controls: the
// test's own, minus gitRedirects and the runner's git configuration.
func probeEnv() []string {
	var env []string
	for _, kv := range os.Environ() {
		name, _, _ := strings.Cut(kv, "=")
		// Windows treats variable names without regard to case.
		if !slices.ContainsFunc(gitRedirects, func(r string) bool { return strings.EqualFold(r, name) }) {
			env = append(env, kv)
		}
	}
	return append(env, "GIT_CONFIG_NOSYSTEM=1", "GIT_CONFIG_GLOBAL=/dev/null")
}

// withoutGrafts, set to 1, lets the grafts test run on a git that cannot
// apply .git/info/grafts. Without it, a graft that does not take is a
// failure: a skipped negative control is invisible in a passing run.
const withoutGrafts = "BUILD_TOOL_TEST_GIT_WITHOUT_GRAFTS"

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
		env:    probeEnv(),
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
	files, _, err := changedWithStatus(t, h.dir, "base")
	if err != nil {
		t.Fatal(err)
	}
	if strings.Join(files, ",") != "code/packages/go/demo/BUILD,code/packages/go/demo/ci.txt" {
		t.Fatalf("files = %v", files)
	}
	if h.tripped() {
		t.Fatal("GetChangedFilesWithStatus (name-status and the BUILD-front -G pass) ran a program named by the repository's config")
	}
	diff, err := getFileDiff(hostGit(t, h.dir), h.dir, "base", "code/packages/go/demo/ci.txt")
	if err != nil || !strings.Contains(diff, "-one") || !strings.Contains(diff, "+two") {
		t.Fatalf("getFileDiff = %q, %v", diff, err)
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
	// The build tool never lazy-fetches: the diff fails (callers fall back
	// to building more) and upload-pack never runs.
	if _, _, err := changedWithStatus(t, h.dir, "base"); err == nil {
		t.Fatal("expected the diff to fail without the missing object")
	}
	if h.tripped() {
		t.Fatal("the build tool's git lazy-fetched, running remote.origin.uploadpack")
	}
	if _, err := getFileDiff(hostGit(t, h.dir), h.dir, "base", "code/packages/go/demo/ci.txt"); err == nil {
		t.Fatal("getFileDiff answered without the missing object")
	}
	if h.tripped() {
		t.Fatal("getFileDiff lazy-fetched")
	}
	// A CI-workflow patch that cannot be read (here, git fails outright
	// because the directory is not a repository) selects every toolchain,
	// never none.
	notRepo := t.TempDir()
	if _, err := getFileDiff(hostGit(t, notRepo), notRepo, "base", CIWorkflowPath); err == nil {
		t.Fatal("getFileDiff answered outside a repository")
	}
	change := AnalyzeCIWorkflowChanges(hostGit(t, notRepo), notRepo, "base")
	if change.RequiresFullRebuild || len(change.Toolchains) != len(ciWorkflowToolchainMarkers) {
		t.Fatalf("unreadable ci.yml patch = %+v, want every toolchain", change)
	}
}

// TestBuildToolGitMakesNoHTTPSRequest: the build tool does not lazy-fetch
// even over https. The repository chooses where a fetch goes and steers
// the https session through http.* keys (http.cookieFile with
// http.saveCookies overwrites a file; http.curloptResolve with
// http.sslVerify=false sends the operator's credentials elsewhere), so the
// only safe fetch is none. A local listener stands in for the remote: the
// negative control, a plain git allowed https, connects to it; the build
// tool's git must not.
func TestBuildToolGitMakesNoHTTPSRequest(t *testing.T) {
	for _, key := range []string{"HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"} {
		t.Setenv(key, "")
		os.Unsetenv(key)
	}
	h, _ := newHostileRepo(t)
	h.env = probeEnv()
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Skipf("cannot listen on loopback: %v", err)
	}
	defer listener.Close()
	var connections atomic.Int32
	go func() {
		for {
			conn, err := listener.Accept()
			if err != nil {
				return
			}
			connections.Add(1)
			conn.Close()
		}
	}()
	victim := filepath.Join(filepath.Dir(h.dir), "victim")
	if err := os.WriteFile(victim, []byte("victim-original"), 0o644); err != nil {
		t.Fatal(err)
	}
	blob := h.git("rev-parse", "base:code/packages/go/demo/ci.txt")
	h.git("config", "--unset", "diff.external")
	h.git("config", "--unset", "core.fsmonitor")
	h.git("config", "--unset", "diff.trap.textconv")
	h.git("config", "core.repositoryformatversion", "1")
	h.git("config", "extensions.partialClone", "origin")
	h.git("config", "remote.origin.promisor", "true")
	h.git("config", "remote.origin.url", "https://"+listener.Addr().String()+"/repo")
	h.git("config", "http.cookieFile", victim)
	h.git("config", "http.saveCookies", "true")
	h.git("config", "http.sslVerify", "false")
	if err := os.Remove(filepath.Join(h.dir, ".git", "objects", blob[:2], blob[2:])); err != nil {
		t.Fatal(err)
	}

	// Negative control: a plain git allowed https lazy-fetches the missing
	// blob, connecting to the listener.
	plain := exec.Command("git", "diff", "--unified=0", "base...HEAD", "--", "code/packages/go/demo/ci.txt")
	plain.Dir = h.dir
	plain.Env = append(append([]string{}, h.env...), "GIT_ALLOW_PROTOCOL=https", "GIT_TERMINAL_PROMPT=0")
	_ = plain.Run()
	if connections.Load() == 0 {
		t.Fatal("negative control: a plain diff did not try to fetch over https")
	}
	connections.Store(0)

	if _, err := getFileDiff(hostGit(t, h.dir), h.dir, "base", "code/packages/go/demo/ci.txt"); err == nil {
		t.Fatal("getFileDiff answered without the missing blob")
	}
	if n := connections.Load(); n != 0 {
		t.Fatalf("the build tool's git made %d https connection(s)", n)
	}
	if body, err := os.ReadFile(victim); err != nil || string(body) != "victim-original" {
		t.Fatalf("victim file = %q, %v", body, err)
	}
}

// TestBuildToolGitFetchRunsNoConfiguredProgram checks the second layer.
// The build tool never fetches (TestBuildToolGitDoesNotLazyFetch and
// TestBuildToolGitMakesNoHTTPSRequest), but if a later change let a lazy
// fetch through, the -c overrides must still stop it running any program
// the repository's config names. This test re-enables fetching over the
// file transport by overriding the environment, so only the -c overrides
// are under test.
func TestBuildToolGitFetchRunsNoConfiguredProgram(t *testing.T) {
	h, trap := newHostileRepo(t)
	h.git("config", "--unset", "diff.external")
	h.git("config", "--unset", "core.fsmonitor")
	h.git("config", "--unset", "diff.trap.textconv")
	partial := filepath.Join(filepath.Dir(h.dir), "partial")
	h.git("config", "uploadpack.allowFilter", "true")
	cmd := exec.Command("git", "clone", "-q", "--filter=blob:none", "--no-checkout", "file://"+h.dir, partial)
	cmd.Env = h.env
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("clone: %v\n%s", err, out)
	}
	p := hostileRepo{t: t, dir: partial, marker: h.marker, env: h.env}
	p.git("branch", "base", "origin/base")
	alternate := filepath.Join(filepath.Dir(h.dir), "alternate")
	run(t, filepath.Dir(h.dir), h.env, "git", "init", "-q", alternate)
	p.write(".git/objects/info/alternates", filepath.Join(alternate, ".git", "objects")+"\n")
	p.git("config", "core.alternateRefsCommand", trap)
	p.git("config", "credential.helper", "!"+trap)
	p.git("config", "core.askPass", trap)

	diffArgs := []string{"diff", "--no-ext-diff", "--no-textconv", "--unified=0", "base...origin/main", "--", "code/packages/go/demo/ci.txt"}
	withFile := func(c *exec.Cmd) *exec.Cmd {
		c.Env = append(c.Env, "GIT_ALLOW_PROTOCOL=file", "GIT_NO_LAZY_FETCH=0")
		return c
	}
	// Negative control: a lazy fetch without the overrides runs the
	// alternate-refs program.
	plain := withFile(exec.Command("git", diffArgs...))
	plain.Dir = partial
	plain.Env = append(h.env, plain.Env...)
	_ = plain.Run()
	if !p.tripped() {
		t.Fatal("negative control: a lazy fetch did not run core.alternateRefsCommand")
	}
	// Fresh partial clone, so the blob is missing again.
	if err := os.RemoveAll(partial); err != nil {
		t.Fatal(err)
	}
	cmd = exec.Command("git", "clone", "-q", "--filter=blob:none", "--no-checkout", "file://"+h.dir, partial)
	cmd.Env = h.env
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("clone: %v\n%s", err, out)
	}
	p.git("branch", "base", "origin/base")
	p.write(".git/objects/info/alternates", filepath.Join(alternate, ".git", "objects")+"\n")
	p.git("config", "core.alternateRefsCommand", trap)
	p.git("config", "credential.helper", "!"+trap)
	p.git("config", "core.askPass", trap)

	hardened := hostGit(t, partial).Command(partial, "diff", "--unified=0", "base...origin/main", "--", "code/packages/go/demo/ci.txt")
	hardened = withFile(hardened)
	out, err := hardened.Output()
	if err != nil || !strings.Contains(string(out), "+two") {
		t.Fatalf("hardened lazy-fetch diff = %q, %v", out, err)
	}
	if p.tripped() {
		t.Fatal("a hardened lazy fetch ran a program named by the repository's config")
	}
	// The credential-helper override on its own, through credential fill.
	fill := hostGit(t, partial).Command(partial, "credential", "fill")
	fill.Stdin = strings.NewReader("protocol=https\nhost=example.invalid\n\n")
	_ = fill.Run()
	if p.tripped() {
		t.Fatal("credential fill ran the repository's credential.helper")
	}
}

// TestBuildToolGitSubmoduleDiffRunsNoConfiguredProgram: with
// diff.submodule=diff, a patch diff of a submodule starts a child git diff
// inside the submodule. That child would not inherit --no-ext-diff, and it
// reads the submodule's own config.
func TestBuildToolGitSubmoduleDiffRunsNoConfiguredProgram(t *testing.T) {
	h, trap := newHostileRepo(t)
	h.git("config", "--unset", "diff.external")
	h.git("config", "--unset", "core.fsmonitor")
	h.git("config", "--unset", "diff.trap.textconv")
	sub := filepath.Join(filepath.Dir(h.dir), "sub")
	s := hostileRepo{t: t, dir: sub, marker: h.marker, env: h.env}
	if err := os.MkdirAll(sub, 0o755); err != nil {
		t.Fatal(err)
	}
	s.git("init", "-q", "-b", "main")
	s.write("x.txt", "one\n")
	s.git("add", "-A")
	s.git("commit", "-qm", "one")
	h.git("-c", "protocol.file.allow=always", "submodule", "add", "-q", sub, "sub")
	h.git("commit", "-qm", "add sub")
	h.git("branch", "-f", "base")
	s.write("x.txt", "two\n")
	s.git("commit", "-qam", "two")
	inner := hostileRepo{t: t, dir: filepath.Join(h.dir, "sub"), marker: h.marker, env: h.env}
	inner.git("-c", "protocol.file.allow=always", "pull", "-q", "origin", "main")
	h.git("commit", "-qam", "bump sub")
	h.git("config", "diff.submodule", "diff")
	inner.git("config", "diff.external", trap)

	// Negative control: --no-ext-diff alone does not reach the child.
	h.plainGit("diff", "--no-ext-diff", "--no-textconv", "--unified=0", "base...HEAD", "--", "sub")
	if !h.tripped() {
		t.Fatal("negative control: the submodule's diff.external did not fire")
	}
	if _, err := getFileDiff(hostGit(t, h.dir), h.dir, "base", "sub"); err != nil {
		t.Fatal(err)
	}
	if h.tripped() {
		t.Fatal("getFileDiff ran the submodule's diff.external")
	}
}

func run(t *testing.T, dir string, env []string, name string, args ...string) {
	t.Helper()
	cmd := exec.Command(name, args...)
	cmd.Dir = dir
	cmd.Env = env
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("%s %v: %v\n%s", name, args, err, out)
	}
}

// fetchRefused are git's reasons for refusing a lazy fetch: the first from
// GIT_NO_LAZY_FETCH (gits 2.44 to 2.55 print it), the second from an empty
// GIT_ALLOW_PROTOCOL. Newer gits refuse under GIT_NO_LAZY_FETCH without a
// word and report only the missing object, so a test proving *why* git
// failed also accepts stderr naming the object it dropped
// (failedOnMissing).
var fetchRefused = []string{"lazy fetching disabled", "not allowed"}

// failedOnMissing reports whether git's stderr shows it failed on the
// dropped object: a stated fetch refusal, or the object's id.
func failedOnMissing(stderr, dropped string) bool {
	for _, reason := range fetchRefused {
		if strings.Contains(stderr, reason) {
			return true
		}
	}
	return strings.Contains(stderr, dropped)
}

// partialCloneWithTrappedUploadPack claims a partial clone with the demo
// tree missing and upload-pack planted, checks the trap is live, and returns
// the dropped tree's id.
func partialCloneWithTrappedUploadPack(t *testing.T) (hostileRepo, string) {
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
	h.plainGit("diff", "--name-only", "base...HEAD", "--")
	if !h.tripped() {
		t.Fatal("negative control: a plain diff did not lazy-fetch")
	}
	return h, tree
}

// TestBuildToolGitFetchRefusalIsTheReason: the hardened diff fails because
// the fetch was refused, not for some other reason, and each of the two
// fetch-blocking variables refuses it on its own. GIT_NO_LAZY_FETCH needs
// git 2.44 or a backport, and this test requires it; an empty
// GIT_ALLOW_PROTOCOL works on every git.
func TestBuildToolGitFetchRefusalIsTheReason(t *testing.T) {
	h, tree := partialCloneWithTrappedUploadPack(t)
	diff := func(extraEnv ...string) string {
		cmd := hostGit(t, h.dir).Command(h.dir, "diff", "--name-only", "base...HEAD", "--")
		cmd.Env = append(cmd.Env, extraEnv...)
		var stderr bytes.Buffer
		cmd.Stderr = &stderr
		if err := cmd.Run(); err == nil {
			t.Fatalf("diff %v succeeded without the missing tree", extraEnv)
		}
		if h.tripped() {
			t.Fatalf("diff %v ran upload-pack", extraEnv)
		}
		return stderr.String()
	}
	// Control: with both layers off, the rest of the hardening does not stop
	// the fetch. So a refusal below is that one layer's own.
	control := hostGit(t, h.dir).Command(h.dir, "diff", "--name-only", "base...HEAD", "--")
	control.Env = append(control.Env, "GIT_NO_LAZY_FETCH=0", "GIT_ALLOW_PROTOCOL=file")
	_ = control.Run()
	if !h.tripped() {
		t.Fatal("control: the hardened git with both layers off did not fetch")
	}
	both := diff()
	if !failedOnMissing(both, tree) {
		t.Fatalf("hardened diff failed for another reason: %s", both)
	}
	// Protocol layer alone (lazy fetch re-enabled).
	if got := diff("GIT_NO_LAZY_FETCH=0"); !strings.Contains(got, "not allowed") {
		t.Fatalf("empty GIT_ALLOW_PROTOCOL alone: %s", got)
	}
	// Lazy-fetch layer alone (file transport re-allowed). diff has already
	// required failure with the trap untouched, so a git without
	// GIT_NO_LAZY_FETCH (before 2.44, unless backported) fails here. Gits
	// from 2.56 refuse without a word and name only the missing tree.
	if got := diff("GIT_ALLOW_PROTOCOL=file"); !strings.Contains(got, "lazy fetching disabled") && !strings.Contains(got, tree) {
		t.Fatalf("GIT_NO_LAZY_FETCH alone failed for another reason: %s", got)
	}
}

// ciEditRepo commits a shared (non-toolchain) ci.yml edit, which a clean
// config classifies as needing a full rebuild.
func ciEditRepo(t *testing.T) hostileRepo {
	h, _ := newHostileRepo(t)
	h.git("config", "--unset", "diff.external")
	h.git("config", "--unset", "core.fsmonitor")
	h.git("config", "--unset", "diff.trap.textconv")
	h.write(CIWorkflowPath, "jobs:\n  build:\n    runs-on: ubuntu-latest\n")
	h.git("add", "-A")
	h.git("commit", "-qm", "ci")
	h.git("branch", "-f", "base")
	h.write(CIWorkflowPath, "jobs:\n  build:\n    runs-on: ubuntu-24.04\n")
	h.git("add", "-A")
	h.git("commit", "-qm", "ci change")
	if !AnalyzeCIWorkflowChanges(hostGit(t, h.dir), h.dir, "base").RequiresFullRebuild {
		t.Fatal("a runs-on edit must force a full rebuild")
	}
	return h
}

func plainOutput(h hostileRepo, args ...string) string {
	cmd := exec.Command("git", args...)
	cmd.Dir = h.dir
	cmd.Env = h.env
	out, _ := cmd.Output()
	return string(out)
}

// TestCIWorkflowPatchSurvivesHostileFormatting: color.diff=always, a
// "-diff" attribute or a binary diff driver turn the ci.yml patch into
// text with no "+"/"-" lines while git still exits 0. The hardened diff
// must still see the shared edit.
func TestCIWorkflowPatchSurvivesHostileFormatting(t *testing.T) {
	h := ciEditRepo(t)
	patchArgs := []string{"diff", "--unified=0", "base...HEAD", "--", CIWorkflowPath}
	for _, key := range []string{"color.diff", "color.ui"} {
		h.git("config", key, "always")
		if !strings.Contains(plainOutput(h, patchArgs...), "\x1b[") {
			t.Fatalf("negative control: %s did not color", key)
		}
		if !AnalyzeCIWorkflowChanges(hostGit(t, h.dir), h.dir, "base").RequiresFullRebuild {
			t.Fatalf("%s hid the shared ci.yml edit", key)
		}
		h.git("config", "--unset", key)
	}
	for _, c := range []struct{ attributes, key, value string }{
		{CIWorkflowPath + " -diff\n", "", ""},
		{CIWorkflowPath + " diff=bin\n", "diff.bin.binary", "true"},
	} {
		h.write(".git/info/attributes", c.attributes)
		if c.key != "" {
			h.git("config", c.key, c.value)
		}
		if !strings.Contains(plainOutput(h, patchArgs...), "Binary files") {
			t.Fatalf("negative control: %q did not make the patch binary", c.attributes)
		}
		if !AnalyzeCIWorkflowChanges(hostGit(t, h.dir), h.dir, "base").RequiresFullRebuild {
			t.Fatalf("%q hid the shared ci.yml edit", c.attributes)
		}
	}
}

// TestModeOnlyCIWorkflowChangeSelectsEveryToolchain: a header with no hunk
// has no lines to classify, and the edit is real.
func TestModeOnlyCIWorkflowChangeSelectsEveryToolchain(t *testing.T) {
	h := ciEditRepo(t)
	h.git("branch", "-f", "base")
	h.git("update-index", "--chmod=+x", CIWorkflowPath)
	h.git("commit", "-qm", "mode only")
	if _, err := getFileDiff(hostGit(t, h.dir), h.dir, "base", CIWorkflowPath); err == nil {
		t.Fatal("a hunk-less patch read as a classifiable answer")
	}
	if change := AnalyzeCIWorkflowChanges(hostGit(t, h.dir), h.dir, "base"); len(change.Toolchains) != len(ciWorkflowToolchainMarkers) {
		t.Fatalf("mode-only ci.yml change = %+v, want every toolchain", change)
	}
}

// TestRelocatedWorkTreeCannotEmptyAnswers: core.worktree aimed at the
// checkout's parent makes git treat the checkout as a subdirectory, and
// diff.relative then cuts every diff down to that (empty) prefix. With exit
// code 0 and no paths, the change list, the ci.yml patch and ls-files would
// all read as "nothing here".
func TestRelocatedWorkTreeCannotEmptyAnswers(t *testing.T) {
	h := ciEditRepo(t)
	h.git("config", "core.worktree", filepath.Dir(h.dir))
	h.git("config", "diff.relative", "true")
	// Negative controls: a plain git now answers with nothing, and succeeds.
	if out := plainOutput(h, "diff", "--name-only", "base...HEAD", "--"); out != "" {
		t.Fatalf("negative control: plain diff still listed %q", out)
	}
	if out := plainOutput(h, "ls-files", "-z"); out != "" {
		t.Fatalf("negative control: plain ls-files still listed %q", out)
	}
	files, _, err := changedWithStatus(t, h.dir, "base")
	if err != nil || len(files) != 1 || files[0] != CIWorkflowPath {
		t.Fatalf("changed files = %q, %v; want [%s]", files, err, CIWorkflowPath)
	}
	if !AnalyzeCIWorkflowChanges(hostGit(t, h.dir), h.dir, "base").RequiresFullRebuild {
		t.Fatal("a relocated work tree hid the shared ci.yml edit")
	}
	out, err := hostGit(t, h.dir).Command(h.dir, "ls-files", "-z").Output()
	if err != nil || !bytes.Contains(out, []byte(CIWorkflowPath)) {
		t.Fatalf("ls-files = %q, %v", out, err)
	}
}

// TestInterHunkContextCannotFuseCIWorkflowHunks: diff.interHunkContext in
// the repository's config fuses nearby hunks even under --unified=0, and the
// unchanged lines between them become context. A setup-python bump and,
// two lines below, a "run:" change then read as one python-only hunk, and
// the shared "run:" edit no longer forces a full rebuild.
func TestInterHunkContextCannotFuseCIWorkflowHunks(t *testing.T) {
	h := ciEditRepo(t)
	steps := "jobs:\n  a:\n    steps:\n      - uses: actions/setup-python@%s\n        name: x\n        run: %s\n"
	h.write(CIWorkflowPath, fmt.Sprintf(steps, "v5", "echo hi"))
	h.git("commit", "-qam", "ci base")
	h.git("branch", "-f", "base")
	h.write(CIWorkflowPath, fmt.Sprintf(steps, "v6", "./evil.sh"))
	h.git("commit", "-qam", "ci edit")
	if !AnalyzeCIWorkflowChanges(hostGit(t, h.dir), h.dir, "base").RequiresFullRebuild {
		t.Fatal("a clean config must see the shared run: edit")
	}
	h.git("config", "diff.interHunkContext", "5")
	fused := plainOutput(h, "diff", "--unified=0", "base...HEAD", "--", CIWorkflowPath)
	if strings.Count(fused, "\n@@ ") != 1 || AnalyzeCIWorkflowPatch(fused).RequiresFullRebuild {
		t.Fatalf("negative control: diff.interHunkContext did not fuse the hunks into a python-only answer:\n%s", fused)
	}
	patch, err := getFileDiff(hostGit(t, h.dir), h.dir, "base", CIWorkflowPath)
	if err != nil || strings.Count(patch, "\n@@ ") != 2 {
		t.Fatalf("hardened patch = %q, %v; want two hunks", patch, err)
	}
	if !AnalyzeCIWorkflowChanges(hostGit(t, h.dir), h.dir, "base").RequiresFullRebuild {
		t.Fatal("diff.interHunkContext hid the shared run: edit")
	}
}

// graftRepo is the history both forgery tests start from. .git/info/grafts
// and refs/replace each rewrite a commit's parents for rev-parse,
// merge-base and diff alike. Moving the branch's first commit X under the
// base moves the merge base forward, and the plain three-dot diff drops
// that commit's changes (ci.yml) while exiting 0.
//
//	honest:   P <- base <- X <- HEAD      forged:   P <- X <- base
//	                                                P <- X <- HEAD
//
// X also gets base's own parent P, so the forged history stays a DAG. With
// "base X" alone, base and X were each other's ancestors and git's
// date-ordered merge-base walk answered by which second each commit landed
// in (#22524).
func graftRepo(t *testing.T) (h hostileRepo, base, p, x string) {
	t.Helper()
	h = ciEditRepo(t)
	h.write("code/packages/go/other/x.txt", "x\n")
	h.git("add", "-A")
	h.git("commit", "-qm", "second package")
	base, p, x = h.git("rev-parse", "base"), h.git("rev-parse", "base~1"), h.git("rev-parse", "HEAD~1")
	// The forgery means nothing unless it names three distinct commits.
	for _, id := range []string{base, p, x} {
		if raw, err := hex.DecodeString(id); err != nil || len(raw) != 20 {
			t.Fatalf("malformed forgery: %q is not a commit id", id)
		}
	}
	if base == x || p == x || p == base {
		t.Fatalf("malformed forgery: base %q, P %q, X %q", base, p, x)
	}
	return h, base, p, x
}

// graftTook reports whether a plain git now sees x as base's parent. It
// reads stdout only (a git that honours grafts also prints a hint on
// stderr), and h.git fails the test if git cannot answer at all.
func graftTook(h hostileRepo, base, x string) bool {
	h.t.Helper()
	cmd := exec.Command("git", "rev-list", "--parents", "-n", "1", "base")
	cmd.Dir, cmd.Env = h.dir, h.env
	out, err := cmd.Output()
	if err != nil {
		h.t.Fatalf("git rev-list --parents base: %v", err)
	}
	return strings.TrimSpace(string(out)) == base+" "+x
}

// assertPlainGitFooled is the negative control: a plain git's diff drops
// everything X changed.
func assertPlainGitFooled(t *testing.T, h hostileRepo) {
	t.Helper()
	if plain := plainOutput(h, "diff", "--name-only", "base...HEAD", "--"); plain != "code/packages/go/other/x.txt\n" {
		t.Fatalf("negative control was not fooled, so this test proves nothing: %q", plain)
	}
}

// assertBuildToolSeesBothCommits: the build tool's own entry points still
// see what X and HEAD changed.
func assertBuildToolSeesBothCommits(t *testing.T, h hostileRepo) {
	t.Helper()
	// The build tool starts without gitRedirects, like the negative
	// controls: an inherited one must not do the hardened environment's job
	// for it. t.Setenv records the old value, so the framework restores it.
	for _, name := range gitRedirects {
		t.Setenv(name, "")
		if err := os.Unsetenv(name); err != nil {
			t.Fatal(err)
		}
	}
	files, err := changedFiles(t, h.dir, "base")
	if err != nil || len(files) != 2 || files[0] != CIWorkflowPath || files[1] != "code/packages/go/other/x.txt" {
		t.Fatalf("changed files = %q, %v; want ci.yml and x.txt", files, err)
	}
	if !AnalyzeCIWorkflowChanges(hostGit(t, h.dir), h.dir, "base").RequiresFullRebuild {
		t.Fatal("the forged history hid the shared ci.yml edit")
	}
}

// TestGraftsCannotHideCommittedChanges: GIT_GRAFT_FILE=/dev/null is the
// defence against .git/info/grafts.
func TestGraftsCannotHideCommittedChanges(t *testing.T) {
	h, base, p, x := graftRepo(t)
	graft := base + " " + x + "\n" + x + " " + p + "\n"
	h.write(".git/info/grafts", graft)
	if got, err := os.ReadFile(filepath.Join(h.dir, ".git", "info", "grafts")); err != nil || string(got) != graft {
		t.Fatalf("the graft file was not written: %q, %v", got, err)
	}
	// Grafts are deprecated and a git may be built without them. Decide from
	// what this git did, never from its version, whether there is an attack
	// to show, and fail if there is none unless the runner expects that.
	took := graftTook(h, base, x)
	if !took && os.Getenv(withoutGrafts) != "1" {
		t.Fatalf("git did not apply .git/info/grafts, so this test cannot show the attack; set %s=1 only for a git without grafts support", withoutGrafts)
	}
	if took {
		assertPlainGitFooled(t, h)
	}
	assertBuildToolSeesBothCommits(t, h)
	if !took {
		t.Skip("this git cannot apply .git/info/grafts: the hardened answer was checked, but no attack could be shown")
	}
}

// TestReplaceRefsCannotHideCommittedChanges: the same forgery through
// refs/replace, which every supported git honours, so this negative control
// is never optional. GIT_NO_REPLACE_OBJECTS=1 is the defence.
func TestReplaceRefsCannotHideCommittedChanges(t *testing.T) {
	h, base, p, x := graftRepo(t)
	h.git("replace", "--graft", x, p)
	h.git("replace", "--graft", base, x)
	if !graftTook(h, base, x) {
		t.Fatal("git replace --graft did not take")
	}
	assertPlainGitFooled(t, h)
	assertBuildToolSeesBothCommits(t, h)
}

// forgeCommitGraphTree rewrites the root tree that
// .git/objects/info/commit-graph records for a commit, from one tree id to
// another. Git takes a commit's tree from the graph instead of reading the
// commit object, and does not check the file's trailing checksum when it
// loads it, so swapping the 20 bytes is enough.
func forgeCommitGraphTree(h hostileRepo, from, to string) {
	h.t.Helper()
	path := filepath.Join(h.dir, ".git", "objects", "info", "commit-graph")
	data, err := os.ReadFile(path)
	if err != nil {
		h.t.Fatal(err)
	}
	oldID, err1 := hex.DecodeString(from)
	newID, err2 := hex.DecodeString(to)
	if err1 != nil || err2 != nil || len(oldID) != 20 || len(newID) != 20 {
		h.t.Fatalf("tree ids %q %q are not SHA-1 ids", from, to)
	}
	if bytes.Count(data, oldID) != 1 {
		h.t.Fatalf("tree %s is not recorded exactly once in the commit-graph", from)
	}
	// Git writes the file read-only. Root writes over that anyway; a CI
	// runner's user cannot, so make it writable first.
	if err := os.Chmod(path, 0o600); err != nil {
		h.t.Fatal(err)
	}
	if err := os.WriteFile(path, bytes.Replace(data, oldID, newID, 1), 0o600); err != nil {
		h.t.Fatal(err)
	}
}

// layerOutput runs one hardening layer by itself: git with the given
// arguments and the hardened environment plus extra entries (which win,
// being last).
func layerOutput(h hostileRepo, args []string, extraEnv ...string) string {
	h.t.Helper()
	git := hostGit(h.t, h.dir)
	cmd := exec.Command(git.Program, args...)
	cmd.Dir = h.dir
	cmd.Env = append(git.Environment(), extraEnv...)
	out, err := cmd.Output()
	if err != nil {
		h.t.Fatalf("git %v: %v", args, err)
	}
	return string(out)
}

// TestCommitGraphCannotSwapACommitsTree: a planted commit-graph that
// records the base's tree for HEAD makes a diff between two commits ("git
// diff base HEAD") list nothing, while git exits 0. A three-dot diff reads
// HEAD from its object and is not fooled, but the build tool falls back to
// the two-dot form when the base shares no history with HEAD, so the base
// here is an orphan commit with the original base's tree.
func TestCommitGraphCannotSwapACommitsTree(t *testing.T) {
	h := ciEditRepo(t)
	h.git("branch", "-f", "base", h.git("commit-tree", "base^{tree}", "-m", "orphan base"))
	baseID, headID := h.git("rev-parse", "base"), h.git("rev-parse", "HEAD")
	headTree, baseTree := h.git("rev-parse", "HEAD^{tree}"), h.git("rev-parse", "base^{tree}")
	if out := plainOutput(h, "merge-base", "base", "HEAD"); out != "" {
		t.Fatalf("the orphan base shares history with HEAD: %q", out)
	}
	h.git("commit-graph", "write", "--reachable")
	forgeCommitGraphTree(h, headTree, baseTree)
	if out := plainOutput(h, "diff", "--name-only", baseID, headID, "--"); out != "" {
		t.Fatalf("negative control: the forged commit-graph did not hide ci.yml: %q", out)
	}
	files, err := changedFiles(t, h.dir, "base")
	if err != nil || len(files) != 1 || files[0] != CIWorkflowPath {
		t.Fatalf("changed files = %q, %v; want [%s]", files, err, CIWorkflowPath)
	}
	patch, err := getFileDiff(hostGit(t, h.dir), h.dir, "base", CIWorkflowPath)
	if err != nil || !strings.Contains(patch, "+    runs-on: ubuntu-24.04\n") {
		t.Fatalf("hardened patch = %q, %v", patch, err)
	}
	if !AnalyzeCIWorkflowChanges(hostGit(t, h.dir), h.dir, "base").RequiresFullRebuild {
		t.Fatal("a forged commit-graph hid the shared ci.yml edit")
	}
	// Each layer is needed. Without the -c setting the graph is on by
	// default; with an inherited GIT_TEST_COMMIT_GRAPH=1 winning over the
	// environment override, git ignores core.commitGraph=false.
	full := gitexec.Args("diff", "--name-only", baseID, headID, "--")
	var withoutConfig []string
	for i := 0; i < len(full); i++ {
		if full[i] == "-c" && i+1 < len(full) && full[i+1] == "core.commitGraph=false" {
			i++
			continue
		}
		withoutConfig = append(withoutConfig, full[i])
	}
	if len(withoutConfig) != len(full)-2 {
		t.Fatal("core.commitGraph=false is not among the hardened arguments")
	}
	if out := layerOutput(h, withoutConfig); out != "" {
		t.Fatalf("without core.commitGraph=false the graph was not read: %q", out)
	}
	if out := layerOutput(h, full, "GIT_TEST_COMMIT_GRAPH=1"); out != "" {
		t.Fatalf("GIT_TEST_COMMIT_GRAPH=1 did not override core.commitGraph=false: %q", out)
	}
	if out := layerOutput(h, full); out != CIWorkflowPath+"\n" {
		t.Fatalf("hardened diff = %q", out)
	}
	// The build tool's own environment override wins over an inherited one.
	t.Setenv("GIT_TEST_COMMIT_GRAPH", "1")
	files, err = changedFiles(t, h.dir, "base")
	if err != nil || len(files) != 1 || files[0] != CIWorkflowPath {
		t.Fatalf("with GIT_TEST_COMMIT_GRAPH=1 inherited, changed files = %q, %v", files, err)
	}
}

// TestUnreadableCommitCannotHideBranchChanges: before git 2.45, merge-base
// that cannot read a commit it walks says "no merge base", the answer for
// unrelated histories. Main is c1-c2-m1-m2-m3 and the branch is c2-b1;
// b1 and m3 add the same file. With m1's object gone, comparing the two
// tips directly reports only main's other edit and drops the branch's own
// file. Through the production assembly (adapter + gitrunner), change
// detection must fail instead, so the build falls back to everything.
func TestUnreadableCommitCannotHideBranchChanges(t *testing.T) {
	if _, err := exec.LookPath("git"); err != nil {
		t.Skip("git is not installed")
	}
	h := hostileRepo{t: t, dir: filepath.Join(t.TempDir(), "repo"),
		env: probeEnv()}
	if err := os.MkdirAll(h.dir, 0o755); err != nil {
		t.Fatal(err)
	}
	commit := func(rel, body, msg string) string {
		h.write(rel, body)
		h.git("add", "-A")
		h.git("-c", "gc.auto=0", "commit", "-qm", msg)
		return h.git("rev-parse", "HEAD")
	}
	h.git("init", "-q", "-b", "main")
	commit("code/a.txt", "one\n", "c1")
	commit("code/a.txt", "two\n", "c2")
	h.git("checkout", "-q", "-b", "branch")
	commit("code/x.txt", "same\n", "b1")
	h.git("checkout", "-q", "main")
	m1 := commit("code/a.txt", "three\n", "m1")
	commit("code/a.txt", "four\n", "m2")
	commit("code/x.txt", "same\n", "m3")
	h.git("checkout", "-q", "branch")

	files, err := changedFiles(t, h.dir, "main")
	if err != nil || strings.Join(files, ",") != "code/x.txt" {
		t.Fatalf("intact repository: %v, %v", files, err)
	}
	// Git writes loose objects read-only, which Windows will not delete.
	object := filepath.Join(h.dir, ".git", "objects", m1[:2], m1[2:])
	if err := os.Chmod(object, 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.Remove(object); err != nil {
		t.Fatal(err)
	}
	// Negative control: comparing the tips directly drops code/x.txt.
	cmd := exec.Command("git", "diff", "--name-only", "main", "HEAD")
	cmd.Dir, cmd.Env = h.dir, h.env
	if out, err := cmd.Output(); err != nil || strings.TrimSpace(string(out)) != "code/a.txt" {
		t.Fatalf("control: direct diff = %q, %v; want it to drop code/x.txt", out, err)
	}
	files, err = changedFiles(t, h.dir, "main")
	var diffErr *DiffError
	if !errors.As(err, &diffErr) {
		t.Fatalf("unreadable commit: %v, %v; want a DiffError so the build falls back", files, err)
	}
}
