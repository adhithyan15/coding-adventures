//go:build linux && amd64

package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativecapture"
)

type nativeCaptureTestReceipt struct {
	Schema         string                 `json:"schema"`
	Package        string                 `json:"package"`
	Target         string                 `json:"target"`
	BuildSteps     int                    `json:"build_steps"`
	TestSteps      int                    `json:"test_steps"`
	Tools          []nativeReceiptTool    `json:"tools"`
	Outputs        []nativeReceiptOutput  `json:"outputs"`
	Snapshot       nativecapture.Snapshot `json:"snapshot"`
	SnapshotSHA256 string                 `json:"snapshot_sha256"`
}

// This fixture checker uses the standard JSON encoder and ordinary SHA-256,
// independently of the core's custom counting/emitting encoder. Exact bytes
// reject unknown/duplicate/case-folded fields and alternate JSON spellings.
func nativeCaptureFixtureJSON(value any) ([]byte, error) {
	var out bytes.Buffer
	encoder := json.NewEncoder(&out)
	encoder.SetEscapeHTML(false)
	if err := encoder.Encode(value); err != nil {
		return nil, err
	}
	return out.Bytes(), nil
}

func nativeCaptureFixtureIdentity(data []byte) nativecapture.Identity {
	return nativecapture.Identity{Size: int64(len(data)), SHA256: nativeDigest(data)}
}

func readNativeCaptureFixtureReceipt(raw []byte) (nativeCaptureTestReceipt, error) {
	var receipt nativeCaptureTestReceipt
	decoder := json.NewDecoder(bytes.NewReader(raw))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(&receipt); err != nil {
		return receipt, err
	}
	if err := decoder.Decode(new(any)); err != io.EOF {
		return receipt, fmt.Errorf("receipt has trailing data")
	}
	canonical, err := nativeCaptureFixtureJSON(receipt)
	if err != nil || !bytes.Equal(canonical, raw) {
		return receipt, fmt.Errorf("receipt is not canonical")
	}
	snapshot, err := nativeCaptureFixtureJSON(receipt.Snapshot)
	if err != nil || nativeDigest(snapshot) != receipt.SnapshotSHA256 {
		return receipt, fmt.Errorf("snapshot identity differs")
	}
	if receipt.Schema != nativecapture.ReceiptSchema || receipt.Snapshot.Schema != nativecapture.SnapshotSchema ||
		receipt.Snapshot.Profile != nativecapture.Profile || receipt.Snapshot.Package != receipt.Package ||
		receipt.Snapshot.Target != receipt.Target || len(receipt.Snapshot.Phases) != 2 ||
		receipt.Snapshot.Phases[0].Name != "build" || receipt.Snapshot.Phases[1].Name != "test" ||
		receipt.BuildSteps != len(receipt.Snapshot.Phases[0].Steps) || receipt.TestSteps != len(receipt.Snapshot.Phases[1].Steps) {
		return receipt, fmt.Errorf("snapshot profile or phase association differs")
	}
	products := receipt.Snapshot.Phases[1].ProductInputs
	if len(products) != len(receipt.Outputs) {
		return receipt, fmt.Errorf("snapshot product set differs")
	}
	for i, product := range products {
		output := receipt.Outputs[i]
		if product.Path != output.Path || product.Size != output.Size || product.SHA256 != output.SHA256 {
			return receipt, fmt.Errorf("snapshot product identity differs")
		}
	}
	return receipt, nil
}

