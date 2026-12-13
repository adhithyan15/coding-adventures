//go:build linux && amd64

package main

import (
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"
	"testing"
	"time"
)

const nativeBuildFixtureSource = `package main
import (
  "errors"
  "os"
  "net"
	"path/filepath"
  "strings"
  "syscall"
  "time"
)
func hiddenPrivatePaths(configName string) bool {
  toolsDir := os.Getenv("PATH")
  if !filepath.IsAbs(toolsDir) { return false }
  for _, hidden := range []string{
    filepath.Join(toolsDir, "..", "runner", "kiln"),
    filepath.Join(toolsDir, "..", "control"),
    filepath.Join(toolsDir, "..", "control", configName),
  } {
    if _, err := os.Stat(hidden); !errors.Is(err, syscall.ENOENT) { return false }
  }
  return true
}
func main() {
  if len(os.Args) < 2 { os.Exit(31) }
  switch os.Args[1] {
  case "capture-build":
    if len(os.Args) != 4 || !hiddenPrivatePaths("build-001.json") { os.Exit(51) }
    input, err := os.ReadFile(os.Args[2])
    if err != nil || string(input) != "capture frozen input" { os.Exit(52) }
    if err := os.WriteFile(os.Args[3], input, 0600); err != nil { os.Exit(53) }
    if err := os.WriteFile(os.Args[2], []byte("build copy mutation"), 0600); err != nil { os.Exit(54) }
  case "capture-test":
    if len(os.Args) != 5 || !hiddenPrivatePaths("test-000.json") { os.Exit(55) }
    output, err := os.ReadFile(os.Args[2])
    if err != nil || string(output) != "capture frozen input" { os.Exit(56) }
    input, err := os.ReadFile(os.Args[3])
    if err != nil || string(input) != "capture frozen input" { os.Exit(57) }
    extra, err := os.ReadFile(os.Args[4])
    if err != nil || string(extra) != "capture test-only input" { os.Exit(58) }
    if err := os.Remove(os.Args[2]); err != nil { os.Exit(59) }
  case "build":
    if len(os.Args) != 8 { os.Exit(31) }
    if !hiddenPrivatePaths("build-000.json") { os.Exit(47) }
    input, err := os.ReadFile(os.Args[4])
    if err != nil || string(input) != os.Args[5] { os.Exit(32) }
    if err := os.WriteFile(os.Args[2], []byte(os.Args[3]), 0600); err != nil { os.Exit(33) }
    if err := os.WriteFile(os.Args[4], []byte(os.Args[6]), 0600); err != nil { os.Exit(34) }
    if err := os.WriteFile(os.Args[7], []byte("unlisted scratch"), 0600); err != nil { os.Exit(35) }
  case "test":
    if len(os.Args) != 8 { os.Exit(31) }
    got, err := os.ReadFile(os.Args[2])
    if err != nil || string(got) != os.Args[3] { os.Exit(36) }
    input, err := os.ReadFile(os.Args[4])
    if err != nil || string(input) != os.Args[5] { os.Exit(37) }
    if _, err := os.Stat(os.Args[6]); !os.IsNotExist(err) { os.Exit(38) }
    allowed := map[string]bool{"PATH": true, "HOME": true, "TMPDIR": true, "LC_ALL": true, "SOURCE_DATE_EPOCH": true}
    for _, entry := range os.Environ() {
      key, _, ok := strings.Cut(entry, "=")
      if !ok || !allowed[key] { os.Exit(39) }
      delete(allowed, key)
    }
    if len(allowed) != 0 { os.Exit(40) }
    if !hiddenPrivatePaths("test-000.json") { os.Exit(47) }
    conn, err := net.DialTimeout("tcp", "192.0.2.1:80", 250*time.Millisecond)
    if err == nil { conn.Close(); os.Exit(41) }
    hostConn, err := net.DialTimeout("tcp", os.Args[7], 250*time.Millisecond)
    if err == nil { hostConn.Close(); os.Exit(46) }
  case "fail-build":
    os.Exit(42)
  case "fail-test":
    os.Exit(43)
  case "fail-late":
    os.Exit(44)
  default:
    os.Exit(45)
  }
}
`

