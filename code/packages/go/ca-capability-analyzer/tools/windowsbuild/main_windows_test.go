//go:build windows

package main

import (
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"syscall"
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

func TestWindowsFrontFailsWithoutCandidateAndUsesOnlyFirstCandidate(t *testing.T) {
	systemRoot := os.Getenv("SystemRoot")
	cmdExe := filepath.Join(systemRoot, "System32", "cmd.exe")
	if _, err := os.Stat(cmdExe); err != nil {
		t.Fatalf("native cmd front is unavailable: %v", err)
	}
	powershell := filepath.Join(systemRoot, "System32", "WindowsPowerShell", "v1.0", "powershell.exe")
	if _, err := os.Stat(powershell); err != nil {
		t.Fatalf("native PowerShell front is unavailable: %v", err)
	}
	where := filepath.Join(systemRoot, "System32", "where.exe")
	if _, err := os.Stat(where); err != nil {
		t.Fatalf("native where.exe selector is unavailable: %v", err)
	}
	systemPath := filepath.Join(systemRoot, "System32")
	frontPath := systemPath + string(os.PathListSeparator) + filepath.Dir(powershell)
	logPath := filepath.Join(t.TempDir(), "front.log")
	front := windowsBuildFront(t)
	output, err := runWindowsFront(cmdExe, front, frontPath, logPath)
	if err == nil || exitCode(err) != 1 {
		t.Fatalf("empty Go discovery result = exit %v output=%q; want exit 1 without output", err, output)
	}
	if _, err := os.Stat(logPath); !os.IsNotExist(err) {
		t.Fatalf("empty Go discovery unexpectedly launched a candidate: %v", err)
	}
	firstDir, secondDir := filepath.Join(t.TempDir(), "first"), filepath.Join(t.TempDir(), "second")
	if err := os.Mkdir(firstDir, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.Mkdir(secondDir, 0o700); err != nil {
		t.Fatal(err)
	}
	first, second := filepath.Join(firstDir, "go.exe"), filepath.Join(secondDir, "go.exe")
	buildFrontSentinel(t, first)
	if err := copyFile(first, second); err != nil {
		t.Fatal(err)
	}
	if err := os.Remove(logPath); !os.IsNotExist(err) && err != nil {
		t.Fatal(err)
	}
	output, err = runWindowsFront(cmdExe, front, firstDir+string(os.PathListSeparator)+secondDir+string(os.PathListSeparator)+frontPath, logPath)
	if err == nil || exitCode(err) != 23 {
		t.Fatalf("first candidate sentinel exit = %v output=%q; want 23", err, output)
	}
	log, err := os.ReadFile(logPath)
	if err != nil {
		t.Fatalf("first candidate was not invoked: %v", err)
	}
	lines := strings.Split(strings.TrimSpace(string(log)), "\n")
	expected := first + "|run|./tools/windowsbuild|" + first
	if len(lines) != 1 || !strings.EqualFold(lines[0], expected) || strings.Contains(strings.ToLower(lines[0]), strings.ToLower(second)) {
		observed := ""
		if len(lines) > 0 {
			observed = lines[0]
		}
		fields := strings.Split(observed, "|")
		observedExecutable, observedBinding := "", ""
		if len(fields) > 0 {
			observedExecutable = fields[0]
		}
		if len(fields) > 3 {
			observedBinding = fields[3]
		}
		firstCandidateMatches := strings.EqualFold(observedExecutable, first)
		bindingMatches := strings.EqualFold(observedBinding, first)
		firstCandidateCleanMatches := strings.EqualFold(filepath.Clean(observedExecutable), filepath.Clean(first))
		bindingCleanMatches := strings.EqualFold(filepath.Clean(observedBinding), filepath.Clean(first))
		containsSecond := strings.Contains(strings.ToLower(observed), strings.ToLower(second))
		t.Fatalf("front did not invoke only first candidate with explicit binding: log=%q logBytes=% x lines=%q lineCount=%d expected=%q expectedBytes=% x observed=%q observedBytes=% x fieldCount=%d fields=%q first=%q second=%q firstCandidateMatches=%t bindingMatches=%t firstCandidateCleanMatches=%t bindingCleanMatches=%t containsSecond=%t",
			log, []byte(log), lines, len(lines), expected, []byte(expected), observed, []byte(observed), len(fields), fields, first, second,
			firstCandidateMatches, bindingMatches, firstCandidateCleanMatches, bindingCleanMatches, containsSecond)
	}
	brokenDir := filepath.Join(t.TempDir(), "broken")
	if err := os.Mkdir(brokenDir, 0o700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(brokenDir, "go.exe"), []byte("not a PE executable"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := os.Remove(logPath); err != nil {
		t.Fatal(err)
	}
	output, err = runWindowsFront(cmdExe, front, brokenDir+string(os.PathListSeparator)+secondDir+string(os.PathListSeparator)+frontPath, logPath)
	if err == nil || exitCode(err) != 1 {
		t.Fatalf("non-executable first candidate exit = %v output=%q; want exact fail-closed exit 1", err, output)
	}
	if _, err := os.Stat(logPath); !os.IsNotExist(err) {
		t.Fatalf("front invoked a later candidate after first launch failure: %v", err)
	}
}

func windowsBuildFront(t *testing.T) string {
	t.Helper()
	data, err := os.ReadFile(filepath.Join("..", "..", "BUILD_windows"))
	if err != nil {
		t.Fatal(err)
	}
	front := strings.TrimSpace(string(data))
	if strings.Contains(front, "\n") || !strings.Contains(front, `-Command "`) {
		t.Fatal("BUILD_windows must contain one bounded Windows command front")
	}
	return front
}

func runWindowsFront(cmdExe, front, path, logPath string) ([]byte, error) {
	cmd := exec.Command(cmdExe)
	cmd.SysProcAttr = &syscall.SysProcAttr{CmdLine: "/D /C " + front}
	cmd.Env = replaceEnv(os.Environ(), map[string]string{"PATH": path, "BVM_FRONT_LOG": logPath, "GOTOOLCHAIN": "local"})
	return cmd.CombinedOutput()
}

func buildFrontSentinel(t *testing.T, output string) {
	t.Helper()
	dir := t.TempDir()
	source := filepath.Join(dir, "main.go")
	program := `package main
import ("fmt"; "os"; "strings")
func main() {
 f, err := os.OpenFile(os.Getenv("BVM_FRONT_LOG"), os.O_CREATE|os.O_APPEND|os.O_WRONLY, 0600)
 if err != nil { os.Exit(90) }
	fmt.Fprintf(f, "%s|%s\n", os.Args[0], strings.Join(os.Args[1:], "|"))
 _ = f.Close()
 os.Exit(23)
}`
	if err := os.WriteFile(source, []byte(program), 0o600); err != nil {
		t.Fatal(err)
	}
	goExe := filepath.Join(runtime.GOROOT(), "bin", "go.exe")
	cmd := exec.Command(goExe, "build", "-o", output, source)
	cmd.Env = replaceEnv(os.Environ(), map[string]string{"GOROOT": runtime.GOROOT(), "GOTOOLCHAIN": "local", "GOENV": "off", "GO111MODULE": "off"})
	if output, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("build inert Windows front sentinel: %v (%s)", err, output)
	}
}

func copyFile(source, destination string) error {
	input, err := os.Open(source)
	if err != nil {
		return err
	}
	defer input.Close()
	output, err := os.Create(destination)
	if err != nil {
		return err
	}
	if _, err := io.Copy(output, input); err != nil {
		output.Close()
		return err
	}
	return output.Close()
}

func exitCode(err error) int {
	if exit, ok := err.(*exec.ExitError); ok {
		return exit.ExitCode()
	}
	return -1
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