func TestNativeCaptureV2BindsOriginalProducerFacts(t *testing.T) {
	requireStaticNativeTest(t)
	for _, selectedBuild := range []bool{false, true} {
		root := makeNativeBuiltinFixture(t)
		inputs := "input.txt"
		if selectedBuild {
			inputs = "(BUILD input.txt)"
		}
		build := "kiln 1\napp:\n  inputs: " + inputs + "\n  test-inputs: test.txt\n  outputs: (a.empty z.bin)\n  build:\n    write a.empty \"\"\n    copy input.txt z.bin\n  test:\n    remove z.bin\n    write z.bin \"private test mutation\"\n    remove a.empty\n"
		if err := os.WriteFile(filepath.Join(root, "pkg", "BUILD"), []byte(build), 0o600); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(filepath.Join(root, "pkg", "test.txt"), []byte("test-only"), 0o600); err != nil {
			t.Fatal(err)
		}
		prepared, err := prepareNativeRunVersion(root, "pkg", "", nil, 2)
		if err != nil {
			t.Fatal(err)
		}
		planBytes, err := nativeCaptureFixtureJSON(prepared.Plan)
		if err != nil {
			t.Fatal(err)
		}
		initialMode := prepared.Build.creationModes["input.txt"]
		cwd := []string{prepared.Build.Path, prepared.Test.Path}
		plan := prepared.Plan
		// Neither replacement of original host files nor the tracking map can
		// change the values already copied into the preflighted capture.
		prepared.Build.creationModes["input.txt"] = 0
		if err := os.WriteFile(filepath.Join(root, "pkg", "input.txt"), []byte("host changed"), 0o600); err != nil {
			t.Fatal(err)
		}
		var stdout bytes.Buffer
		if err := executePreparedNativeBuild(nativeExportControl(t), prepared, &stdout, nil); err != nil {
			t.Fatal(err)
		}
		receipt, err := readNativeCaptureFixtureReceipt(stdout.Bytes())
		if err != nil {
			t.Fatal(err)
		}
		snapshot := receipt.Snapshot
		if snapshot.FrozenBuild != nativeCaptureFixtureIdentity([]byte(build)) || snapshot.ExpandedPlan != nativeCaptureFixtureIdentity(planBytes) ||
			snapshot.Runner.Mode != 0o500 || snapshot.Runner.Size == 0 || len(snapshot.Tools) != 0 {
			t.Fatal("snapshot does not bind owned BUILD/plan/executor facts")
		}
		for _, file := range snapshot.SourceFiles {
			expected := map[string][]byte{"input.txt": []byte("frozen"), "test.txt": []byte("test-only"), "BUILD": []byte(build)}[file.Path]
			if file.Identity != nativeCaptureFixtureIdentity(expected) {
				t.Fatalf("source byte identity differs: %q", file.Path)
			}
		}
		for phaseIndex, phase := range plan.Phases {
			for index, step := range phase.Steps {
				argv, err := nativeCaptureFixtureJSON(append([]string{step.Name}, step.Argv...))
				if err != nil {
					t.Fatal(err)
				}
				row := snapshot.Phases[phaseIndex].Steps[index]
				if row.Argv != nativeCaptureFixtureIdentity(argv) || row.Cwd != nativeCaptureFixtureIdentity([]byte(cwd[phaseIndex])) || row.Configuration != nil {
					t.Fatal("actual builtin argv/cwd/config role differs")
				}
			}
		}
		for _, row := range snapshot.Phases[0].SourceInputs {
			if row.Path == "input.txt" && row.Mode != int(initialMode) {
				t.Fatal("source mode was recollected after preparation")
			}
		}
		if len(snapshot.SourceFiles) != 2+map[bool]int{false: 0, true: 1}[selectedBuild] ||
			len(snapshot.Phases[0].SourceInputs) != 1+map[bool]int{false: 0, true: 1}[selectedBuild] {
			t.Fatal("BUILD selection or test-only source role changed")
		}
		if len(receipt.Outputs) != 2 || receipt.Outputs[0].Size != 0 || receipt.Outputs[1].SHA256 != nativeDigest([]byte("frozen")) ||
			strings.Contains(stdout.String(), "private test mutation") || strings.Contains(stdout.String(), root) {
			t.Fatal("snapshot lost original products or emitted private invocation data")
		}
		for _, malformed := range [][]byte{
			append(append([]byte{}, stdout.Bytes()...), '\n'),
			bytes.Replace(stdout.Bytes(), []byte(`"schema":"kiln.native-run.v2"`), []byte(`"schema":"kiln.native-run.v1"`), 1),
			bytes.Replace(stdout.Bytes(), []byte(`"package":"pkg"`), []byte(`"package":"pkg","package":"pkg"`), 1),
		} {
			if _, err := readNativeCaptureFixtureReceipt(malformed); err == nil {
				t.Fatal("fixture checker accepted unsupported/noncanonical receipt")
			}
		}
	}
}

