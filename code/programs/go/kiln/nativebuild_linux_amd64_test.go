//go:build linux && amd64

package main

import (
	"debug/elf"
	"encoding/binary"
	"errors"
	"fmt"
	"os"
	"os/user"
	"path/filepath"
	"reflect"
	"strings"
	"syscall"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/sandbox"
)

// minimalStaticELF is a small ELF64 executable image with one executable
// PT_LOAD and no interpreter or dynamic table. Tests use it as pinned bytes;
// it is profiled and copied but never launched.
func minimalStaticELF() []byte {
	const header, program = 64, 56
	b := make([]byte, header+program)
	copy(b, []byte{0x7f, 'E', 'L', 'F', 2, 1, 1})
	b[16], b[17] = byte(elf.ET_EXEC), byte(elf.ET_EXEC>>8)
	binary.LittleEndian.PutUint16(b[18:20], uint16(elf.EM_X86_64))
	binary.LittleEndian.PutUint32(b[20:24], 1)
	binary.LittleEndian.PutUint64(b[24:32], 0x400078)
	binary.LittleEndian.PutUint64(b[32:40], header)
	binary.LittleEndian.PutUint16(b[52:54], header)
	binary.LittleEndian.PutUint16(b[54:56], program)
	binary.LittleEndian.PutUint16(b[56:58], 1)
	binary.LittleEndian.PutUint32(b[64:68], uint32(elf.PT_LOAD))
	binary.LittleEndian.PutUint32(b[68:72], uint32(elf.PF_R|elf.PF_X))
	binary.LittleEndian.PutUint64(b[72:80], 0)
	binary.LittleEndian.PutUint64(b[80:88], 0x400000)
	binary.LittleEndian.PutUint64(b[96:104], uint64(len(b)))
	binary.LittleEndian.PutUint64(b[104:112], uint64(len(b)))
	binary.LittleEndian.PutUint64(b[112:120], 0x1000)
	return b
}

func nativeTestLayout(t *testing.T) *nativeLayout {
	t.Helper()
	u, err := user.Current()
	if err != nil {
		t.Fatal(err)
	}
	base, err := os.MkdirTemp(u.HomeDir, ".kiln-n2-stage-")
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = os.RemoveAll(base) })
	l, err := createNativeLayout(base, t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = l.CloseDescriptors() })
	return l
}

func TestNativeUserHomeMatchesCurrentUser(t *testing.T) {
	got, err := nativeUserHome()
	if err != nil { t.Fatal(err) }
	want, err := os.UserHomeDir()
	if err != nil { t.Fatal(err) }
	if got != filepath.Clean(want) { t.Fatalf("home=%q want=%q",got,want) }
}

func TestNativeStaticProfileAndStagedDigestBoundaries(t *testing.T) {
	data := minimalStaticELF()
	if err := checkNativeStaticELF(data); err != nil {
		t.Fatalf("valid static image refused: %v", err)
	}
	if err := checkNativeStaticELF([]byte("not elf")); err == nil {
		t.Fatal("invalid ELF accepted")
	}
	if err := checkNativeStaticELF([]byte("not elf")); err == nil {
		t.Fatal("invalid ELF accepted")
	}

	l := nativeTestLayout(t)
	toolDir := l.dir("tools")
	path, err := stageNativeExecutable(toolDir, l.ToolsPath, "fixture", data, nativeDigest(data), int64(len(data)))
	if err != nil {
		t.Fatalf("exact size staging failed: %v", err)
	}
	if path != filepath.Join(l.ToolsPath, "fixture") {
		t.Fatalf("staged path=%q", path)
	}
	if _, err := stageNativeExecutable(toolDir, l.ToolsPath, "too-small", data, nativeDigest(data), int64(len(data)-1)); err == nil {
		t.Fatal("limit plus one accepted")
	}
}

func readCurrentExecutable(t *testing.T) []byte {
	t.Helper()
	b, err := os.ReadFile("/proc/self/exe")
	if err != nil {
		t.Fatal(err)
	}
	return b
}

func TestStageCurrentNativeExecutableFreezesTrustedImage(t *testing.T) {
	l := nativeTestLayout(t)
	data := readCurrentExecutable(t)
	profileErr := checkNativeStaticELF(data)
	path, digest, size, err := stageCurrentNativeExecutable(l)
	if profileErr != nil {
		if err == nil {
			t.Fatal("unsupported running image was staged")
		}
		return
	}
	if err != nil {
		t.Fatalf("supported running image failed to stage: %v", err)
	}
	if size != int64(len(data)) || digest != nativeDigest(data) || path != filepath.Join(l.RunnerPath, "kiln") {
		t.Fatalf("staged runner=(%q,%q,%d)", path, digest, size)
	}
}

