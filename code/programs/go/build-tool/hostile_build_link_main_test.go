package main

// The repro of issue #24152, through the front door: a committed
// `BUILD -> /dev/zero` must stop the run with a message naming the file, not
// read until the machine is out of memory. The run is a child process with a
// deadline and, on Linux, a cap on its address space, so a regression fails in
// seconds instead of using memory until something else is killed.

import (
	"context"
	"encoding/json"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/plan"
)

const planProcessMemoryEnv = "CODING_ADVENTURES_BUILD_TOOL_TEST_MEMORY"

// childMemoryBytes is far above what a run over a fixture needs (the Go
// runtime reserves over a GiB of addresses) and far below what reading
// /dev/zero would take.
const childMemoryBytes = 4 << 30

// runBounded runs the build tool in a child process and returns its exit
// error and everything it printed.
func runBounded(t *testing.T, args ...string) (error, string) {
	t.Helper()
	encoded, err := json.Marshal(args)
	if err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 60*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, os.Args[0], "-test.run=^TestBuildToolPlanProcessHelper$")
	cmd.Env = append(os.Environ(), planProcessArgsEnv+"="+string(encoded),
		planProcessMemoryEnv+"="+strconv.Itoa(childMemoryBytes))
	out, err := cmd.CombinedOutput()
	if ctx.Err() != nil {
		t.Fatalf("the run did not end: %v\n%.2000s", ctx.Err(), out)
	}
	return err, string(out)
}

func TestRunRefusesAFileLinkedToADevice(t *testing.T) {
	if _, err := os.Stat("/dev/zero"); err != nil {
		t.Skip("no /dev/zero here")
	}
	const pkg = "code/packages/python/demo/"
	for name, hostile := range map[string]string{
		"BUILD, read by discovery":        pkg + "BUILD",
		"a script, read by the validator": pkg + "tools/x.sh",
		"a Rust source, likewise":         pkg + "src/lib.rs",
	} {
		t.Run(name, func(t *testing.T) {
			root := fixtureRepo(t, map[string]string{
				pkg + "BUILD":      "echo hi\n",
				pkg + "tools/x.sh": "echo hi\n",
				pkg + "src/lib.rs": "\n",
			})
			args := []string{"-root", root, "-force", "-dry-run", "-validate-build-files"}
			if err, out := runBounded(t, args...); err != nil {
				t.Fatalf("control: ordinary files were rejected: %v\n%s", err, out)
			}
			path := filepath.Join(root, filepath.FromSlash(hostile))
			if err := os.Remove(path); err != nil {
				t.Fatal(err)
			}
			if err := os.Symlink("/dev/zero", path); err != nil {
				t.Skipf("cannot create a symlink here: %v", err)
			}
			err, out := runBounded(t, args...)
			if err == nil || !strings.Contains(out, hostile) {
				t.Fatalf("want a failure naming %s, got %v:\n%.2000s", hostile, err, out)
			}
		})
	}
}

// The repro of issue #24173: manifests are read by the dependency resolver,
// before any validator, and each must be refused by name.
func TestRunRefusesAManifestLinkedToADevice(t *testing.T) {
	if _, err := os.Stat("/dev/zero"); err != nil {
		t.Skip("no /dev/zero here")
	}
	for _, c := range []struct{ language, manifest, content string }{
		{"python", "pyproject.toml", "[project]\nname = \"coding-adventures-demo\"\n"},
		{"lua", "coding-adventures-demo-0.1.0-1.rockspec", "package = \"coding-adventures-demo\"\n"},
		{"perl", "cpanfile", "requires 'Test2::V0';\n"},
		{"perl", "Makefile.PL", "WriteMakefile(NAME => 'Demo');\n"},
		{"typescript", "package.json", "{\"name\": \"@coding-adventures/demo\"}\n"},
		{"rust", "Cargo.toml", "[package]\nname = \"demo\"\n"},
		{"go", "go.mod", "module example.com/demo\n"},
		{"ruby", "coding_adventures_demo.gemspec", "Gem::Specification.new do |spec|\nend\n"},
		{"dart", "pubspec.yaml", "name: coding_adventures_demo\n"},
		{"elixir", "mix.exs", "defmodule Demo do\nend\n"},
		{"swift", "Package.swift", "// swift-tools-version:5.9\n"},
		{"haskell", "demo.cabal", "name: demo\n"},
		{"ruby", "Gemfile", "gemspec\n"}, // refused by the package-root check
		{"java", "settings.gradle.kts", "rootProject.name = \"demo\"\n"},
		{"csharp", "Demo.csproj", "<Project />\n"},
		{"mosaic", "mosaic-package.toml", "[package]\nname = \"demo\"\n"},
	} {
		t.Run(c.manifest, func(t *testing.T) {
			pkg := "code/packages/" + c.language + "/demo/"
			root := fixtureRepo(t, map[string]string{
				pkg + "BUILD":    "echo hi\n",
				pkg + c.manifest: c.content,
			})
			args := []string{"-root", root, "-force", "-dry-run", "-validate-build-files"}
			if err, out := runBounded(t, args...); err != nil {
				t.Fatalf("control: an ordinary %s was rejected: %v\n%s", c.manifest, err, out)
			}
			linkToDevice(t, root, pkg+c.manifest)
			err, out := runBounded(t, args...)
			if err == nil || !strings.Contains(out, pkg+c.manifest) || strings.Contains(out, "out of memory") {
				t.Fatalf("want a refusal naming %s, got %v:\n%.2000s", pkg+c.manifest, err, out)
			}
		})
	}
}