func TestSandboxNativeBuildCheck(t *testing.T) {
	base := t.TempDir()
	goPath, err := exec.LookPath("go")
	if err != nil {
		t.Fatal(err)
	}
	toolSrc := filepath.Join(base, "fixture-src")
	if err := os.Mkdir(toolSrc, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(toolSrc, "main.go"), []byte(nativeBuildFixtureSource), 0o600); err != nil {
		t.Fatal(err)
	}
	tool := filepath.Join(base, "fixture-tool")
	buildEnv := setEnvValues(os.Environ(), map[string]string{"CGO_ENABLED": "0", "GO111MODULE": "off", "GOTOOLCHAIN": "local"})
	toolCmd := exec.Command(goPath, "build", "-o", tool, ".")
	toolCmd.Dir, toolCmd.Env = toolSrc, buildEnv
	if out, err := toolCmd.CombinedOutput(); err != nil {
		t.Fatalf("build static fixture tool: %v\n%s", err, out)
	}
	cli := filepath.Join(base, "kiln-static")
	cliCmd := exec.Command(goPath, "build", "-o", cli, ".")
	cliCmd.Dir = "."
	cliCmd.Env = setEnvValues(os.Environ(), map[string]string{"CGO_ENABLED": "0", "GOTOOLCHAIN": "local"})
	if out, err := cliCmd.CombinedOutput(); err != nil {
		t.Fatalf("build static Kiln CLI: %v\n%s", err, out)
	}
	toolBytes, err := os.ReadFile(tool)
	if err != nil {
		t.Fatal(err)
	}
	cliBytes, err := os.ReadFile(cli)
	if err != nil {
		t.Fatal(err)
	}
	if err := checkNativeStaticELF(toolBytes); err != nil {
		t.Fatalf("CGO0 fixture helper does not meet the admitted ELF profile: %v", err)
	}
	if err := checkNativeStaticELF(cliBytes); err != nil {
		t.Fatalf("CGO0 Kiln CLI does not meet the admitted ELF profile: %v", err)
	}
	home, err := nativeUserHome()
	if err != nil {
		t.Fatal(err)
	}
	t.Run("builtin-only", func(t *testing.T) { runNativeBuiltinBuildCheck(t, cli, base, home) })
	t.Run("pinned-static-tool", func(t *testing.T) { runNativeStaticToolBuildCheck(t, cli, tool, toolBytes, base, home) })
	t.Run("captured-static-tool", func(t *testing.T) {
		// The helper's test binary itself becomes the staged native runner.
		// Build it statically without changing other sandbox test profiles.
		cmd := exec.Command(goPath, "test", "-count=1", "-v", "-timeout=2m", "-run=^TestNativeSnapshotFixtureHelper$", ".")
		cmd.Env = setEnvValues(os.Environ(), map[string]string{"CGO_ENABLED": "0", "GOTOOLCHAIN": "local", "KILN_CAPTURE_STRICT_TOOL": tool})
		out, err := cmd.CombinedOutput()
		if err != nil || strings.Contains(string(out), "--- SKIP:") || !strings.Contains(string(out), "KILN11_CAPTURE_VERIFIED") {
			t.Fatalf("strict captured tool fixture failed or did not execute: %v\n%s", err, out)
		}
		t.Log(string(out))
	})
}