func TestNativePinnedToolAggregateIncludesRunner(t *testing.T) {
	l := nativeTestLayout(t)
	data := minimalStaticELF()
	input := filepath.Join(t.TempDir(), "fixture")
	if err := os.WriteFile(input, data, 0o500); err != nil {
		t.Fatal(err)
	}
	pin := nativeToolPin{Name: "fixture", SHA256: nativeDigest(data), Path: input}
	nearLimit := maxNativeExecutableTotalBytes - int64(len(data))
	tools, total, err := stageNativePinnedTools(l, []nativeToolPin{pin}, nearLimit)
	if err != nil {
		t.Fatalf("exact aggregate limit failed: %v", err)
	}
	if total != maxNativeExecutableTotalBytes || len(tools) != 1 {
		t.Fatalf("total=%d tools=%d", total, len(tools))
	}
	_, _, err = stageNativePinnedTools(l, []nativeToolPin{{Name: "other", SHA256: nativeDigest(data), Path: input}}, nearLimit+1)
	if err == nil {
		t.Fatal("aggregate limit plus one accepted")
	}
}

func TestNativeToolPinParsingAndWorstCaseReceipt(t *testing.T) {
	path := filepath.Join(t.TempDir(), "tool")
	digest := strings.Repeat("a", 64)
	pins, err := parseNativeToolPins([]string{"compiler=" + digest + "@" + path}, []string{"compiler"})
	if err != nil || len(pins) != 1 || pins[0].Path != path {
		t.Fatalf("pins=%+v err=%v", pins, err)
	}
	for _, raw := range [][]string{{}, {"extra=" + digest + "@" + path}, {"compiler=" + strings.ToUpper(digest) + "@" + path}, {"compiler=" + digest + "@" + path, "compiler=" + digest + "@" + path}} {
		if _, err := parseNativeToolPins(raw, []string{"compiler"}); err == nil {
			t.Fatalf("invalid pins accepted: %q", raw)
		}
	}
	plan := NativePlan{Package: ".", Target: "app", Tools: []string{"compiler"}, Outputs: []string{"out"}, Phases: []NativePlanPhase{{Name: "build", Steps: []NativePlanStep{{Kind: "tool", Name: "compiler"}}}, {Name: "test", Steps: []NativePlanStep{{Kind: "tool", Name: "compiler"}}}}}
	worst, err := nativeReceiptWorstCase(plan)
	if err != nil {
		t.Fatal(err)
	}
	if err := checkNativeReceiptBudget(plan, len(worst)); err != nil {
		t.Fatalf("exact receipt limit: %v", err)
	}
	if err := checkNativeReceiptBudget(plan, len(worst)-1); err == nil {
		t.Fatal("receipt limit plus one accepted")
	}
}

