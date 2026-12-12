// Command declared-package-tool is the fixed Go adapter for KILN07's bitset
// experiment. It is compiled as one static caller-pinned native Kiln tool.
//
// This is an application boundary, not a reusable host-service library: the
// native executor supplies a private work root, declared tools and empty home
// and temporary directories. The adapter never discovers a host SDK.
package main

import (
	"errors"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
)

var sdkTools = []string{"asm", "compile", "cover", "link", "vet"}

// childEnvironment is deliberately a complete environment rather than an
// overlay on os.Environ. A developer's GOFLAGS, GOWORK or credentials must
// not become hidden inputs. Every cache is fresh and discarded after build.
func childEnvironment(root, temp string) []string {
	return []string{
		"PATH=" + filepath.Join(root, "sdk", "bin"),
		"GOROOT=" + filepath.Join(root, "sdk"),
		"GOOS=linux", "GOARCH=amd64", "GOAMD64=v1", "CGO_ENABLED=0",
		"GOWORK=off", "GOENV=off", "GOTOOLCHAIN=local",
		"GOPROXY=off", "GOSUMDB=off", "GOTELEMETRY=off",
		"GOCACHE=" + filepath.Join(temp, "cache"),
		"GOPATH=" + filepath.Join(temp, "gopath"),
		"HOME=" + temp, "TMPDIR=" + temp, "LC_ALL=C", "SOURCE_DATE_EPOCH=0",
	}
}

func copyTool(source, destination string) error {
	in, err := os.Open(source)
	if err != nil {
		return err
	}
	defer in.Close()
	// Create exclusively: a source file or earlier tool must not silently
	// become the destination for this trusted executable.
	out, err := os.OpenFile(destination, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o500)
	if err != nil {
		return err
	}
	n, writeErr := io.Copy(out, io.LimitReader(in, 64<<20+1))
	if n > 64<<20 {
		writeErr = errors.Join(writeErr, errors.New("tool exceeds the native executable limit"))
	}
	closeErr := out.Close()
	return errors.Join(writeErr, closeErr)
}

func build(root, toolPath, temp string) error {
	if !filepath.IsAbs(toolPath) || strings.ContainsRune(toolPath, os.PathListSeparator) {
		return errors.New("expected one absolute native tool directory")
	}
	toolDirectory := filepath.Join(root, "sdk", "pkg", "tool", "linux_amd64")
	if err := os.MkdirAll(toolDirectory, 0o700); err != nil {
		return err
	}
	bin := filepath.Join(root, "sdk", "bin")
	if err := os.Mkdir(bin, 0o700); err != nil {
		return err
	}
	for _, name := range sdkTools {
		if err := copyTool(filepath.Join(toolPath, name), filepath.Join(toolDirectory, name)); err != nil {
			return fmt.Errorf("stage %s: %w", name, err)
		}
	}
	if err := copyTool(filepath.Join(toolPath, "go"), filepath.Join(bin, "go")); err != nil {
		return err
	}
	// Compiling the test binary builds the real library and all its tests.
	// -cover preserves the legacy package's coverage behavior; no Go result
	// cache can turn execution into a cached test success.
	cmd := exec.Command(filepath.Join(bin, "go"), "test", "-c", "-cover", "-trimpath", "-o", "bitset.test", ".")
	cmd.Dir, cmd.Env = root, childEnvironment(root, temp)
	cmd.Stdout, cmd.Stderr = os.Stdout, os.Stderr
	return cmd.Run()
}

func test(root, temp string) error {
	binary := filepath.Join(root, "bitset.test")
	// KILN05 transfers verified regular output bytes into a NEW workspace;
	// executable mode is set here, not inherited from an unverified product.
	if err := os.Chmod(binary, 0o500); err != nil {
		return err
	}
	cmd := exec.Command(binary, "-test.v", "-test.count=1")
	cmd.Dir, cmd.Env = root, childEnvironment(root, temp)
	cmd.Stdout, cmd.Stderr = os.Stdout, os.Stderr
	return cmd.Run()
}

func run(args []string) error {
	if len(args) != 1 || (args[0] != "build" && args[0] != "test") {
		return errors.New("expected exactly build or test")
	}
	root, err := os.Getwd()
	if err != nil {
		return err
	}
	temp := os.Getenv("TMPDIR")
	if !filepath.IsAbs(temp) {
		return errors.New("native temporary directory is unavailable")
	}
	if args[0] == "build" {
		return build(root, os.Getenv("PATH"), temp)
	}
	return test(root, temp)
}

func main() {
	if err := run(os.Args[1:]); err != nil {
		fmt.Fprintln(os.Stderr, "declared-package-tool:", err)
		os.Exit(1)
	}
}