func TestNativeCaptureCLIRejectsUnsupportedOrRepeatedVersions(t *testing.T) {
	for _, selection := range [][]string{{"--receipt-version", "3"}, {"--receipt-version", "01"}, {"--receipt-version", ""}, {"--receipt-version", "2", "--receipt-version", "1"}} {
		var stdout, stderr bytes.Buffer
		args := append([]string{"--check", "--root", "/unopened", "--package", "pkg"}, selection...)
		if code := runNativeBuild(args, &stdout, &stderr); code != 2 || stdout.Len() != 0 || stderr.String() != "kiln: USAGE\n" {
			t.Fatalf("invalid receipt version reached admission: %d %q %q", code, stdout.String(), stderr.String())
		}
	}
}

func TestNativeCaptureCLIOptInPreservesExplicitV1(t *testing.T) {
	requireStaticNativeTest(t)
	root := makeNativeBuiltinFixture(t)
	var v1, explicitV1, v2, stderr bytes.Buffer
	base := []string{"--check", "--root", root, "--package", "pkg"}
	if runNativeBuild(base, &v1, &stderr) != 0 || runNativeBuild(append(append([]string{}, base...), "--receipt-version", "1"), &explicitV1, &stderr) != 0 ||
		runNativeBuild(append(append([]string{}, base...), "--receipt-version", "2"), &v2, &stderr) != 0 || stderr.Len() != 0 {
		t.Fatalf("version selection failed: %q", stderr.String())
	}
	if !bytes.Equal(v1.Bytes(), explicitV1.Bytes()) {
		t.Fatal("explicit v1 changed its exact existing bytes")
	}
	if _, err := readNativeCaptureFixtureReceipt(v2.Bytes()); err != nil {
		t.Fatal(err)
	}
}

func TestNativeCaptureInvocationMutationFailsBeforeBuiltinAndPublication(t *testing.T) {
	requireStaticNativeTest(t)
	for _, mutation := range []string{"argv", "cwd", "missing snapshot", "phase order", "missing test", "missing step"} {
		prepared, err := prepareNativeRunVersion(makeNativeBuiltinFixture(t), "pkg", "", nil, 2)
		if err != nil {
			t.Fatal(err)
		}
		switch mutation {
		case "argv":
			prepared.Plan.Phases[0].Steps[0].Argv[1] = "changed.bin"
		case "cwd":
			prepared.Build.Path += "-changed"
		case "missing snapshot":
			prepared.Capture = nil
		case "phase order":
			prepared.Plan.Phases[0], prepared.Plan.Phases[1] = prepared.Plan.Phases[1], prepared.Plan.Phases[0]
		case "missing test":
			prepared.Plan.Phases = prepared.Plan.Phases[:1]
		case "missing step":
			prepared.Plan.Phases[1].Steps = prepared.Plan.Phases[1].Steps[:1]
		}
		var stdout bytes.Buffer
		sink := &nativeRecordingOutputSink{}
		if err := executePreparedNativeBuild(nativeExportControl(t), prepared, &stdout, sink); err == nil || stdout.Len() != 0 || sink.calls != 0 {
			t.Fatalf("changed %s invocation published a result: %v", mutation, err)
		}
	}
}

