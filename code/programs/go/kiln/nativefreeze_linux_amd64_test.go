//go:build linux && amd64

package main

import (
	"io"
	"os"
	"path/filepath"
	"reflect"
	"strings"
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
	if _, err := frozen.Source.Open("demo/not-frozen.go"); err == nil {
		t.Fatal("unfrozen bytes were reopened")
	}
	if revision, err := frozen.Source.Revision(); err != nil || revision != "" {
		t.Fatalf("Revision=(%q,%v)", revision, err)
	}
	if changed, known, err := frozen.Source.Changed("anything"); err != nil || known || changed != nil {
		t.Fatalf("Changed=(%q,%t,%v)", changed, known, err)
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

func TestNativeExecutionRefusesControlAndGitSelectedPaths(t *testing.T) {
	for _, tc := range []struct {
		name, pkg, leaf, inputs string
	}{
		{"root default C0", ".", "bad\tname", ""},
		{"root glob C1", ".", "bad\u0085name", "  inputs: (bad*)\n"},
		{"package default C1", "demo", "bad\u0085name", ""},
		{"package glob C0", "demo", "bad\tname", "  inputs: (bad*)\n"},
		{"root git leaf", ".", ".git", ""},
		{"package glob git leaf", "demo", ".git", "  inputs: (.git)\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			base := root
			if tc.pkg != "." {
				base = filepath.Join(root, tc.pkg)
				if err := os.MkdirAll(base, 0o755); err != nil {
					t.Fatal(err)
				}
			}
			build := "kiln 1\napp:\n" + tc.inputs
			if err := os.WriteFile(filepath.Join(base, "BUILD"), []byte(build), 0o644); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(base, tc.leaf), []byte("selected"), 0o600); err != nil {
				t.Fatal(err)
			}
			_, err := prepareFrozenNativePlan(root, tc.pkg)
			if err == nil {
				t.Fatal("execution-only unsafe path was admitted")
			}
		})
	}
}

func TestNativeExecutionPreservesN1PunctuationInResolvedNames(t *testing.T) {
	for _, tc := range []struct {
		name, fields string
		want         []string
	}{
		{"default selector", "", []string{"BUILD", "report?.txt"}},
		{"glob selector", "  inputs: (*.txt)\n", []string{"report?.txt"}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			root := t.TempDir()
			pkg := filepath.Join(root, "demo")
			if err := os.MkdirAll(pkg, 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(pkg, "BUILD"), []byte("kiln 1\napp:\n"+tc.fields), 0o644); err != nil {
				t.Fatal(err)
			}
			if err := os.WriteFile(filepath.Join(pkg, "report?.txt"), []byte("punctuation preserved"), 0o600); err != nil {
				t.Fatal(err)
			}
			frozen, err := prepareFrozenNativePlan(root, "demo")
			if err != nil {
				t.Fatalf("N1-valid punctuation was refused: %v", err)
			}
			defer frozen.Close()
			if !reflect.DeepEqual(frozen.Plan.Inputs, tc.want) {
				t.Fatalf("inputs=%q want=%q", frozen.Plan.Inputs, tc.want)
			}
			f, err := frozen.Source.Open("demo/report?.txt")
			if err != nil {
				t.Fatal(err)
			}
			b, err := io.ReadAll(f)
			f.Close()
			if err != nil || string(b) != "punctuation preserved" {
				t.Fatalf("frozen punctuation bytes=%q err=%v", b, err)
			}
		})
	}
}

func TestNativeExecutionValidatesPackageBeforeOpeningRoot(t *testing.T) {
	root := filepath.Join(t.TempDir(), "missing-root")
	if _, err := prepareFrozenNativePlan(root, ".git"); err == nil || !strings.Contains(err.Error(), ".git") {
		t.Fatalf(".git package error=%v", err)
	}
	long := strings.Repeat("a", maxNativePackagePathBytes+1)
	if _, err := prepareFrozenNativePlan(root, long); err == nil || !strings.Contains(err.Error(), "exceeds") {
		t.Fatalf("long package error=%v", err)
	}
	longResolved := strings.Repeat("segment/", 600) + "leaf"
	if err := validateNativeExecutionPath(longResolved); err != nil {
		t.Fatalf("resolved path was incorrectly subjected to package-length limit: %v", err)
	}
	if err := validateNativeExecutionPath("pkg/.git/secret"); err == nil {
		t.Fatal(".git component was admitted")
	}
}

func TestNativeSpecialAdmissionExcludesBeforePathValidation(t *testing.T) {
	root := t.TempDir()
	write := func(name, body string) {
		full := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(full), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(full, []byte(body), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	write("demo/BUILD", "kiln 1\napp:\n  inputs: (.build/** nested/**)\n")
	write("demo/nested/BUILD", "kiln 1\nchild:\n")
	if err := os.MkdirAll(filepath.Join(root, "demo", ".build"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := syscall.Mkfifo(filepath.Join(root, "demo", ".build", "CON.txt"), 0o600); err != nil {
		t.Fatal(err)
	}
	if err := syscall.Mkfifo(filepath.Join(root, "demo", "nested", "CON.txt"), 0o600); err != nil {
		t.Fatal(err)
	}
	frozen, err := prepareFrozenNativePlan(root, "demo")
	if err != nil {
		t.Fatalf("excluded reserved special path was validated before exclusion: %v", err)
	}
	defer frozen.Close()
	if !reflect.DeepEqual(frozen.Plan.Inputs, []string{}) {
		t.Fatalf("inputs=%q", frozen.Plan.Inputs)
	}
}

func TestFrozenInputBudgetChargesOnlySelectedAndCapsEachRead(t *testing.T) {
	root := t.TempDir()
	for _, name := range []string{"a", "b"} {
		if err := os.WriteFile(filepath.Join(root, name), []byte("1234"), 0o600); err != nil {
			t.Fatal(err)
		}
	}
	inventory, err := source.OpenInventory(root)
	if err != nil {
		t.Fatal(err)
	}
	defer inventory.Close()
	largeBuild := map[string][]byte{"BUILD": make([]byte, 1<<20)}
	if err := freezeSelectedNativeInputs(inventory, largeBuild, map[string]bool{"a": true}, 4096, 16, 4); err != nil {
		t.Fatalf("unselected BUILD was charged: %v", err)
	}
	if err := freezeSelectedNativeInputs(inventory, largeBuild, map[string]bool{"BUILD": true}, 4096, 16, 4); err == nil {
		t.Fatal("selected BUILD exceeded total budget but was admitted")
	}
	frozen := map[string][]byte{}
	err = freezeSelectedNativeInputs(inventory, frozen, map[string]bool{"a": true, "b": true}, 4096, 16, 6)
	if err == nil || !strings.Contains(err.Error(), "exceeds 2 bytes") {
		t.Fatalf("aggregate cap error=%v", err)
	}
	if len(frozen["b"]) != 0 {
		t.Fatalf("over-budget input was retained: %d bytes", len(frozen["b"]))
	}
	tooMany := make(map[string]bool, maxFrozenInputFiles+1)
	for n := 0; n <= maxFrozenInputFiles; n++ {
		tooMany[strings.Repeat("x", 1)+strings.Repeat("y", n)] = true
	}
	if err := freezeSelectedNativeInputs(inventory, map[string][]byte{}, tooMany, maxFrozenInputFiles, 16, 100); err == nil || !strings.Contains(err.Error(), "files") {
		t.Fatalf("input-count refusal=%v", err)
	}
}
