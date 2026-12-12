//go:build linux && amd64

package main

import (
	"bytes"
	"os"
	"os/exec"
	"path/filepath"
	"syscall"
	"testing"
)

func TestNativeCapturePhaseModeObservationIsOptIn(t *testing.T) {
	for _, enabled := range []bool{false, true} {
		layout := &nativeLayout{BuildPath: t.TempDir(), TestPath: t.TempDir()}
		frozen := &frozenNativePlan{
			Plan: NativePlan{Package: "pkg", Inputs: []string{"source"},
				Phases: []NativePlanPhase{{Name: "test", Inputs: []string{"source", "test-only"}}}},
			Source: &frozenNativeSource{bytes: map[string][]byte{
				"pkg/source": []byte("original"), "pkg/test-only": []byte("test"),
			}},
		}
		build, test, err := createNativePhaseWorkspacesWithCapture(layout, frozen, enabled)
		if err != nil {
			t.Fatal(err)
		}
		for _, workspace := range []*nativeWorkspace{build, test} {
			if (workspace.creationModes != nil) != enabled {
				t.Fatal("v1 observation changed or v2 observation was absent")
			}
			for name, mode := range workspace.creationModes {
				var st syscall.Stat_t
				if err := syscall.Stat(filepath.Join(workspace.Path, name), &st); err != nil || mode != st.Mode&0o7777 {
					t.Fatalf("recorded initial mode differs: %q %o %v", name, mode, err)
				}
			}
			if err := workspace.Close(); err != nil {
				t.Fatal(err)
			}
		}
		if enabled && (len(build.creationModes) != 1 || len(test.creationModes) != 2) {
			t.Fatal("phase mode sets lost source/test-only separation")
		}
	}
}

func TestNativeCaptureModeObservationRefusesInvalidDescriptors(t *testing.T) {
	w := &nativeWorkspace{creationModes: map[string]uint32{}}
	dir, err := os.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	if err := w.recordCreationMode("directory", dir); err == nil {
		t.Fatal("directory descriptor became a regular-file fact")
	}
	dir.Close()
	if err := w.recordCreationMode("closed", dir); err == nil || len(w.creationModes) != 0 {
		t.Fatal("failed descriptor observation recorded a fact")
	}
}

func TestNativeCaptureUmaskChild(t *testing.T) {
	if os.Getenv("KILN_CAPTURE_MODE_CHILD") != "1" {
		return
	}
	workspacePath := t.TempDir()
	// Umask is process-global. Only this disposable test child changes it.
	old := syscall.Umask(0o200)
	defer syscall.Umask(old)
	w, err := openNativeWorkspace(workspacePath)
	if err != nil {
		t.Fatal(err)
	}
	defer w.Close()
	w.creationModes = map[string]uint32{}
	if err := w.writeNew("source", []byte("retained"), 0o600, false); err != nil {
		t.Fatal(err)
	}
	if got := w.creationModes["source"]; got != 0o400 {
		t.Fatalf("reported requested mode instead of actual mode: %o", got)
	}
}

func TestNativeCaptureReportsActualUmaskMode(t *testing.T) {
	cmd := exec.Command(os.Args[0], "-test.run=^TestNativeCaptureUmaskChild$")
	cmd.Env = append(os.Environ(), "KILN_CAPTURE_MODE_CHILD=1")
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("isolated umask observation failed: %v %s", err, out)
	}
}

func TestNativeCapturePreparationVersionRefusesBeforeSourceAccess(t *testing.T) {
	for _, version := range []int{0, 3} {
		if _, err := prepareNativeRunVersion("/unopened", "pkg", "", nil, version); err == nil {
			t.Fatal("unsupported receipt version was admitted")
		}
	}
}

func TestNativeSnapshotProductModeHelper(t *testing.T) {
	if os.Getenv("KILN_CAPTURE_PRODUCT_MODE_CHILD") != "1" {
		return
	}
	old := syscall.Umask(0o022)
	defer syscall.Umask(old)
	prepared, err := prepareNativeRunVersion(makeNativeBuiltinFixture(t), "pkg", "", nil, 2)
	if err != nil {
		t.Fatal(err)
	}
	// Preparation has already created all private parent directories. Reduce
	// only later regular output/copy permissions in this disposable child.
	syscall.Umask(0o200)
	var stdout bytes.Buffer
	if err := executePreparedNativeBuild(nativeExportControl(t), prepared, &stdout, nil); err != nil {
		t.Fatal(err)
	}
	receipt, err := readNativeCaptureFixtureReceipt(stdout.Bytes())
	if err != nil {
		t.Fatal(err)
	}
	if receipt.Snapshot.Phases[0].SourceInputs[0].Mode != 0o600 || receipt.Snapshot.Phases[1].ProductInputs[0].Mode != 0o400 {
		t.Fatal("snapshot replaced observed product-copy mode with requested permissions")
	}
}

func TestNativeCaptureTransferredProductModeIsObserved(t *testing.T) {
	requireStaticNativeTest(t)
	cmd := exec.Command(os.Args[0], "-test.run=^TestNativeSnapshotProductModeHelper$")
	cmd.Env = append(os.Environ(), "KILN_CAPTURE_PRODUCT_MODE_CHILD=1")
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("isolated product mode fixture failed: %v %s", err, out)
	}
}