func TestNativeCaptureV2FailureControlsPublishNoResult(t *testing.T) {
	requireStaticNativeTest(t)
	for _, mode := range []string{"test failure", "cancel", "timeout", "cleanup failure", "sink failure", "stdout failure"} {
		t.Run(mode, func(t *testing.T) {
			root := makeNativeBuiltinFixture(t)
			if mode == "test failure" {
				file := filepath.Join(root, "pkg", "BUILD")
				data, err := os.ReadFile(file)
				if err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(file, bytes.Replace(data, []byte("remove tested.bin"), []byte("remove missing.bin"), 1), 0o600); err != nil {
					t.Fatal(err)
				}
			}
			prepared, err := prepareNativeRunVersion(root, "pkg", "", nil, 2)
			if err != nil {
				t.Fatal(err)
			}
			control := nativeExportControl(t)
			if mode == "cancel" {
				control.acceptSignal(os.Interrupt)
			}
			if mode == "timeout" {
				control.acceptTimeout()
			}
			if mode == "cleanup failure" {
				runPath := prepared.Layout.RootPath
				if err := os.Mkdir(filepath.Join(runPath, "unexpected"), 0o700); err != nil {
					t.Fatal(err)
				}
				t.Cleanup(func() { _ = os.RemoveAll(runPath) })
			}
			sink := &nativeRecordingOutputSink{fn: func([]nativeOutputProduct) error {
				if !control.committed || prepared.Layout != nil {
					t.Fatal("v2 payload entered before cleanup/commit")
				}
				if mode == "sink failure" {
					return syscall.ENOSPC
				}
				return nil
			}}
			var stdout bytes.Buffer
			writer := io.Writer(&stdout)
			if mode == "stdout failure" {
				writer = &nativeCountWriter{n: 0, err: syscall.EPIPE}
			}
			err = executePreparedNativeBuild(control, prepared, writer, sink)
			if err == nil || stdout.Len() != 0 {
				t.Fatal("failed v2 run published a success receipt")
			}
			wantCalls := 0
			if mode == "sink failure" || mode == "stdout failure" {
				wantCalls = 1
			}
			if sink.calls != wantCalls {
				t.Fatal("failed v2 run violated its payload publication boundary")
			}
		})
	}
}

func TestNativeCaptureProjectorUsesSealedToolBytesAndActualHandoff(t *testing.T) {
	requireStaticNativeTest(t)
	root := makeNativeBuiltinFixture(t)
	build := "kiln 1\napp:\n  inputs: input.txt\n  tools: fixture\n  build:\n    fixture build \"literal <&>;\"\n  test:\n    fixture test\n"
	if err := os.WriteFile(filepath.Join(root, "pkg", "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	toolBytes := readCurrentExecutable(t)
	tool := filepath.Join(t.TempDir(), "fixture")
	if err := os.WriteFile(tool, toolBytes, 0o500); err != nil {
		t.Fatal(err)
	}
	prepared, err := prepareNativeRunVersion(root, "pkg", "", []string{"fixture=" + nativeDigest(toolBytes) + "@" + tool}, 2)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = cleanupPreparedNativeRun(prepared) })
	snapshot, _, _, err := prepared.Capture.core.Complete([]nativecapture.ProductInput{})
	if err != nil || len(snapshot.Tools) != 1 || snapshot.Tools[0].Identity != nativeCaptureFixtureIdentity(toolBytes) {
		t.Fatalf("staged tool identity differs: %v", err)
	}
	for phaseIndex, phase := range prepared.Plan.Phases {
		key := nativeCaptureStepID(phase.Name, 0)
		config := prepared.Configs[key]
		delete(prepared.Configs, key)
		_, missingErr := prepareNativeCapture(prepared)
		prepared.Configs[key] = config
		if missingErr == nil {
			t.Fatal("missing native sealed configuration acquired a default")
		}
		row := snapshot.Phases[phaseIndex].Steps[0]
		if row.Configuration == nil || *row.Configuration != nativeCaptureFixtureIdentity(config.Bytes) || row.Action != "." {
			t.Fatal("sealed configuration bytes differ")
		}
		if err := prepared.Capture.enterPhase(phaseIndex, phase.Name); err != nil {
			t.Fatal(err)
		}
		step := phase.Steps[0]
		argv := append([]string{step.Name}, step.Argv...)
		cwd := prepared.Build.Path
		if phase.Name == "test" {
			cwd = prepared.Test.Path
		}
		changed := config
		changed.Bytes = []byte("different sealed bytes")
		if err := prepared.Capture.checkInvocation(phase.Name, 0, step, argv, cwd, &changed); err == nil {
			t.Fatal("changed config bytes bypassed actual handoff validation")
		}
		if err := prepared.Capture.checkInvocation(phase.Name, 0, step, argv, cwd, &config); err != nil {
			t.Fatal(err)
		}
	}
	// Preparation/inspection starts no tool process. This test checks the
	// native producer's sealed facts; strict hosted fixture execution is separate.
	if _, err := os.Stat(filepath.Join(root, "pkg", "artifact.bin")); !errors.Is(err, os.ErrNotExist) {
		t.Fatal("preparation executed a tool")
	}
}