func TestNativeWorkspaceHandoffBuiltinsAndOutputLimits(t *testing.T) {
	l := nativeTestLayout(t)
	input := []byte("frozen input")
	frozen := &frozenNativePlan{
		Source: &frozenNativeSource{bytes: map[string][]byte{"demo/input.txt": input, "demo/tests/test.txt": []byte("test only")}},
		Plan:   NativePlan{Package: "demo", Inputs: []string{"input.txt"}, Phases: []NativePlanPhase{{Name: "build", Inputs: []string{"input.txt"}}, {Name: "test", Inputs: []string{"input.txt", "tests/test.txt"}}}},
	}
	build, test, err := createNativePhaseWorkspaces(l, frozen)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = build.Close(); _ = test.Close() })
	if b, err := build.readRegular("input.txt", 100); err != nil || string(b) != string(input) {
		t.Fatalf("build input=%q err=%v", b, err)
	}
	if st, err := os.Stat(filepath.Join(build.Path, "input.txt")); err != nil || st.Mode().Perm()&0o200 == 0 {
		t.Fatalf("frozen input is not writable in the action workspace: stat=%v err=%v", st, err)
	}
	if _, err := build.readRegular("tests/test.txt", 100); err == nil {
		t.Fatal("test-only input leaked into build")
	}
	if b, err := test.readRegular("tests/test.txt", 100); err != nil || string(b) != "test only" {
		t.Fatalf("test input=%q err=%v", b, err)
	}
	apply := func(name string, args ...string) error {
		return build.ApplyBuiltin(NativePlanStep{Kind: "builtin", Name: name, Argv: args})
	}
	if err := apply("mkdir", "nested"); err != nil {
		t.Fatal(err)
	}
	if err := apply("write", "nested/out.txt", "built"); err != nil {
		t.Fatal(err)
	}
	if err := apply("copy", "nested/out.txt", "copy.txt"); err != nil {
		t.Fatal(err)
	}
	if b, err := build.readRegular("copy.txt", 100); err != nil || string(b) != "built" {
		t.Fatalf("copy=%q err=%v", b, err)
	}
	if err := build.writeNew("missing/child", nil, 0o400, false); err == nil {
		t.Fatal("write created missing parents")
	}
	if err := apply("mkdir", "nested"); err == nil {
		t.Fatal("mkdir overwrote an existing directory")
	}

	boundary := make([]byte, maxNativeOutputBytes)
	if err := build.writeNew("out.bin", boundary, 0o400, false); err != nil {
		t.Fatal(err)
	}
	rows, err := build.collectOutputs([]string{"out.bin"})
	if err != nil || len(rows) != 1 || rows[0].Size != maxNativeOutputBytes {
		t.Fatalf("exact output boundary rows=%v err=%v", rows, err)
	}
	if err := build.writeNew("too-large.bin", append(boundary, 0), 0o400, false); err != nil {
		t.Fatal(err)
	}
	if _, err := build.collectOutputs([]string{"too-large.bin"}); err == nil {
		t.Fatal("per-file output limit plus one accepted")
	}
	if err := syscall.Mkfifo(filepath.Join(build.Path, "fifo-output"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := build.collectOutputs([]string{"fifo-output"}); err == nil {
		t.Fatal("FIFO output was admitted")
	}
	if err := os.Symlink("input.txt", filepath.Join(build.Path, "linked-output")); err != nil {
		t.Fatal(err)
	}
	if _, err := build.collectOutputs([]string{"linked-output"}); err == nil {
		t.Fatal("symlink output was admitted")
	}
	aggregateNames := make([]string, 0, 5)
	for i := 0; i < 4; i++ {
		name := fmt.Sprintf("aggregate-%d", i)
		if err := build.writeNew(name, boundary, 0o400, false); err != nil {
			t.Fatal(err)
		}
		aggregateNames = append(aggregateNames, name)
	}
	aggregate, err := build.collectOutputs(aggregateNames)
	if err != nil || len(aggregate) != 4 {
		t.Fatalf("exact aggregate output boundary rows=%d err=%v", len(aggregate), err)
	}
	if err := build.writeNew("aggregate-extra", []byte("x"), 0o400, false); err != nil {
		t.Fatal(err)
	}
	aggregateNames = append(aggregateNames, "aggregate-extra")
	if _, err := build.collectOutputs(aggregateNames); err == nil {
		t.Fatal("aggregate output limit plus one accepted")
	}
	if err := apply("remove", "copy.txt"); err != nil {
		t.Fatal(err)
	}
	if err := apply("remove", "nested"); err == nil {
		t.Fatal("nonempty directory removed")
	}
	if err := apply("remove", "nested/out.txt"); err != nil {
		t.Fatal(err)
	}
	if err := apply("remove", "nested"); err != nil {
		t.Fatal(err)
	}
	if err := apply("remove", "input.txt"); err != nil {
		t.Fatal(err)
	}
	if err := apply("remove", "input.txt"); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("missing remove err=%v", err)
	}
	if err := build.ApplyBuiltin(NativePlanStep{Kind: "tool", Name: "tool"}); err == nil {
		t.Fatal("tool step was accepted as builtin")
	}

	if err := build.writeNew("artifact", []byte("transfer"), 0o400, false); err != nil {
		t.Fatal(err)
	}
	transferred, err := transferNativeOutputs(build, test, []string{"artifact"})
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(transferred, []nativeReceiptOutput{{Path: "artifact", Size: 8, SHA256: nativeDigest([]byte("transfer"))}}) {
		t.Fatalf("receipt output=%+v", transferred)
	}
	if b, err := test.readRegular("artifact", 100); err != nil || string(b) != "transfer" {
		t.Fatalf("transferred bytes=%q err=%v", b, err)
	}
	if st, err := os.Stat(filepath.Join(test.Path, "artifact")); err != nil || st.Mode().Perm()&0o200 == 0 {
		t.Fatalf("transferred output is not writable in the test workspace: stat=%v err=%v", st, err)
	}
}

