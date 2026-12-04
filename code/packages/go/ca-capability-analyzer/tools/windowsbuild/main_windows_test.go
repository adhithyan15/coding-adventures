//go:build windows

package main

import (
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"testing"
)

func TestPhysicalSetupToolchainResolvesAndMatchesSelectedRoot(t *testing.T) {
	root, tool, err := verifiedToolchain()
	if err != nil {
		t.Fatalf("trusted setup toolchain was refused: %v", err)
	}
	if !filepath.IsAbs(root) || !filepath.IsAbs(tool) || !selectedExecutableMatchesRoot(runtime.GOROOT(), filepath.Join(runtime.GOROOT(), "bin", "go.exe")) {
		t.Fatalf("verified toolchain paths are not absolute setup-root paths")
	}
	if selectedExecutableMatchesRoot(runtime.GOROOT(), filepath.Join(t.TempDir(), "go.exe")) {
		t.Fatal("foreign selected executable path matched the setup root")
	}
}

func TestNestedBinJunctionIsRejected(t *testing.T) {
	target := filepath.Join(t.TempDir(), "target")
	if err := os.Mkdir(target, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(filepath.Join(target, "bin"), 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(target, "bin", "go.exe"), []byte("same version placeholder"), 0o600); err != nil {
		t.Fatal(err)
	}
	root := filepath.Join(t.TempDir(), "root")
	if err := os.Mkdir(root, 0o700); err != nil {
		t.Fatal(err)
	}
	junction := filepath.Join(root, "bin")
	command := exec.Command("cmd.exe", "/d", "/c", "mklink /J \""+junction+"\" \""+filepath.Join(target, "bin")+"\"")
	if output, err := command.CombinedOutput(); err != nil {
		t.Fatalf("create native test junction: %v (%s)", err, output)
	}
	if _, _, _, err := validatePhysicalTool(root); err == nil {
		t.Fatal("nested bin junction was accepted")
	}
}

func TestSameBytesDoNotEstablishExecutableIdentity(t *testing.T) {
	contents := []byte("same bytes, different file identities")
	first := filepath.Join(t.TempDir(), "go-one.exe")
	second := filepath.Join(t.TempDir(), "go-two.exe")
	if err := os.WriteFile(first, contents, 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(second, contents, 0o600); err != nil {
		t.Fatal(err)
	}
	firstID, firstDigest, err := fileIdentityAndDigest(first)
	if err != nil {
		t.Fatal(err)
	}
	secondID, secondDigest, err := fileIdentityAndDigest(second)
	if err != nil {
		t.Fatal(err)
	}
	if firstDigest != secondDigest || firstID == secondID {
		t.Fatal("same bytes incorrectly established file-object identity")
	}
}