func runNativeBuiltinBuildCheck(t *testing.T, cli, base, home string) {
	t.Helper()
	repo := filepath.Join(base, "builtin-repo")
	pkg := filepath.Join(repo, "pkg")
	if err := os.MkdirAll(pkg, 0o700); err != nil {
		t.Fatal(err)
	}
	const input = "builtin exact bytes"
	if err := os.WriteFile(filepath.Join(pkg, "input.txt"), []byte(input), 0o600); err != nil {
		t.Fatal(err)
	}
	build := "kiln 1\napp:\n  inputs: input.txt\n  outputs: artifact.bin\n  build:\n    copy input.txt artifact.bin\n    mkdir build-dir\n    write build-dir/scratch \"unlisted scratch\"\n    remove build-dir/scratch\n    remove build-dir\n  test:\n    copy artifact.bin test-copy.bin\n    remove test-copy.bin\n    mkdir test-dir\n    write test-dir/marker \"test consumed output\"\n    remove test-dir/marker\n    remove test-dir\n"
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	first := runNativeBuildCLI(t, cli, base, repo, home, "")
	if first.err != nil || first.stderr != "" {
		t.Fatalf("builtin-only check err=%v stderr=%q stdout=%q", first.err, first.stderr, first.stdout)
	}
	digest := sha256.Sum256([]byte(input))
	want := fmt.Sprintf(`{"schema":"kiln.native-run.v1","package":"pkg","target":"app","build_steps":5,"test_steps":6,"tools":[],"outputs":[{"path":"artifact.bin","size":%d,"sha256":"%s"}]}`+"\n", len(input), hex.EncodeToString(digest[:]))
	if first.stdout != want {
		t.Fatalf("builtin receipt bytes differ\n got: %q\nwant: %q", first.stdout, want)
	}
	second := runNativeBuildCLI(t, cli, base, repo, home, "")
	if second.err != nil || second.stderr != "" || second.stdout != first.stdout {
		t.Fatalf("repeated builtin receipt differs or failed: err=%v stderr=%q\nfirst=%q\nsecond=%q", second.err, second.stderr, first.stdout, second.stdout)
	}
	if got, err := os.ReadFile(filepath.Join(pkg, "input.txt")); err != nil || string(got) != input {
		t.Fatalf("checkout input changed: bytes=%q err=%v", got, err)
	}
	if _, err := os.Stat(filepath.Join(pkg, "artifact.bin")); !os.IsNotExist(err) {
		t.Fatalf("build output escaped disposable workspaces: %v", err)
	}
	if _, err := os.Stat(filepath.Join(pkg, "build-dir")); !os.IsNotExist(err) {
		t.Fatalf("build workspace scratch escaped: %v", err)
	}
	runNativeBuildWithClosedStdout(t, cli, base, repo, home)
}

func runNativeBuildWithClosedStdout(t *testing.T, cli, base, repo, home string) {
	t.Helper()
	runsPath := filepath.Join(home, ".local", "share", "kiln", "native-n2", "runs")
	before, err := os.ReadDir(runsPath)
	if err != nil && !os.IsNotExist(err) {
		t.Fatal(err)
	}
	reader, writer, err := os.Pipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := reader.Close(); err != nil {
		t.Fatal(err)
	}
	cmd := exec.Command(cli, "build", "--check", "--root", repo, "--package", "pkg")
	cmd.Dir = base
	cmd.Env = setEnvValues(os.Environ(), map[string]string{"HOME": home})
	cmd.Stdout = writer
	var stderr strings.Builder
	cmd.Stderr = &stderr
	if err := cmd.Start(); err != nil {
		_ = writer.Close()
		t.Fatal(err)
	}
	if err := writer.Close(); err != nil {
		t.Fatal(err)
	}
	runErr := cmd.Wait()
	var exitErr *exec.ExitError
	if !errors.As(runErr, &exitErr) || exitErr.ExitCode() != 1 || stderr.String() != "kiln: INTERNAL\n" {
		t.Fatalf("closed stdout: err=%v stderr=%q; want exit 1 and fixed INTERNAL", runErr, stderr.String())
	}
	after, err := os.ReadDir(runsPath)
	if err != nil && !os.IsNotExist(err) {
		t.Fatal(err)
	}
	if len(after) != len(before) {
		t.Fatalf("closed-stdout failure left run residue: before=%d after=%d", len(before), len(after))
	}
}

