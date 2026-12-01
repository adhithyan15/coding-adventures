//go:build linux && amd64

package main

import (
	"io"
	"os"
	"path/filepath"
	"reflect"
	"syscall"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/source"
)

func TestNativeInputAdmissionUsesN1FinalBoundaries(t *testing.T) {
	for _, tc := range []struct {
		name        string
		nestedBuild string
		selector    string
		want        []string
		wantErr     bool
	}{
		{"fifo nested BUILD is not a boundary", "fifo", "nested/file.go", []string{"nested/file.go"}, false},
		{"regular nested BUILD is a boundary", "regular", "nested/file.go", []string{}, false},
		{"symlink nested BUILD is a boundary", "symlink", "nested/file.go", []string{}, false},
		{"special under real nested package is excluded", "regular-with-inner-fifo", "nested/**", []string{}, false},
		{"selected special input is refused", "fifo", "nested/**", []string{}, true},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			write := func(name, body string) {
				p := filepath.Join(root, filepath.FromSlash(name))
				if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
					t.Fatal(err)
				}
				if err := os.WriteFile(p, []byte(body), 0o644); err != nil {
					t.Fatal(err)
				}
			}
			write("demo/BUILD", "kiln 1\napp:\n  inputs: ("+tc.selector+")\n")
			write("demo/nested/file.go", "package nested\n")
			if tc.nestedBuild == "regular" || tc.nestedBuild == "regular-with-inner-fifo" {
				write("demo/nested/BUILD", "kiln 1\nchild:\n")
			} else if tc.nestedBuild == "symlink" {
				write("demo/nested/marker", "marker\n")
				if err := os.Symlink("marker", filepath.Join(root, "demo", "nested", "BUILD")); err != nil {
					t.Fatal(err)
				}
			} else if err := syscall.Mkfifo(filepath.Join(root, "demo", "nested", "BUILD"), 0o600); err != nil {
				t.Fatal(err)
			}
			if tc.nestedBuild == "regular-with-inner-fifo" {
				if err := syscall.Mkfifo(filepath.Join(root, "demo", "nested", "pipe"), 0o600); err != nil {
					t.Fatal(err)
				}
			}
			inv, err := source.OpenInventory(root)
			if err != nil {
				t.Fatal(err)
			}
			defer inv.Close()
			plan, err := (nativePlanner{source: inv}).Plan("demo")
			if (err != nil) != tc.wantErr {
				t.Fatalf("Plan error=%v", err)
			}
			if err == nil && !reflect.DeepEqual(plan.Inputs, tc.want) {
				t.Fatalf("inputs=%q want=%q", plan.Inputs, tc.want)
			}
		})
	}
}

func TestNativeInputAdmissionExcludesSpecialUnderBuildCache(t *testing.T) {
	root := t.TempDir()
	if err := os.MkdirAll(filepath.Join(root, "demo", ".build"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "demo", "BUILD"), []byte("kiln 1\napp:\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := syscall.Mkfifo(filepath.Join(root, "demo", ".build", "pipe"), 0o600); err != nil {
		t.Fatal(err)
	}
	inv, err := source.OpenInventory(root)
	if err != nil {
		t.Fatal(err)
	}
	defer inv.Close()
	plan, err := (nativePlanner{source: inv}).Plan("demo")
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(plan.Inputs, []string{"BUILD"}) {
		t.Fatalf("inputs=%q", plan.Inputs)
	}
}

func TestPrepareFrozenNativePlanUsesRepoRelativePackageBytes(t *testing.T) {
	root := makeNativePackage(t, "kiln 1\napp:\n  inputs: (main.go)\n  test-inputs: (tests/**)\n  tools: (go)\n  test:\n    go test ./...\n")
	frozen, err := prepareFrozenNativePlan(root, "demo")
	if err != nil {
		t.Fatal(err)
	}
	defer frozen.Close()
	if !reflect.DeepEqual(frozen.Plan.Inputs, []string{"main.go"}) {
		t.Fatalf("inputs=%q", frozen.Plan.Inputs)
	}
	got, err := frozen.Source.Open("demo/main.go")
	if err != nil {
		t.Fatal(err)
	}
	b, err := io.ReadAll(got)
	got.Close()
	if err != nil {
		t.Fatal(err)
	}
	if string(b) != "package main\n" {
		t.Fatalf("frozen bytes=%q", b)
	}
	got, err = frozen.Source.Open("demo/tests/test.go")
	if err != nil {
		t.Fatalf("test input was not frozen: %v", err)
	}
	b, err = io.ReadAll(got)
	got.Close()
	if err != nil {
		t.Fatal(err)
	}
	if string(b) != "package tests\n" {
		t.Fatalf("frozen test input bytes=%q", b)
	}
	if err := os.WriteFile(filepath.Join(root, "demo", "main.go"), []byte("changed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	got, err = frozen.Source.Open("demo/main.go")
	if err != nil {
		t.Fatal(err)
	}
	b, err = io.ReadAll(got)
	got.Close()
	if err != nil {
		t.Fatal(err)
	}
	if string(b) != "package main\n" {
		t.Fatalf("source reopened changed bytes: %q", b)
	}
}