func TestNativeCaptureArgvCountRefusesBeforeFactRetention(t *testing.T) {
	args := make([]string, 65535)
	for i := range args {
		args[i] = "x"
	}
	plan := NativePlan{Schema: 1, Status: "unresolved-structural", Package: "pkg", Target: "app",
		Inputs: []string{}, Outputs: []string{}, Tools: []string{"fixture"},
		Phases: []NativePlanPhase{
			{Name: "build", Inputs: []string{}, Outputs: []string{}, DependsOn: []string{},
				Steps: []NativePlanStep{{Kind: "tool", Name: "fixture", Argv: args}}},
			{Name: "test", Inputs: []string{}, Outputs: []string{}, DependsOn: []string{"app:build"},
				Steps: []NativePlanStep{{Kind: "tool", Name: "fixture", Argv: []string{}}}},
		}}
	// There are 65,537 effective strings including both tool names. Missing
	// BUILD/executable facts deliberately follow the shared count guard: seeing
	// their error would show the projector entered fact retention too early.
	prepared := &nativePreparedRun{Plan: plan,
		Frozen: &frozenNativePlan{Source: &frozenNativeSource{bytes: map[string][]byte{}}},
		Build:  &nativeWorkspace{}, Test: &nativeWorkspace{}}
	_, err := prepareNativeCapture(prepared)
	var refusal *nativecapture.Error
	if !errors.As(err, &refusal) || refusal.Field != "plan" || refusal.Kind != "argv_count" {
		t.Fatalf("oversized borrowed argv reached capture retention: %v", err)
	}
}

func TestNativeCaptureMissingOwnedObservationsNeverAcquireDefaults(t *testing.T) {
	requireStaticNativeTest(t)
	prepared, err := prepareNativeRunVersion(makeNativeBuiltinFixture(t), "pkg", "", nil, 2)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = cleanupPreparedNativeRun(prepared) })
	for _, name := range []string{"state", "raw BUILD", "source bytes", "creation mode"} {
		t.Run(name, func(t *testing.T) {
			var restore func()
			switch name {
			case "state":
				old := prepared.Frozen
				prepared.Frozen = nil
				restore = func() { prepared.Frozen = old }
			case "raw BUILD", "source bytes":
				key := "pkg/BUILD"
				if name == "source bytes" {
					key = "pkg/input.txt"
				}
				old := prepared.Frozen.Source.bytes[key]
				delete(prepared.Frozen.Source.bytes, key)
				restore = func() { prepared.Frozen.Source.bytes[key] = old }
			case "creation mode":
				old := prepared.Build.creationModes["input.txt"]
				delete(prepared.Build.creationModes, "input.txt")
				restore = func() { prepared.Build.creationModes["input.txt"] = old }
			}
			defer restore()
			if _, err := prepareNativeCapture(prepared); err == nil {
				t.Fatalf("missing %s observation acquired a fallback", name)
			}
		})
	}
	item := nativeCollectedOutput{Path: "artifact.bin", Size: 1, SHA256: nativeDigest([]byte("a")), Bytes: []byte("a")}
	if err := prepared.Capture.takeProducts([]nativeCollectedOutput{item}, prepared.Test); err == nil {
		t.Fatal("unobserved product-copy mode acquired requested permissions")
	}
	if err := prepared.Capture.enterPhase(0, "build"); err != nil {
		t.Fatal(err)
	}
	step := prepared.Plan.Phases[0].Steps[0]
	if err := prepared.Capture.checkInvocation("build", 0, step, append([]string{step.Name}, step.Argv...), prepared.Build.Path, &nativeSealedConfig{}); err == nil {
		t.Fatal("builtin acquired a tool configuration")
	}
}
