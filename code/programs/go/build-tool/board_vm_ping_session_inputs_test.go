package main

import (
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

const wantPingSessionFixturePath = "code/fixtures/board-vm/protocol/v1/ping-session.tsv"

func TestBoardVMPingSessionFixtureSelectsOnlyDeviceAndLoopback(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/board-vm-device", Language: "rust"},
		{Name: "rust/board-vm-loopback", Language: "rust"},
		{Name: "rust/board-vm-protocol", Language: "rust"},
		{Name: "typescript/board-vm-client", Language: "typescript"},
		{Name: "go/programs/build-tool", Language: "go"},
	}
	want := map[string]bool{"rust/board-vm-device": true, "rust/board-vm-loopback": true}
	for _, language := range []string{"all", "rust"} {
		got, err := repositoryInputConsumersForChange([]string{wantPingSessionFixturePath}, packages, language)
		if err != nil || !reflect.DeepEqual(got, want) {
			t.Errorf("language %s selected %v, err=%v; want only Device and Loopback", language, got, err)
		}
	}
	for _, language := range []string{"go", "typescript"} {
		got, err := repositoryInputConsumersForChange([]string{wantPingSessionFixturePath}, packages, language)
		if err != nil || !reflect.DeepEqual(got, map[string]bool{}) {
			t.Errorf("language %s selected %v, err=%v; want no consumers", language, got, err)
		}
	}
}

func TestBoardVMPingSessionPredicateRejectsLookalikes(t *testing.T) {
	if boardVMPingSessionFixturePath != wantPingSessionFixturePath {
		t.Fatalf("registered fixture path %q, want %q", boardVMPingSessionFixturePath, wantPingSessionFixturePath)
	}
	for _, tc := range []struct {
		path string
		want bool
	}{
		{wantPingSessionFixturePath, true},
		{"code/fixtures/board-vm/protocol/v1/subdir/ping-session.tsv", false},
		{"code/fixtures/board-vm/protocol/v1/ping-session.tsv/child", false},
		{"./" + wantPingSessionFixturePath, false},
		{"code\\fixtures\\board-vm\\protocol\\v1\\ping-session.tsv", false},
		{wantPingSessionFixturePath + ".bak", false},
	} {
		if got := isBoardVMPingSessionFixtureInput(tc.path); got != tc.want {
			t.Errorf("predicate(%q)=%t, want %t", tc.path, got, tc.want)
		}
	}
}

func TestBoardVMPingSessionFixtureSelectionFailsClosedForMissingConsumer(t *testing.T) {
	packages := []discovery.Package{{Name: "rust/board-vm-device", Language: "rust"}}
	_, err := repositoryInputConsumersForChange([]string{wantPingSessionFixturePath}, packages, "all")
	if err == nil || !strings.Contains(err.Error(), "rust/board-vm-loopback") {
		t.Fatalf("missing Loopback consumer must fail closed, got %v", err)
	}
}

func TestBoardVMPingSessionFixtureIsExportedAndFallbackHashed(t *testing.T) {
	want := []string{wantPingSessionFixturePath}
	for _, name := range []string{"rust/board-vm-device", "rust/board-vm-loopback"} {
		if got := repositoryInputsForPackage(name); !reflect.DeepEqual(got, want) {
			t.Errorf("%s fallback inputs=%v, want %v", name, got, want)
		}
		exported := repositoryInputsByPackage()[name]
		if exported == nil || !reflect.DeepEqual(exported.paths, want) || len(exported.globs) != 0 || exported.unknown {
			t.Errorf("%s Kiln export=%#v, want the exact fixture path", name, exported)
		}
	}
}

func TestBoardVMPingSessionFixtureChangesOnlyEndpointPackageHashes(t *testing.T) {
	root := t.TempDir()
	consumers := []discovery.Package{
		{Name: "rust/board-vm-device", Language: "rust"},
		{Name: "rust/board-vm-loopback", Language: "rust"},
		{Name: "rust/board-vm-protocol", Language: "rust"},
	}
	fileSeen, treeSeen := map[string]bool{}, map[string]bool{}
	var files, trees []string
	for i := range consumers {
		pkg := &consumers[i]
		pkg.Path = filepath.Join(root, filepath.FromSlash("code/packages/"+pkg.Name))
		writeBoardVMHashFixture(t, root, "code/packages/"+pkg.Name+"/marker", []byte("// package\n"))
		for _, input := range repositoryFileInputsExcludingTrees(repositoryInputsForPackage(pkg.Name), repositoryInputTreesForPackage(pkg.Name)) {
			if !fileSeen[input] {
				fileSeen[input] = true
				files = append(files, input)
			}
		}
		for _, tree := range repositoryInputTreesForPackage(pkg.Name) {
			if !treeSeen[tree] {
				treeSeen[tree] = true
				trees = append(trees, tree)
			}
		}
	}
	for _, input := range files {
		writeBoardVMHashFixture(t, root, input, []byte("initial\n"))
	}
	for _, tree := range trees {
		writeBoardVMHashFixture(t, root, tree+"/nested/initial.tfv", []byte("tree\n"))
	}
	hash := func(pkg discovery.Package) string {
		t.Helper()
		got, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		if err != nil {
			t.Fatal(err)
		}
		return got
	}
	before := make(map[string]string, len(consumers))
	for _, pkg := range consumers {
		before[pkg.Name] = hash(pkg)
	}
	writeBoardVMHashFixture(t, root, wantPingSessionFixturePath, []byte("changed\n"))
	for _, pkg := range consumers {
		after := hash(pkg)
		wantChange := pkg.Name == "rust/board-vm-device" || pkg.Name == "rust/board-vm-loopback"
		if changed := after != before[pkg.Name]; changed != wantChange {
			t.Errorf("PING fixture edit changed %s hash=%t, want %t", pkg.Name, changed, wantChange)
		}
	}
	writeBoardVMHashFixture(t, root, wantPingSessionFixturePath, []byte("initial\n"))
	for _, pkg := range consumers {
		if restored := hash(pkg); restored != before[pkg.Name] {
			t.Errorf("restoring PING fixture did not restore %s hash", pkg.Name)
		}
	}
	fixture := filepath.Join(root, filepath.FromSlash(wantPingSessionFixturePath))
	if err := os.Remove(fixture); err != nil {
		t.Fatal(err)
	}
	for _, pkg := range consumers {
		_, err := hashPackageWithRepositoryInputs(pkg, root, hasher.HashPackage)
		wantError := pkg.Name == "rust/board-vm-device" || pkg.Name == "rust/board-vm-loopback"
		if (err != nil) != wantError {
			t.Errorf("missing fixture hash for %s returned err=%v, want error=%t", pkg.Name, err, wantError)
		}
	}
	selected, err := repositoryInputConsumersForChange([]string{wantPingSessionFixturePath}, consumers, "all")
	want := map[string]bool{"rust/board-vm-device": true, "rust/board-vm-loopback": true}
	if err != nil || !reflect.DeepEqual(selected, want) {
		t.Fatalf("deleting the fixture must still select both consumers; got %v, err=%v", selected, err)
	}
}
