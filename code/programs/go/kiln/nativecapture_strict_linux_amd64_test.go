//go:build linux && amd64

package main

import (
	"bytes"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"syscall"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/nativecapture"
)

// TestNativeSnapshotFixtureHelper is entered by the independently required
// captured-static-tool subtest, with a CGO0 binary and its reviewed static tool.
// It preserves raw synthetic expected facts in memory before native cleanup;
// no production flag or evidence file exposes configuration/host paths.
func TestNativeSnapshotFixtureHelper(t *testing.T) {
	tool := os.Getenv("KILN_CAPTURE_STRICT_TOOL")
	if tool == "" {
		t.Skip("entered by the required static native snapshot fixture")
	}
	requireStaticNativeTest(t)
	// This disposable helper process runs one test and owns its umask.
	syscall.Umask(0o022)
	toolBytes, err := os.ReadFile(tool)
	if err != nil {
		t.Fatal(err)
	}
	root := makeNativeBuiltinFixture(t)
	build := "kiln 1\napp:\n  inputs: input.txt\n  test-inputs: test.txt\n  tools: fixture\n  outputs: artifact.bin\n  build:\n    write scratch-marker \"private builtin literal\"\n    fixture capture-build input.txt artifact.bin\n  test:\n    fixture capture-test artifact.bin input.txt test.txt\n"
	for name, data := range map[string]string{"BUILD": build, "input.txt": "capture frozen input", "test.txt": "capture test-only input"} {
		if err := os.WriteFile(filepath.Join(root, "pkg", name), []byte(data), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	pins := []string{"fixture=" + nativeDigest(toolBytes) + "@" + tool}
	prepared, err := prepareNativeRunVersion(root, "pkg", "", pins, 2)
	if err != nil {
		t.Fatal(err)
	}
	plan := prepared.Plan
	planBytes, err := nativeCaptureFixtureJSON(plan)
	if err != nil {
		t.Fatal(err)
	}
	expectedRunner := nativeCaptureFixtureIdentity(readCurrentExecutable(t))
	cwd := []string{prepared.Build.Path, prepared.Test.Path}
	configs := map[string][]byte{}
	for key, config := range prepared.Configs {
		configs[key] = append([]byte{}, config.Bytes...)
	}
	// Independent descriptor metadata before execution, rather than the
	// producer's tracking map, supplies the fixture's expected source modes.
	modes := map[string]int{}
	for i, phase := range plan.Phases {
		for _, name := range phase.Inputs {
			var st syscall.Stat_t
			if err := syscall.Stat(filepath.Join(cwd[i], name), &st); err != nil {
				t.Fatal(err)
			}
			modes[fmt.Sprintf("%s:%s", phase.Name, name)] = int(st.Mode & 0o7777)
		}
	}
	var stdout bytes.Buffer
	sink := &nativeRecordingOutputSink{fn: func(products []nativeOutputProduct) error {
		if len(products) != 1 || products[0].Name != "artifact.bin" || prepared.Layout != nil {
			t.Fatal("strict fixture payload preceded cleanup or had the wrong set")
		}
		data := make([]byte, len("capture frozen input"))
		if _, err := products[0].Reader.Read(data); err != nil || string(data) != "capture frozen input" {
			t.Fatal("strict fixture lost the original tested product")
		}
		return nil
	}}
	if err := executePreparedNativeBuild(nativeExportControl(t), prepared, &stdout, sink); err != nil {
		t.Fatalf("actual static tool snapshot execution failed: %v", err)
	}
	receipt, err := readNativeCaptureFixtureReceipt(stdout.Bytes())
	if err != nil {
		t.Fatal(err)
	}
	snapshot := receipt.Snapshot
	if len(snapshot.SourceFiles) != 2 || snapshot.Platform.OS != "linux" || snapshot.Platform.Arch != "amd64" || len(receipt.Tools) != 1 ||
		receipt.Tools[0].Name != "fixture" || receipt.Tools[0].SHA256 != nativeDigest(toolBytes) {
		t.Fatal("strict fixture source/platform/tool sets differ")
	}
	if sink.calls != 1 || snapshot.Runner.Identity != expectedRunner || len(snapshot.Tools) != 1 ||
		snapshot.Tools[0].Identity != nativeCaptureFixtureIdentity(toolBytes) ||
		snapshot.ExpandedPlan != nativeCaptureFixtureIdentity(planBytes) || snapshot.FrozenBuild != nativeCaptureFixtureIdentity([]byte(build)) {
		t.Fatal("fixture-owned plan/executable/BUILD identities differ")
	}
	for _, source := range snapshot.SourceFiles {
		expected := map[string]string{"input.txt": "capture frozen input", "test.txt": "capture test-only input"}[source.Path]
		if source.Identity != nativeCaptureFixtureIdentity([]byte(expected)) {
			t.Fatal("fixture-owned frozen source identity differs")
		}
	}
	for i, phase := range plan.Phases {
		if len(snapshot.Phases[i].SourceInputs) != len(phase.Inputs) {
			t.Fatal("strict fixture phase source set differs")
		}
		for index, source := range snapshot.Phases[i].SourceInputs {
			if source.Path != phase.Inputs[index] || source.Mode != modes[phase.Name+":"+source.Path] {
				t.Fatal("fixture-owned source mode differs")
			}
		}
		for index, step := range phase.Steps {
			argv, err := nativeCaptureFixtureJSON(append([]string{step.Name}, step.Argv...))
			if err != nil {
				t.Fatal(err)
			}
			row := snapshot.Phases[i].Steps[index]
			if row.Index != index || row.Kind != step.Kind || row.Name != step.Name || row.Argv != nativeCaptureFixtureIdentity(argv) || row.Cwd != nativeCaptureFixtureIdentity([]byte(cwd[i])) {
				t.Fatal("fixture-owned effective argv/cwd identity differs")
			}
			if step.Kind == "tool" {
				if row.Configuration == nil || *row.Configuration != nativeCaptureFixtureIdentity(configs[nativeCaptureStepID(phase.Name, index)]) {
					t.Fatal("fixture-owned retained configuration identity differs")
				}
			} else if row.Configuration != nil {
				t.Fatal("builtin acquired a tool configuration")
			}
		}
	}
	products := snapshot.Phases[1].ProductInputs
	if len(products) != 1 || products[0].Identity != nativeCaptureFixtureIdentity([]byte("capture frozen input")) || products[0].Mode != 0o600 {
		t.Fatal("strict fixture lost actual original test-product association")
	}
	// Mandatory test failure runs the same static producer path and may not
	// deliver a payload or complete v2 receipt.
	failedBuild := "kiln 1\napp:\n  inputs: input.txt\n  tools: fixture\n  outputs: artifact.bin\n  build:\n    write scratch-marker \"private builtin literal\"\n    fixture capture-build input.txt artifact.bin\n  test:\n    fixture fail-test\n"
	if err := os.WriteFile(filepath.Join(root, "pkg", "BUILD"), []byte(failedBuild), 0o600); err != nil {
		t.Fatal(err)
	}
	failed, err := prepareNativeRunVersion(root, "pkg", "", pins, 2)
	if err != nil {
		t.Fatal(err)
	}
	var failedOutput bytes.Buffer
	failedSink := &nativeRecordingOutputSink{}
	err = executePreparedNativeBuild(nativeExportControl(t), failed, &failedOutput, failedSink)
	var failure *nativeBuildFailure
	if !errors.As(err, &failure) || failure.Code != "STEP" || failure.Phase != "test" || failedOutput.Len() != 0 || failedSink.calls != 0 {
		t.Fatalf("strict failing-test control did not refuse in testing: %v", err)
	}
	checkNativeCaptureStrictPreflight(t, tool, toolBytes)
	t.Log("KILN11_CAPTURE_VERIFIED: actual static tool, independent raw-fact identities, original products, failing-test and preflight controls")
}

func checkNativeCaptureStrictPreflight(t *testing.T, tool string, toolBytes []byte) {
	t.Helper()
	root := makeNativeBuiltinFixture(t)
	const count = 1300
	type source struct {
		Path   string `json:"path"`
		Size   int64  `json:"size"`
		SHA256 string `json:"sha256"`
	}
	type input struct {
		Path string `json:"path"`
		Mode int    `json:"mode"`
	}
	rows := make([]source, 0, count)
	inputs := make([]input, 0, count)
	for i := 0; i < count; i++ {
		name := fmt.Sprintf("source-%04d.txt", i)
		if err := os.WriteFile(filepath.Join(root, "pkg", name), nil, 0o600); err != nil {
			t.Fatal(err)
		}
		rows = append(rows, source{name, 0, nativeDigest(nil)})
		// The one-digit mode is a conservative lower-bound width, not a
		// fabricated observation supplied to the production encoder.
		inputs = append(inputs, input{name, 0})
	}
	// This independently encoded subset is already too large. The complete
	// snapshot contains these exact rows plus its remaining required fields.
	// Measuring this lower bound avoids guessed row-count negative controls.
	lowerBound := struct {
		Sources []source `json:"source_files"`
		Phases  []struct {
			Inputs []input `json:"source_inputs"`
		} `json:"phases"`
	}{Sources: rows}
	lowerBound.Phases = append(lowerBound.Phases,
		struct {
			Inputs []input `json:"source_inputs"`
		}{inputs},
		struct {
			Inputs []input `json:"source_inputs"`
		}{inputs})
	lowerBytes, err := nativeCaptureFixtureJSON(lowerBound)
	if err != nil || len(lowerBytes) <= nativecapture.MaxSnapshotBytes {
		t.Fatalf("preflight control's independent size does not exceed snapshot budget: %d %v", len(lowerBytes), err)
	}
	build := "kiln 1\napp:\n  inputs: source-*.txt\n  tools: fixture\n  outputs: artifact.bin\n  build:\n    write scratch-marker \"private builtin literal\"\n    fixture capture-build source-0000.txt artifact.bin\n  test:\n    fixture fail-test\n"
	if err := os.WriteFile(filepath.Join(root, "pkg", "BUILD"), []byte(build), 0o600); err != nil {
		t.Fatal(err)
	}
	frozen, err := prepareFrozenNativePlan(root, "pkg")
	if err != nil {
		t.Fatal(err)
	}
	planBytes, err := nativeCaptureFixtureJSON(frozen.Plan)
	if err != nil {
		t.Fatal(err)
	}
	preimages := len(planBytes)
	for _, phase := range frozen.Plan.Phases {
		for _, step := range phase.Steps {
			argv, err := nativeCaptureFixtureJSON(append([]string{step.Name}, step.Argv...))
			if err != nil {
				t.Fatal(err)
			}
			preimages += len(argv)
		}
	}
	if err := frozen.Close(); err != nil {
		t.Fatal(err)
	}
	if preimages > nativecapture.MaxPreimageBytes {
		t.Fatal("snapshot control was masked by an earlier preimage budget")
	}
	exports := t.TempDir()
	var stdout bytes.Buffer
	err = executeNativeBuildVersion(nativeExportControl(t), root, "pkg",
		[]string{"fixture=" + nativeDigest(toolBytes) + "@" + tool}, &stdout, exports, 2)
	var failure *nativeBuildFailure
	var captureError *nativecapture.Error
	entries, listErr := os.ReadDir(exports)
	if !errors.As(err, &failure) || failure.Code != "ADMISSION" || !errors.As(err, &captureError) || captureError.Kind != "byte_limit" ||
		stdout.Len() != 0 || listErr != nil || len(entries) != 0 {
		t.Fatalf("oversized snapshot reached tool execution or publication: %v", err)
	}
}

func TestNativeCaptureBudgetAdmissionBeforeChildEntry(t *testing.T) {
	requireStaticNativeTest(t)
	goPath, err := exec.LookPath("go")
	if err != nil {
		t.Fatal(err)
	}
	source := t.TempDir()
	if err := os.WriteFile(filepath.Join(source, "main.go"), []byte("package main\nimport \"os\"\nfunc main(){os.Exit(42)}\n"), 0o600); err != nil {
		t.Fatal(err)
	}
	tool := filepath.Join(source, "preflight-tool")
	build := exec.Command(goPath, "build", "-o", tool, ".")
	build.Dir = source
	build.Env = setEnvValues(os.Environ(), map[string]string{"CGO_ENABLED": "0", "GO111MODULE": "off", "GOTOOLCHAIN": "local"})
	if out, err := build.CombinedOutput(); err != nil {
		t.Fatalf("build bounded preflight tripwire: %v %s", err, out)
	}
	toolBytes, err := os.ReadFile(tool)
	if err != nil {
		t.Fatal(err)
	}
	checkNativeCaptureStrictPreflight(t, tool, toolBytes)
}