func runNativeStaticToolBuildCheck(t *testing.T, cli, tool string, toolBytes []byte, base, home string) {
	t.Helper()
	repo := filepath.Join(base, "tool-repo")
	pkg := filepath.Join(repo, "pkg")
	if err := os.MkdirAll(pkg, 0o700); err != nil {
		t.Fatal(err)
	}
	const payload = "n2 *; literal handoff bytes"
	const originalInput = "frozen source bytes"
	hostListener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer hostListener.Close()
	hostControl := hostListener.Addr().String()
	hostProbe, err := net.DialTimeout("tcp", hostControl, 250*time.Millisecond)
	if err != nil {
		t.Fatalf("host-side loopback control listener is not reachable: %v", err)
	}
	_ = hostProbe.Close()
	if err := os.WriteFile(filepath.Join(pkg, "input.txt"), []byte(originalInput), 0o600); err != nil {
		t.Fatal(err)
	}
	buildFile := "kiln 1\napp:\n  inputs: input.txt\n  tools: fixture\n  outputs: artifact.bin\n  build:\n    fixture build artifact.bin \"n2 *; literal handoff bytes\" input.txt \"frozen source bytes\" \"build-only mutation\" scratch.tmp\n  test:\n    fixture test artifact.bin \"n2 *; literal handoff bytes\" input.txt \"frozen source bytes\" scratch.tmp \"" + hostControl + "\"\n"
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(buildFile), 0o600); err != nil {
		t.Fatal(err)
	}
	toolSum := sha256.Sum256(toolBytes)
	outSum := sha256.Sum256([]byte(payload))
	badPin := "fixture=" + strings.Repeat("0", 64) + "@" + tool
	badCmd := exec.Command(cli, "build", "--check", "--root", repo, "--package", "pkg", "--tool", badPin)
	badCmd.Dir = base
	badCmd.Env = setEnvValues(os.Environ(), map[string]string{"HOME": home})
	var badStdout, badStderr strings.Builder
	badCmd.Stdout, badCmd.Stderr = &badStdout, &badStderr
	if err := badCmd.Run(); err == nil || badStdout.Len() != 0 || badStderr.String() != "kiln: TOOL_PIN\n" {
		t.Fatalf("wrong digest result err=%v stdout=%q stderr=%q", err, badStdout.String(), badStderr.String())
	}
	toolArg := fmt.Sprintf("fixture=%s@%s", hex.EncodeToString(toolSum[:]), tool)
	first := runNativeBuildCLI(t, cli, base, repo, home, toolArg)
	if first.err != nil {
		t.Fatalf("static kiln build --check: %v, stderr=%q stdout=%q", first.err, first.stderr, first.stdout)
	}
	want := fmt.Sprintf(`{"schema":"kiln.native-run.v1","package":"pkg","target":"app","build_steps":1,"test_steps":1,"tools":[{"name":"fixture","sha256":"%s"}],"outputs":[{"path":"artifact.bin","size":%d,"sha256":"%s"}]}`+"\n", hex.EncodeToString(toolSum[:]), len(payload), hex.EncodeToString(outSum[:]))
	if first.stdout != want {
		t.Fatalf("receipt bytes differ\n got: %q\nwant: %q", first.stdout, want)
	}
	if first.stderr != "" {
		t.Fatalf("success wrote stderr: %q", first.stderr)
	}
	second := runNativeBuildCLI(t, cli, base, repo, home, toolArg)
	if second.err != nil || second.stdout != first.stdout || second.stderr != "" {
		t.Fatalf("repeated receipt differs or failed: err=%v stderr=%q\nfirst=%q\nsecond=%q", second.err, second.stderr, first.stdout, second.stdout)
	}
	assertNativeBuildFailure(t, cli, base, repo, home, toolArg, "fail-build", "build", 1)
	assertNativeBuildFailure(t, cli, base, repo, home, toolArg, "fail-test", "test", 1)
	if got, err := os.ReadFile(filepath.Join(pkg, "input.txt")); err != nil || string(got) != originalInput {
		t.Fatalf("checkout input changed: bytes=%q err=%v", got, err)
	}
	if _, err := os.Stat(filepath.Join(pkg, "artifact.bin")); !os.IsNotExist(err) {
		t.Fatalf("build output escaped disposable workspaces: %v", err)
	}
	if _, err := os.Stat(filepath.Join(pkg, "scratch.tmp")); !os.IsNotExist(err) {
		t.Fatalf("unlisted scratch escaped disposable workspaces: %v", err)
	}
}

