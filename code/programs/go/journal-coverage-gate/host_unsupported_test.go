//go:build !linux

package main

import (
	"bytes"
	"context"
	"path/filepath"
	"testing"
)

func TestUnsupportedHostRefusesBeforeSourceReadOrArtifact(t *testing.T) {
	var stdout, stderr bytes.Buffer
	args := []string{
		"-root", filepath.Join("testdata", "fixtures", "basic"),
		"-expected-head", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
		"-go-bin", filepath.Join("C:\\tools", "go.exe"),
		"-git-bin", filepath.Join("C:\\tools", "git.exe"),
		"-scratch", filepath.Join("C:\\scratch", "run"),
		"-go-cache", filepath.Join("C:\\scratch", "cache"),
		"-module-cache", filepath.Join("C:\\scratch", "modules"),
		"-home", filepath.Join("C:\\scratch", "home"),
		"-path", filepath.Join("C:\\tools", "bin"),
	}
	code := RunCLI(args, bytes.NewReader(nil), &stdout, &stderr, NativeRootedFixtureFSOpener{}, NativeCommandRunner{}, NativeExportDataOpener{})
	if code == 0 || stdout.Len() != 0 || stderr.Len() == 0 {
		t.Fatalf("unsupported platform did not refuse cleanly: code=%d stdout=%q stderr=%q", code, stdout.String(), stderr.String())
	}
	result := (NativeCommandRunner{}).Run(context.Background(), CommandSpec{Path: filepath.Join("C:\\tools", "go.exe")})
	if result.Started || result.StartErr != ErrUnsupportedHost {
		t.Fatalf("unsupported native runner started: %#v", result)
	}
}