func TestNativePrivateLayoutAndSealedConfig(t *testing.T) {
	l := nativeTestLayout(t)
	workspace, err := openNativeWorkspace(l.BuildPath)
	if err != nil {
		t.Fatal(err)
	}
	defer workspace.Close()
	runnerBytes := minimalStaticELF()
	runnerPath, err := stageNativeExecutable(l.dir("runner"), l.RunnerPath, "kiln", runnerBytes, nativeDigest(runnerBytes), int64(len(runnerBytes)))
	if err != nil {
		t.Fatal(err)
	}
	exe := nativeStagedExecutables{RunnerPath: runnerPath, RunnerSHA256: nativeDigest(runnerBytes), RunnerSize: int64(len(runnerBytes))}
	cfg, data, digest, configPath, err := sealNativeStepConfig(l, exe, workspace.Path, "build", 0)
	if err != nil {
		t.Fatal(err)
	}
	if digest != nativeDigest(data) || configPath != filepath.Join(l.ControlPath, "build-000.json") {
		t.Fatalf("sealed digest/path mismatch %q %q", digest, configPath)
	}
	if cfg.KilnExe != runnerPath || !reflect.DeepEqual(cfg.RoRoots, []string{l.ToolsPath}) {
		t.Fatalf("unexpected config roots or runner: %+v", cfg)
	}
	if len(cfg.StateRoots) != 0 || len(cfg.Masks) != 0 {
		t.Fatalf("unexpected state or masks: %+v", cfg)
	}
	parsed, err := sandboxConfigFromBytes(data)
	if err != nil || parsed.KilnExe != runnerPath {
		t.Fatalf("config parse=%+v err=%v", parsed, err)
	}
}

func TestPrepareNativeRunStopsAtSealedPreparation(t *testing.T) {
	root := t.TempDir()
	pkg := filepath.Join(root, "demo")
	if err := os.MkdirAll(pkg, 0o700); err != nil {
		t.Fatal(err)
	}
	build := "kiln 1\napp:\n  inputs: (input.txt)\n  outputs: (out.txt)\n  tools: (fixture)\n  build:\n    fixture build\n  test:\n    fixture test\n"
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(pkg, "input.txt"), []byte("frozen"), 0o600); err != nil {
		t.Fatal(err)
	}
	fixture := minimalStaticELF()
	pinned := filepath.Join(t.TempDir(), "fixture")
	if err := os.WriteFile(pinned, fixture, 0o500); err != nil {
		t.Fatal(err)
	}
	userHome, err := os.UserHomeDir()
	if err != nil {
		t.Fatal(err)
	}
	home, err := os.MkdirTemp(userHome, ".kiln-n2-run-")
	if err != nil {
		t.Fatal(err)
	}
	defer os.RemoveAll(home)
	raw := []string{"fixture=" + nativeDigest(fixture) + "@" + pinned}
	if err := checkNativeStaticELF(readCurrentExecutable(t)); err != nil {
		_, err := prepareNativeRun(root, "demo", home, raw)
		if err == nil || !strings.Contains(err.Error(), "running executable profile") {
			t.Fatalf("unsupported runner was not refused before execution: %v", err)
		}
		return
	}
	run, err := prepareNativeRun(root, "demo", home, raw)
	if err != nil {
		t.Fatal(err)
	}
	defer run.Close()
	if run.Executables.TotalBytes != run.Executables.RunnerSize+int64(len(fixture)) {
		t.Fatalf("executable budget accounting=%d", run.Executables.TotalBytes)
	}
	if len(run.Configs) != 2 {
		t.Fatalf("sealed configs=%d want 2", len(run.Configs))
	}
	for _, cfg := range run.Configs {
		if cfg.SHA256 != nativeDigest(cfg.Bytes) {
			t.Fatal("config hash does not name sealed bytes")
		}
		parsed, err := sandbox.ParseConfig(cfg.Bytes)
		if err != nil || parsed.KilnExe != run.Executables.RunnerPath {
			t.Fatalf("sealed config parse=%v err=%v", parsed, err)
		}
	}
	staged, err := os.ReadFile(filepath.Join(run.Layout.ToolsPath, "fixture"))
	if err != nil || nativeDigest(staged) != nativeDigest(fixture) {
		t.Fatalf("staged pin hash mismatch err=%v", err)
	}
	if b, err := run.Build.readRegular("input.txt", 100); err != nil || string(b) != "frozen" {
		t.Fatalf("build handoff=%q err=%v", b, err)
	}
	if _, err := run.Test.readRegular("input.txt", 100); err != nil {
		t.Fatalf("test shared input missing: %v", err)
	}
	if len(run.Plan.Phases) != 2 {
		t.Fatal("prepared plan lost its phases")
	}
}

func TestPrepareNativeRunRejectsPlanBeforeOpeningToolPin(t *testing.T) {
	root := t.TempDir()
	pkg := filepath.Join(root, "demo")
	if err := os.MkdirAll(pkg, 0o700); err != nil {
		t.Fatal(err)
	}
	build := "kiln 1\napp:\n  tools: (fixture)\n  build:\n    fixture build\n"
	if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	digest := strings.Repeat("a", 64)
	_, err := prepareNativeRun(root, "demo", "", []string{"fixture=" + digest + "@/no/such/tool"})
	if err == nil || !strings.Contains(err.Error(), "test phase") {
		t.Fatalf("error=%v; plan admission did not precede pin opening", err)
	}
}

func sandboxConfigFromBytes(data []byte) (*sandbox.Config, error) { return sandbox.ParseConfig(data) }
