//go:build linux && amd64

package main

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/sandbox"
)

const nativeBuildFixtureSource = `package main
import (
  "os"
)
func main() {
  if len(os.Args) != 4 { os.Exit(31) }
  switch os.Args[1] {
  case "build":
    if err := os.WriteFile(os.Args[2], []byte(os.Args[3]), 0600); err != nil { os.Exit(32) }
  case "test":
    got, err := os.ReadFile(os.Args[2])
    if err != nil || string(got) != os.Args[3] { os.Exit(33) }
  default:
    os.Exit(34)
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
	repo := filepath.Join(base, "repo")
	pkg := filepath.Join(repo, "pkg")
	if err := os.MkdirAll(pkg, 0o700); err != nil {
		t.Fatal(err)
	}
	const payload = "n2-exact-handoff-bytes"
	buildFile := "kiln 1\napp:\n  tools: fixture\n  outputs: artifact.bin\n  build:\n    fixture build artifact.bin n2-exact-handoff-bytes\n  test:\n    fixture test artifact.bin n2-exact-handoff-bytes\n"
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(buildFile), 0o600); err != nil {
		t.Fatal(err)
	}
	toolSum := sha256.Sum256(toolBytes)
	outSum := sha256.Sum256([]byte(payload))
	home, err := nativeUserHome()
	if err != nil {
		t.Fatal(err)
	}
	badPin := "fixture=" + strings.Repeat("0", 64) + "@" + tool
	badCmd := exec.Command(cli, "build", "--check", "--root", repo, "--package", "pkg", "--tool", badPin)
	badCmd.Dir = base
	badCmd.Env = setEnvValues(os.Environ(), map[string]string{"HOME": home})
	var badStdout, badStderr strings.Builder
	badCmd.Stdout, badCmd.Stderr = &badStdout, &badStderr
	if err := badCmd.Run(); err == nil || badStdout.Len() != 0 || badStderr.String() != "kiln: TOOL_PIN\n" {
		t.Fatalf("wrong digest result err=%v stdout=%q stderr=%q", err, badStdout.String(), badStderr.String())
	}
	cmd := exec.Command(cli, "build", "--check", "--root", repo, "--package", "pkg", "--tool", fmt.Sprintf("fixture=%s@%s", hex.EncodeToString(toolSum[:]), tool))
	cmd.Dir = base
	cmd.Env = setEnvValues(os.Environ(), map[string]string{"HOME": home})
	var stdout, stderr strings.Builder
	cmd.Stdout, cmd.Stderr = &stdout, &stderr
	if err := cmd.Run(); err != nil {
		evidence := inspectNativeBuildStepForTest(t, repo, "pkg", home, cli, fmt.Sprintf("fixture=%s@%s", hex.EncodeToString(toolSum[:]), tool))
		t.Fatalf("static kiln build --check: %v, stderr=%q stdout=%q; private NativeStep evidence: %s", err, stderr.String(), stdout.String(), evidence)
	}
	want := fmt.Sprintf(`{"schema":"kiln.native-run.v1","package":"pkg","target":"app","build_steps":1,"test_steps":1,"tools":[{"name":"fixture","sha256":"%s"}],"outputs":[{"path":"artifact.bin","size":%d,"sha256":"%s"}]}`+"\n", hex.EncodeToString(toolSum[:]), len(payload), hex.EncodeToString(outSum[:]))
	if stdout.String() != want {
		t.Fatalf("receipt bytes differ\n got: %q\nwant: %q", stdout.String(), want)
	}
	if stderr.Len() != 0 {
		t.Fatalf("success wrote stderr: %q", stderr.String())
	}
	if _, err := os.Stat(filepath.Join(repo, "pkg", "artifact.bin")); !os.IsNotExist(err) {
		t.Fatalf("output escaped disposable workspaces: %v", err)
	}
}

// inspectNativeBuildStepForTest reports the sealed private API result only in
// the test failure. Production diagnostics remain fixed and path-free.
func inspectNativeBuildStepForTest(t *testing.T, root, pkg, home, runner, pin string) string {
	t.Helper()
	prepared, err := prepareNativeRunWithRunnerForTest(root, pkg, home, runner, []string{pin})
	if err != nil {
		return fmt.Sprintf("prepare error=%v", err)
	}
	defer func() {
		if prepared.Layout != nil {
			_ = prepared.Close()
		}
	}()
	cfg := prepared.Configs["build:0"]
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	result, runErr := sandbox.RunNativeStep(ctx, sandbox.NativeStepRequest{
		RunnerPath: prepared.Executables.RunnerPath, ConfigPath: cfg.Path, ConfigSHA256: cfg.SHA256,
		Action: ".", Workspace: prepared.Build.Path, Argv: []string{"fixture", "build", "artifact.bin", "n2-exact-handoff-bytes"},
	})
	if result.Quiescent {
		cleanupErr := cleanupPreparedNativeRun(prepared)
		return fmt.Sprintf("result=%+v error=%v cleanup=%v", result, runErr, cleanupErr)
	}
	return fmt.Sprintf("result=%+v error=%v unknown-quiescence-residue=%s", result, runErr, prepared.Layout.RunID)
}

func prepareNativeRunWithRunnerForTest(root, pkg, home, runner string, rawPins []string) (*nativePreparedRun, error) {
	frozen, err := prepareFrozenNativePlan(root, pkg)
	if err != nil {
		return nil, err
	}
	var l *nativeLayout
	var prepared *nativePreparedRun
	complete := false
	defer func() {
		if complete {
			return
		}
		if prepared != nil {
			_ = cleanupPreparedNativeRun(prepared)
			return
		}
		if l != nil {
			_ = cleanupNativeLayout(l)
		}
		_ = frozen.Close()
	}()
	if err := validateNativeRunPlan(frozen.Plan); err != nil {
		return nil, err
	}
	if err := checkNativeReceiptBudget(frozen.Plan, maxNativeReceiptBytes); err != nil {
		return nil, err
	}
	l, err = createNativeLayout(home, root)
	if err != nil {
		return nil, err
	}
	runnerBytes, err := os.ReadFile(runner)
	if err != nil {
		return nil, err
	}
	runnerDigest := nativeDigest(runnerBytes)
	stagedRunner, runnerIdentity, err := stageNativeExecutable(l.dir("runner"), l.RunnerPath, "kiln", runnerBytes, runnerDigest, maxNativeExecutableBytes)
	if err != nil {
		return nil, err
	}
	pins, err := parseNativeToolPins(rawPins, frozen.Plan.Tools)
	if err != nil {
		return nil, err
	}
	tools, total, err := stageNativePinnedTools(l, pins, int64(len(runnerBytes)))
	if err != nil {
		return nil, err
	}
	prepared = &nativePreparedRun{Frozen: frozen, Plan: frozen.Plan, Layout: l, Configs: map[string]nativeSealedConfig{}}
	prepared.Executables = nativeStagedExecutables{RunnerPath: stagedRunner, RunnerSHA256: runnerDigest, RunnerSize: int64(len(runnerBytes)), RunnerIdentity: runnerIdentity, Tools: tools, TotalBytes: total}
	if err := prepared.Executables.Verify(l); err != nil {
		return nil, err
	}
	prepared.Build, prepared.Test, err = createNativePhaseWorkspaces(l, frozen)
	if err != nil {
		return nil, err
	}
	for _, phase := range prepared.Plan.Phases {
		workspace := prepared.Build
		if phase.Name == "test" {
			workspace = prepared.Test
		}
		for index, step := range phase.Steps {
			if step.Kind != "tool" {
				continue
			}
			cfg, data, digest, configPath, err := sealNativeStepConfig(l, prepared.Executables, workspace.Path, phase.Name, index)
			if err != nil {
				return nil, err
			}
			prepared.Configs[fmt.Sprintf("%s:%d", phase.Name, index)] = nativeSealedConfig{Config: cfg, Bytes: data, SHA256: digest, Path: configPath}
		}
	}
	complete = true
	return prepared, nil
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