// OCaml manifests are only ever read if they are regular files (OCAML04: the
// parser follows no link), so a linked one is not opened at all.
func TestRunNeverOpensALinkedOpamFile(t *testing.T) {
	if _, err := os.Stat("/dev/zero"); err != nil {
		t.Skip("no /dev/zero here")
	}
	const pkg = "code/packages/ocaml/demo/"
	root := fixtureRepo(t, map[string]string{pkg + "BUILD": "echo hi\n", pkg + "demo.opam": "opam-version: \"2.0\"\n"})
	args := []string{"-root", root, "-force", "-dry-run", "-validate-build-files"}
	linkToDevice(t, root, pkg+"demo.opam")
	if err, out := runBounded(t, args...); err != nil {
		t.Fatalf("a link nothing follows changed the outcome: %v\n%.2000s", err, out)
	}
}

// The other repository files a run reads by name.
func TestRunRefusesAToolFileLinkedToADevice(t *testing.T) {
	if _, err := os.Stat("/dev/zero"); err != nil {
		t.Skip("no /dev/zero here")
	}
	const weights = "code/weights.json"
	const gates = "code/specs/data/ci-gates.json"
	for _, hostile := range []string{weights, gates} {
		t.Run(hostile, func(t *testing.T) {
			root := fixtureRepo(t, map[string]string{
				"code/packages/python/demo/BUILD": "echo hi\n",
				weights:                           `{"schema":"` + plan.ShardWeightsSchema + `","unit":"seconds","durations":{"python/demo":1}}`,
				gates:                             `{"schema_version":1,"gates":{"demo":{"description":"d","packages":["python/demo"]}}}`,
			})
			args := []string{"-root", root, "-force", "-dry-run",
				"-emit-plan", filepath.Join(t.TempDir(), "plan.json"),
				"-shard-count", "2", "-shard-weights", weights}
			if err, out := runBounded(t, args...); err != nil {
				t.Fatalf("control: %v\n%s", err, out)
			}
			linkToDevice(t, root, hostile)
			if err, out := runBounded(t, args...); err == nil || !strings.Contains(out, hostile) {
				t.Fatalf("want a refusal naming %s, got %v:\n%.2000s", hostile, err, out)
			}
		})
	}
}

// A build cache is only an optimisation: a hostile one is named, and ignored.
func TestRunIgnoresABuildCacheLinkedToADevice(t *testing.T) {
	if _, err := os.Stat("/dev/zero"); err != nil {
		t.Skip("no /dev/zero here")
	}
	const cacheName = ".build-cache.json"
	root := fixtureRepo(t, map[string]string{"code/packages/python/demo/BUILD": "echo hi\n", cacheName: "{}"})
	linkToDevice(t, root, cacheName)
	err, out := runBounded(t, "-root", root, "-force", "-dry-run")
	if err != nil || !strings.Contains(out, cacheName+" not read") {
		t.Fatalf("want a warning naming %s and success, got %v:\n%.2000s", cacheName, err, out)
	}
}

func linkToDevice(t *testing.T, root, name string) {
	t.Helper()
	path := filepath.Join(root, filepath.FromSlash(name))
	if err := os.Remove(path); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink("/dev/zero", path); err != nil {
		t.Skipf("cannot create a symlink here: %v", err)
	}
}
