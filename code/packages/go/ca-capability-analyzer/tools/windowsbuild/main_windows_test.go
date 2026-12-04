//go:build windows

package main

import (
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"testing"
)

func TestPhysicalSetupToolchainResolvesAndMatchesSelectedRoot(t *testing.T) {
	pin, err := verifiedToolchain(os.Getenv(selectedToolEnv), false)
	if err != nil {
		t.Fatalf("trusted setup toolchain was refused: %v", err)
	}
	defer pin.close()
	root, tool, binding := pin.root, pin.goExe, pin.binding
	if !filepath.IsAbs(root) || !filepath.IsAbs(tool) || !filepath.IsAbs(binding) {
		t.Fatalf("verified toolchain paths are not absolute setup-root paths")
	}
	physicalID, physicalDigest, err := fileIdentityAndDigest(tool)
	if err != nil {
		t.Fatal(err)
	}
	originalPath := os.Getenv("PATH")
	t.Setenv("PATH", filepath.Dir(tool)+string(os.PathListSeparator)+originalPath)
	childSelected, err := exec.LookPath("go")
	if err != nil {
		t.Fatal(err)
	}
	childSelectedAbs, err := filepath.Abs(childSelected)
	if err != nil || !strings.EqualFold(filepath.Clean(childSelectedAbs), filepath.Clean(tool)) {
		t.Fatalf("child PATH did not resolve to physical tool: %q", childSelectedAbs)
	}
	if err := validateSelectedExecutable(runtime.GOROOT(), childSelectedAbs, binding, tool, physicalID, physicalDigest); err != nil {
		t.Fatalf("retained setup binding did not accept only the independently validated physical child path: %v", err)
	}
	if selectedExecutableMatchesRoot(runtime.GOROOT(), filepath.Join(t.TempDir(), "go.exe")) {
		t.Fatal("foreign selected executable path matched the setup root")
	}
}

func TestNestedBinJunctionToRealGoIsRejected(t *testing.T) {
	root := filepath.Join(t.TempDir(), "root")
	if err := os.Mkdir(root, 0o700); err != nil {
		t.Fatal(err)
	}
	junction := filepath.Join(root, "bin")
	target := filepath.Join(runtime.GOROOT(), "bin")
	command := exec.Command("cmd.exe", "/d", "/c", "mklink", "/J", junction, target)
	if output, err := command.CombinedOutput(); err != nil {
		t.Fatalf("create native test junction: %v (%s)", err, output)
	}
	_, _, _, err := validatePhysicalTool(root)
	if err == nil || err.Error() != "go-tool/bin-reparse" {
		t.Fatalf("real same-version Go bin junction refusal = %v; want go-tool/bin-reparse", err)
	}
}

func TestSameBytesDoNotEstablishExecutableIdentity(t *testing.T) {
	original := filepath.Join(runtime.GOROOT(), "bin", "go.exe")
	copyPath := filepath.Join(t.TempDir(), "go.exe")
	source, err := os.Open(original)
	if err != nil {
		t.Fatal(err)
	}
	destination, err := os.Create(copyPath)
	if err != nil {
		source.Close()
		t.Fatal(err)
	}
	if _, err := io.Copy(destination, source); err != nil {
		t.Fatal(err)
	}
	if err := destination.Close(); err != nil {
		t.Fatal(err)
	}
	if err := source.Close(); err != nil {
		t.Fatal(err)
	}
	originalID, originalDigest, err := fileIdentityAndDigest(original)
	if err != nil {
		t.Fatal(err)
	}
	copyID, copyDigest, err := fileIdentityAndDigest(copyPath)
	if err != nil {
		t.Fatal(err)
	}
	if originalDigest != copyDigest || originalID == copyID {
		t.Fatal("same-version copied Go executable did not preserve bytes with a distinct file identity")
	}
	if err := validateSelectedExecutable(runtime.GOROOT(), copyPath, copyPath, original, originalID, originalDigest); err == nil || err.Error() != "go-tool/identity" {
		t.Fatalf("same-bytes foreign Go executable refusal = %v; want go-tool/identity", err)
	}
}

func TestPinnedToolCannotBeChangedAndPostVersionVerifierChecksRoot(t *testing.T) {
	root := filepath.Join(t.TempDir(), "root")
	physicalGo := makeGoRootFixture(t, root)
	physicalRoot, rootID, err := physicalGOROOT(root)
	if err != nil {
		t.Fatal(err)
	}
	tool, toolID, toolDigest, err := validatePhysicalTool(physicalRoot)
	if err != nil {
		t.Fatal(err)
	}
	pin, err := pinToolchain(physicalRoot, tool, rootID, toolID, toolDigest)
	if err != nil {
		t.Fatal(err)
	}
	defer pin.close()
	pin.binding = tool
	oldPath := os.Getenv("PATH")
	t.Setenv("PATH", filepath.Dir(tool)+string(os.PathListSeparator)+oldPath)
	if err := verifyPostVersion(root, pin); err != nil {
		t.Fatalf("unchanged observed tool was refused: %v", err)
	}
	if file, err := os.OpenFile(physicalGo, os.O_WRONLY, 0); err == nil {
		file.Close()
		t.Fatal("pinned executable allowed a write handle")
	}
	otherRoot := filepath.Join(t.TempDir(), "replacement-root")
	makeGoRootFixture(t, otherRoot)
	if err := verifyPostVersion(otherRoot, pin); err == nil || err.Error() != "go-tool/changed" {
		t.Fatalf("changed root post-version refusal = %v; want go-tool/changed", err)
	}
}

func TestSwapBetweenObservationAndPinIsRejected(t *testing.T) {
	root := filepath.Join(t.TempDir(), "root")
	physicalGo := makeGoRootFixture(t, root)
	physicalRoot, rootID, err := physicalGOROOT(root)
	if err != nil {
		t.Fatal(err)
	}
	tool, toolID, toolDigest, err := validatePhysicalTool(physicalRoot)
	if err != nil {
		t.Fatal(err)
	}
	file, err := os.OpenFile(physicalGo, os.O_WRONLY, 0)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := file.WriteAt([]byte("X"), 0); err != nil {
		t.Fatal(err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	if _, err := pinToolchain(physicalRoot, tool, rootID, toolID, toolDigest); err == nil || err.Error() != "go-tool/executable-pin" {
		t.Fatalf("tool swapped before pin refusal = %v; want go-tool/executable-pin", err)
	}
}

func makeGoRootFixture(t *testing.T, root string) string {
	t.Helper()
	if err := os.Mkdir(root, 0o700); err != nil {
		t.Fatal(err)
	}
	bin := filepath.Join(root, "bin")
	if err := os.Mkdir(bin, 0o700); err != nil {
		t.Fatal(err)
	}
	physicalGo := filepath.Join(bin, "go.exe")
	copyGoExecutable(t, physicalGo)
	return physicalGo
}

func copyGoExecutable(t *testing.T, destinationPath string) {
	t.Helper()
	source, err := os.Open(filepath.Join(runtime.GOROOT(), "bin", "go.exe"))
	if err != nil {
		t.Fatal(err)
	}
	destination, err := os.Create(destinationPath)
	if err != nil {
		source.Close()
		t.Fatal(err)
	}
	if _, err := io.Copy(destination, source); err != nil {
		t.Fatal(err)
	}
	if err := destination.Close(); err != nil {
		t.Fatal(err)
	}
	if err := source.Close(); err != nil {
		t.Fatal(err)
	}
}