type nativeBuildCLIResult struct {
	stdout, stderr string
	err            error
}

func runNativeBuildCLI(t *testing.T, cli, base, repo, home, toolArg string) nativeBuildCLIResult {
	t.Helper()
	args := []string{"build", "--check", "--root", repo, "--package", "pkg"}
	if toolArg != "" {
		args = append(args, "--tool", toolArg)
	}
	cmd := exec.Command(cli, args...)
	cmd.Dir = base
	cmd.Env = setEnvValues(os.Environ(), map[string]string{"HOME": home})
	var stdout, stderr strings.Builder
	cmd.Stdout, cmd.Stderr = &stdout, &stderr
	err := cmd.Run()
	return nativeBuildCLIResult{stdout: stdout.String(), stderr: stderr.String(), err: err}
}

func assertNativeBuildFailure(t *testing.T, cli, base, repo, home, toolArg, mode, phase string, step int) {
	t.Helper()
	writeBuild := "fixture build artifact.bin \"n2 *; literal handoff bytes\" input.txt \"frozen source bytes\" \"build-only mutation\" scratch.tmp"
	writeTest := "fixture test artifact.bin \"n2 *; literal handoff bytes\" input.txt \"frozen source bytes\" scratch.tmp"
	build := writeBuild
	testSteps := writeTest
	if mode == "fail-build" {
		build = "fixture fail-build"
		testSteps = "fixture fail-late"
	} else {
		testSteps = "fixture fail-test\n    fixture fail-late"
	}
	content := "kiln 1\napp:\n  inputs: input.txt\n  tools: fixture\n  outputs: artifact.bin\n  build:\n    " + build + "\n  test:\n    " + testSteps + "\n"
	if err := os.WriteFile(filepath.Join(repo, "pkg", "BUILD"), []byte(content), 0o600); err != nil {
		t.Fatal(err)
	}
	got := runNativeBuildCLI(t, cli, base, repo, home, toolArg)
	want := fmt.Sprintf("kiln: STEP [phase=%s step=%d] [run=", phase, step)
	if got.err == nil || got.stdout != "" || !strings.HasPrefix(got.stderr, want) || !strings.HasSuffix(got.stderr, "]\n") || strings.Count(got.stderr, "\n") != 1 || len(got.stderr) > 256 {
		t.Fatalf("%s failure err=%v stdout=%q stderr=%q", phase, got.err, got.stdout, got.stderr)
	}
	runID := strings.TrimSuffix(strings.TrimPrefix(got.stderr, want), "]\n")
	if len(runID) != 16 || !regexp.MustCompile(`^[0-9a-f]{16}$`).MatchString(runID) {
		t.Fatalf("failure diagnostic did not contain a bounded run ID: %q", got.stderr)
	}
	if _, err := os.Stat(filepath.Join(home, ".local", "share", "kiln", "native-n2", "runs", runID)); !os.IsNotExist(err) {
		t.Fatalf("quiescent failed run was not cleaned: %v", err)
	}
}

func setEnvValues(env []string, values map[string]string) []string {
	out := make([]string, 0, len(env)+len(values))
	for _, item := range env {
		key, _, ok := strings.Cut(item, "=")
		if ok {
			if _, replace := values[key]; replace {
				continue
			}
		}
		out = append(out, item)
	}
	for key, value := range values {
		out = append(out, key+"="+value)
	}
	return out
}
