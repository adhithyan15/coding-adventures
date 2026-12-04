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
	root, tool, binding, err := verifiedToolchain(os.Getenv(selectedToolEnv))
	if err != nil {
		t.Fatalf("trusted setup toolchain was refused: %v", err)
	}
	if !filepath.IsAbs(root) || !filepath.IsAbs(tool) || !filepath.IsAbs(binding) {
		t.Fatalf("verified toolchain paths are not absolute setup-root paths")
	}
	physicalID, physicalDigest, err := fileIdentityAndDigest(tool)
	if err != nil {
		t.Fatal(err)
	}
	if err := validateSelectedExecutable(runtime.GOROOT(), binding, binding, physicalID, physicalDigest); err != nil {
		t.Fatalf("retained setup executable binding did not survive physical GOROOT conversion: %v", err)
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
	command := exec.Command("cmd.exe", "/d", "/c", "mklink /J \""+junction+"\" \""+target+"\"")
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
	if err := validateSelectedExecutable(runtime.GOROOT(), copyPath, copyPath, originalID, originalDigest); err == nil || err.Error() != "go-tool/identity" {
		t.Fatalf("same-bytes foreign Go executable refusal = %v; want go-tool/identity", err)
	}
}

func TestToolChangesAfterObservationAreRejected(t *testing.T) {
	copyPath := filepath.Join(t.TempDir(), "go.exe")
	source, err := os.Open(filepath.Join(runtime.GOROOT(), "bin", "go.exe"))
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
	id, digest, err := fileIdentityAndDigest(copyPath)
	if err != nil {
		t.Fatal(err)
	}
	file, err := os.OpenFile(copyPath, os.O_WRONLY, 0)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := file.WriteAt([]byte("X"), 0); err != nil {
		t.Fatal(err)
	}
	if err := file.Close(); err != nil {
		t.Fatal(err)
	}
	if err := validateSelectedExecutable(runtime.GOROOT(), copyPath, copyPath, id, digest); err == nil || !strings.EqualFold(err.Error(), "go-tool/identity") {
		t.Fatalf("changed executable refusal = %v; want go-tool/identity", err)
	}
}
